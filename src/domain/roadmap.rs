use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error(
    "{value:?} cannot be an id: it takes 1 to 128 letters, digits, `-` or `_`, and no `-` in front"
)]
pub struct IdError {
    value: String,
}

// An id is typed into the agent, so nothing that means more than itself passes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct SafeId(String);

impl SafeId {
    const LONGEST: usize = 128;

    fn new(value: &str) -> Result<SafeId, IdError> {
        let has_safe_characters =
            value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
        let has_safe_length = !value.is_empty() && value.len() <= Self::LONGEST;

        if !has_safe_characters || !has_safe_length || value.starts_with('-') {
            return Err(IdError {
                value: value.to_owned(),
            });
        }

        Ok(SafeId(value.to_owned()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TreeId(SafeId);

impl TreeId {
    pub fn new(value: &str) -> Result<TreeId, IdError> {
        SafeId::new(value).map(TreeId)
    }

    // The id as Windmill makes it, alone or in a roadmap's address.
    pub fn find_in(text: &str) -> Option<TreeId> {
        let is_between = |character: char| !character.is_ascii_alphanumeric() && character != '_';
        let mut words = text.split(is_between);

        words.find_map(|word| {
            let digits = word.strip_prefix("t_")?;
            let is_hex = digits.bytes().all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
            if !is_hex || digits.len() != 16 {
                return None;
            }

            TreeId::new(word).ok()
        })
    }

    pub fn as_str(&self) -> &str {
        &self.0.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(SafeId);

impl NodeId {
    pub fn new(value: &str) -> Result<NodeId, IdError> {
        SafeId::new(value).map(NodeId)
    }

    pub fn as_str(&self) -> &str {
        &self.0.0
    }
}

// A kind by the label its legend shows, trimmed and in lower case. Its id can say anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindLabel(String);

impl KindLabel {
    pub fn new(label: &str) -> Option<KindLabel> {
        let label = label.trim().to_ascii_lowercase();
        if label.is_empty() {
            return None;
        }

        Some(KindLabel(label))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeState {
    Locked,
    Available,
    Complete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    id: NodeId,
    kind: Option<KindLabel>,
    state: NodeState,
    prerequisites: Vec<NodeId>,
    opens_roadmap: bool,
}

impl Node {
    pub fn new(
        id: NodeId,
        kind: Option<KindLabel>,
        state: NodeState,
        prerequisites: Vec<NodeId>,
        opens_roadmap: bool,
    ) -> Node {
        Node {
            id,
            kind,
            state,
            prerequisites,
            opens_roadmap,
        }
    }

    pub fn id(&self) -> &NodeId {
        &self.id
    }

    pub fn standing(&self, kind: &KindLabel) -> Standing {
        if self.opens_roadmap || self.kind.as_ref() != Some(kind) {
            return Standing::NotOurs;
        }

        match self.state {
            NodeState::Locked => Standing::Waiting,
            NodeState::Available => Standing::Workable,
            NodeState::Complete => Standing::NotOurs,
        }
    }
}

// What a node is to an agent of one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Workable,
    Waiting,
    NotOurs,
}

// The nodes of one roadmap, in the order its author gave them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roadmap {
    title: String,
    kinds: Vec<KindLabel>,
    nodes: Vec<Node>,
}

impl Roadmap {
    pub fn new(title: &str, kinds: Vec<KindLabel>, nodes: Vec<Node>) -> Roadmap {
        Roadmap {
            title: title.to_owned(),
            kinds,
            nodes,
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn kinds(&self) -> &[KindLabel] {
        &self.kinds
    }

    pub fn count_workable(&self, kind: &KindLabel) -> usize {
        self.nodes.iter().filter(|node| node.standing(kind) == Standing::Workable).count()
    }

    pub fn standing(&self, id: &NodeId, kind: &KindLabel) -> Standing {
        self.nodes
            .iter()
            .find(|node| node.id() == id)
            .map_or(Standing::NotOurs, |node| node.standing(kind))
    }

    pub fn prerequisites(&self, id: &NodeId) -> &[NodeId] {
        self.nodes
            .iter()
            .find(|node| node.id() == id)
            .map_or(&[], |node| node.prerequisites.as_slice())
    }

    // A held node that can be worked again comes before any new one. `held` is in the order the nodes were taken.
    pub fn next_node(&self, kind: &KindLabel, held: &[&NodeId]) -> Option<&NodeId> {
        let workable: Vec<&NodeId> = self
            .nodes
            .iter()
            .filter(|node| node.standing(kind) == Standing::Workable)
            .map(Node::id)
            .collect();

        held.iter()
            .find_map(|id| workable.iter().find(|workable_id| *workable_id == id))
            .or(workable.first())
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_roadmaps_id_is_found_alone_and_in_every_address_windmill_gives_it() {
        let find = |text: &str| TreeId::find_in(text).map(|tree| tree.as_str().to_owned());
        let id = Some("t_00000000000000aa".to_owned());

        assert_eq!(find(" t_00000000000000aa "), id);
        assert_eq!(find("https://example.com/#/app/t_00000000000000aa"), id);
        assert_eq!(
            find("https://example.com/t/t_00000000000000aa#?step=big-task"),
            id
        );
        assert_eq!(
            find("https://example.com/#/app/t_00000000000000aa/coach?step=t_00000000000000bb"),
            id
        );

        assert_eq!(find("t_00000000000000a"), None);
        assert_eq!(find("t_00000000000000aaa"), None);
        assert_eq!(find("t_shirts_and_trainers"), None);
        assert_eq!(find("https://example.com/#/app/roadmaps"), None);
    }

    fn node(id: &str, kind: &str, state: NodeState) -> Node {
        Node::new(
            NodeId::new(id).unwrap(),
            KindLabel::new(kind),
            state,
            vec![],
            false,
        )
    }

    #[test]
    fn a_new_node_is_the_first_available_one_of_the_kind_that_opens_no_roadmap() {
        let developer = KindLabel::new("Developer").unwrap();
        let split_task = Node::new(
            NodeId::new("split-task").unwrap(),
            KindLabel::new("Developer"),
            NodeState::Available,
            vec![],
            true,
        );
        let roadmap = Roadmap::new(
            "Synthetic roadmap",
            vec![],
            vec![
                node("done-task", "Developer", NodeState::Complete),
                node("locked-task", "Developer", NodeState::Locked),
                node("owner-task", "Owner", NodeState::Available),
                node("task-without-kind", " ", NodeState::Available),
                split_task,
                node("big-task", " DEVELOPER ", NodeState::Available),
                node("small-task", "Developer", NodeState::Available),
            ],
        );

        let next = roadmap.next_node(&developer, &[]);

        assert_eq!(next, Some(&NodeId::new("big-task").unwrap()));
    }

    #[test]
    fn a_held_node_that_can_be_worked_again_comes_first_in_the_order_it_was_taken() {
        let developer = KindLabel::new("Developer").unwrap();
        let roadmap = Roadmap::new(
            "Synthetic roadmap",
            vec![],
            vec![
                node("new-task", "Developer", NodeState::Available),
                node("taken-third", "Developer", NodeState::Available),
                node("taken-second", "Developer", NodeState::Available),
                node("taken-first", "Developer", NodeState::Locked),
            ],
        );

        let taken_first = NodeId::new("taken-first").unwrap();
        let taken_second = NodeId::new("taken-second").unwrap();
        let taken_third = NodeId::new("taken-third").unwrap();
        let next = roadmap.next_node(&developer, &[&taken_first, &taken_second, &taken_third]);

        assert_eq!(next, Some(&taken_second));
    }

    #[test]
    fn a_held_node_stands_as_workable_waiting_or_no_longer_ours() {
        let developer = KindLabel::new("Developer").unwrap();
        let split_task = Node::new(
            NodeId::new("split-task").unwrap(),
            KindLabel::new("Developer"),
            NodeState::Locked,
            vec![],
            true,
        );
        let roadmap = Roadmap::new(
            "Synthetic roadmap",
            vec![],
            vec![
                node("big-task", "Developer", NodeState::Available),
                node("task-with-question", "Developer", NodeState::Locked),
                node("done-task", "Developer", NodeState::Complete),
                node("handed-over-task", "Designer", NodeState::Available),
                split_task,
            ],
        );

        let held = [
            "big-task",
            "task-with-question",
            "done-task",
            "handed-over-task",
            "split-task",
            "deleted-task",
        ];
        let standings = held.map(|id| roadmap.standing(&NodeId::new(id).unwrap(), &developer));

        assert_eq!(
            standings,
            [
                Standing::Workable,
                Standing::Waiting,
                Standing::NotOurs,
                Standing::NotOurs,
                Standing::NotOurs,
                Standing::NotOurs,
            ]
        );
    }

    #[test]
    fn an_id_that_could_leave_its_folder_or_read_as_an_option_is_refused() {
        let too_long = "a".repeat(129);
        let values = [
            "../other",
            "a/b",
            "a b",
            "-force",
            "",
            &too_long,
            "big-task",
            "Big_Task_2",
        ];

        let accepted: Vec<&str> =
            values.into_iter().filter(|value| NodeId::new(value).is_ok()).collect();

        assert_eq!(accepted, ["big-task", "Big_Task_2"]);
    }
}
