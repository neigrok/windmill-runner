use reqwest::StatusCode;
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Value, json};

use crate::credentials::Token;
use crate::domain::brief::{Brief, Guide};
use crate::domain::catalogue::{Folder, FolderId, RoadmapEntry};
use crate::domain::roadmap::{KindLabel, Node, NodeId, NodeState, Roadmap, TreeId};
use crate::roadmaps::{Roadmaps, RoadmapsError};
use crate::sign_in::{SignIn, SignInError};

#[derive(Deserialize)]
struct ReplyIn {
    result: Option<ToolResultIn>,
    error: Option<RpcErrorIn>,
}

#[derive(Deserialize)]
struct RpcErrorIn {
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolResultIn {
    #[serde(default)]
    is_error: bool,
    #[serde(default)]
    content: Vec<ContentIn>,
    structured_content: Option<Value>,
}

#[derive(Deserialize)]
struct ContentIn {
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TreePageIn {
    seq: u64,
    tree: TreeIn,
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct TreeListIn {
    trees: Vec<TreeEntryIn>,
}

#[derive(Deserialize)]
struct TreeEntryIn {
    id: String,
    title: String,
    done: u64,
    total: u64,
    folder: Option<FolderIn>,
}

#[derive(Deserialize)]
struct FolderIn {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OwnerPageIn {
    nodes: Vec<OwnerIn>,
    next_cursor: Option<String>,
}

// A node that owns a roadmap. Where Windmill has not looked into that one, it leaves out its title and counts.
#[derive(Deserialize)]
struct OwnerIn {
    label: String,
    opens: Option<OpensIn>,
    subtree: SubtreeIn,
}

#[derive(Deserialize)]
struct OpensIn {
    title: String,
}

#[derive(Deserialize)]
struct SubtreeIn {
    id: String,
    #[serde(default)]
    done: u64,
    #[serde(default)]
    total: u64,
}

#[derive(Deserialize)]
struct TreeIn {
    #[serde(default)]
    title: String,
    kinds: Vec<KindIn>,
    nodes: Vec<NodeIn>,
    #[serde(default)]
    guides: Vec<GuideIn>,
}

#[derive(Deserialize)]
struct KindIn {
    id: String,
    #[serde(default)]
    label: String,
}

#[derive(Deserialize)]
struct NodeIn {
    id: String,
    kind: Option<String>,
    state: NodeStateIn,
    #[serde(default)]
    prerequisites: Vec<String>,
    opens: Option<IgnoredAny>,
    subtree: Option<IgnoredAny>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum NodeStateIn {
    Locked,
    Available,
    Complete,
}

#[derive(Deserialize)]
struct GuideIn {
    title: String,
    text: String,
    yours: bool,
}

#[derive(Deserialize)]
struct NodeTextsIn {
    nodes: Vec<NodeTextIn>,
}

#[derive(Deserialize)]
struct NodeTextIn {
    label: String,
    #[serde(default)]
    description: String,
}

impl From<NodeStateIn> for NodeState {
    fn from(state: NodeStateIn) -> NodeState {
        match state {
            NodeStateIn::Locked => NodeState::Locked,
            NodeStateIn::Available => NodeState::Available,
            NodeStateIn::Complete => NodeState::Complete,
        }
    }
}

// Roadmaps over Windmill's MCP endpoint, which keeps no session: every call stands alone.
#[derive(Clone)]
pub struct Windmill {
    http: reqwest::Client,
    endpoint: String,
    sign_in: SignIn,
}

impl Windmill {
    const LIST_TREES: &'static str = "roadmap_list_trees";
    const GET_TREE: &'static str = "roadmap_get_tree";
    const FIND_NODES: &'static str = "roadmap_find_nodes";
    const GET_NODES: &'static str = "roadmap_get_nodes";

    pub fn new(http: reqwest::Client, endpoint: &str, sign_in: SignIn) -> Windmill {
        Windmill {
            http,
            endpoint: endpoint.to_owned(),
            sign_in,
        }
    }

    async fn call<T: DeserializeOwned>(
        &self,
        tool: &'static str,
        arguments: Value,
    ) -> Result<T, RoadmapsError> {
        let unanswered = |error: reqwest::Error| RoadmapsError::Unanswered {
            tool,
            reason: error.to_string(),
        };
        let unreadable = |reason: String| RoadmapsError::Unreadable { tool, reason };

        let signed_out = |error: SignInError| match error {
            SignInError::SignedOut => RoadmapsError::SignedOut,
            SignInError::OAuth(_) | SignInError::Credentials(_) | SignInError::BrokenOff(_) => {
                RoadmapsError::Unanswered {
                    tool,
                    reason: error.to_string(),
                }
            }
        };
        let request = self
            .http
            .post(&self.endpoint)
            .header("Accept", "application/json, text/event-stream")
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": tool, "arguments": arguments},
            }));
        let send = async |token: &Token| {
            let request = request.try_clone().unwrap_or_else(|| self.http.post(&self.endpoint));
            request.bearer_auth(token.as_str()).send().await.map_err(unanswered)
        };

        // A token can end before its time, so a refused one is renewed once.
        let token = self.sign_in.token().await.map_err(signed_out)?;
        let mut response = send(&token).await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            let token = self.sign_in.renew(&token).await.map_err(signed_out)?;
            response = send(&token).await?;
        }

        let status = response.status();
        if status == StatusCode::UNAUTHORIZED {
            return Err(RoadmapsError::SignedOut);
        }
        if !status.is_success() {
            return Err(RoadmapsError::Refused {
                tool,
                reason: format!("it answered {status}"),
            });
        }

        let body = response.bytes().await.map_err(unanswered)?;
        let reply: ReplyIn =
            serde_json::from_slice(&body).map_err(|error| unreadable(error.to_string()))?;
        if let Some(error) = reply.error {
            return Err(RoadmapsError::Refused {
                tool,
                reason: error.message,
            });
        }
        let Some(result) = reply.result else {
            return Err(unreadable(
                "it holds neither a result nor an error".to_owned(),
            ));
        };
        if result.is_error {
            return Err(RoadmapsError::Refused {
                tool,
                reason: result.content.into_iter().map(|content| content.text).collect(),
            });
        }

        let answer = result.structured_content.unwrap_or(Value::Null);
        serde_json::from_value(answer).map_err(|error| unreadable(error.to_string()))
    }
}

impl Roadmaps for Windmill {
    async fn list_roadmaps(&self) -> Result<Vec<RoadmapEntry>, RoadmapsError> {
        let list: TreeListIn = self.call(Self::LIST_TREES, json!({})).await?;
        let entries = list.trees.into_iter().filter_map(|tree| {
            Some(RoadmapEntry {
                id: TreeId::new(&tree.id).ok()?,
                title: tree.title,
                done: tree.done,
                total: tree.total,
                folder: tree.folder.map(|folder| Folder {
                    id: FolderId::new(&folder.id),
                    name: folder.name,
                }),
            })
        });

        Ok(entries.collect())
    }

    async fn list_inside(&self, tree: &TreeId) -> Result<Vec<RoadmapEntry>, RoadmapsError> {
        let mut entries = Vec::new();
        let mut cursor: Option<String> = None;

        loop {
            let mut arguments = json!({
                "treeId": tree.as_str(),
                "owns": true,
                "fields": ["label", "opens", "subtree"],
            });
            if let Some(cursor) = &cursor {
                arguments["cursor"] = json!(cursor);
            }
            let page: OwnerPageIn = self.call(Self::FIND_NODES, arguments).await?;

            entries.extend(page.nodes.into_iter().filter_map(|owner| {
                Some(RoadmapEntry {
                    id: TreeId::new(&owner.subtree.id).ok()?,
                    title: owner.opens.map_or(owner.label, |opens| opens.title),
                    done: owner.subtree.done,
                    total: owner.subtree.total,
                    folder: None,
                })
            }));

            cursor = page.next_cursor;
            if cursor.is_none() {
                return Ok(entries);
            }
        }
    }

    async fn read_roadmap(&self, tree: &TreeId) -> Result<Roadmap, RoadmapsError> {
        let mut nodes = Vec::new();
        let mut first_seq: Option<u64> = None;
        let mut cursor: Option<String> = None;

        loop {
            let mut arguments = json!({
                "treeId": tree.as_str(),
                "fields": ["id", "kind", "state", "prerequisites", "opens", "subtree"],
                "kindFields": ["id", "label"],
                "includeGuides": false,
            });
            if let Some(cursor) = &cursor {
                arguments["cursor"] = json!(cursor);
            }
            let page: TreePageIn = self.call(Self::GET_TREE, arguments).await?;

            // A node that moved between two pages could be missing from both.
            if *first_seq.get_or_insert(page.seq) != page.seq {
                return Err(RoadmapsError::Unreadable {
                    tool: Self::GET_TREE,
                    reason: "the roadmap changed between two of its pages".to_owned(),
                });
            }

            for node in page.tree.nodes {
                // A node with an unusual id is never taken, and must not hide the others.
                let Ok(id) = NodeId::new(&node.id) else {
                    continue;
                };
                let kind = page.tree.kinds.iter().find(|kind| node.kind.as_ref() == Some(&kind.id));
                let label = kind.and_then(|kind| KindLabel::new(&kind.label));
                let opens_roadmap = node.opens.is_some() || node.subtree.is_some();

                let prerequisites = node.prerequisites.iter().filter_map(|id| NodeId::new(id).ok());

                nodes.push(Node::new(
                    id,
                    label,
                    node.state.into(),
                    prerequisites.collect(),
                    opens_roadmap,
                ));
            }

            cursor = page.next_cursor;
            if cursor.is_none() {
                let labels = page.tree.kinds.iter().filter_map(|kind| KindLabel::new(&kind.label));
                return Ok(Roadmap::new(&page.tree.title, labels.collect(), nodes));
            }
        }
    }

    async fn read_brief(&self, tree: &TreeId, node: &NodeId) -> Result<Brief, RoadmapsError> {
        let arguments = json!({
            "treeId": tree.as_str(),
            "nodeIds": [node.as_str()],
            "fields": ["label", "description"],
        });
        let texts: NodeTextsIn = self.call(Self::GET_NODES, arguments).await?;
        let Some(text) = texts.nodes.first() else {
            return Err(RoadmapsError::Unreadable {
                tool: Self::GET_NODES,
                reason: format!("it holds no node {}", node.as_str()),
            });
        };

        let arguments = json!({
            "treeId": tree.as_str(),
            "fields": ["id", "state"],
            "limit": 1,
            "includeGuides": true,
        });
        let page: TreePageIn = self.call(Self::GET_TREE, arguments).await?;
        let guides = page
            .tree
            .guides
            .iter()
            .filter(|guide| guide.yours)
            .map(|guide| Guide::new(&guide.title, &guide.text))
            .collect();

        Ok(Brief::new(
            tree.clone(),
            node.clone(),
            &text.label,
            &text.description,
            guides,
        ))
    }
}
