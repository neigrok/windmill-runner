use std::path::Path;
use std::time::Duration;

use windmill_runner::domain::brief::{Brief, Guide};
use windmill_runner::domain::catalogue::{Folder, FolderId, RoadmapEntry};
use windmill_runner::domain::roadmap::{KindLabel, Node, NodeId, NodeState, Roadmap, TreeId};
use windmill_runner::roadmaps::{Roadmaps, RoadmapsError};
use windmill_runner::sign_in::SignIn;
use windmill_runner::windmill::Windmill;

use crate::stand_in::StandIn;

const HOUR: Duration = Duration::from_secs(3600);

async fn windmill(stand_in: &StandIn, folder: &Path) -> Windmill {
    let http = reqwest::Client::new();
    let store = stand_in.sign_in(folder, HOUR).await;
    let sign_in = SignIn::new(http.clone(), &stand_in.endpoint, store);

    Windmill::new(http, &stand_in.endpoint, sign_in)
}

fn tree() -> TreeId {
    TreeId::new("t_1").unwrap()
}

#[tokio::test]
async fn a_roadmap_is_read_to_its_last_page_and_again_after_a_refused_call() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = StandIn::new().await;
    let windmill = windmill(&stand_in, folder.path()).await;
    let node = |id: &str, kind: &str, state: NodeState, behind: &[&str], opens_roadmap: bool| {
        let id = NodeId::new(id).unwrap();
        let prerequisites = behind.iter().map(|id| NodeId::new(id).unwrap()).collect();
        Node::new(
            id,
            KindLabel::new(kind),
            state,
            prerequisites,
            opens_roadmap,
        )
    };
    let kinds = ["Owner", "Developer"].map(|label| KindLabel::new(label).unwrap());
    let expected = Roadmap::new(
        "Synthetic roadmap",
        kinds.to_vec(),
        vec![
            node("owner-task", "Owner", NodeState::Available, &[], false),
            node(
                "split-task",
                "Developer",
                NodeState::Locked,
                &["owner-task"],
                true,
            ),
            node("big-task", "Developer", NodeState::Available, &[], false),
        ],
    );

    assert_eq!(windmill.read_roadmap(&tree()).await.unwrap(), expected);
    stand_in.refuse_next("roadmap_get_tree");
    assert_eq!(
        windmill.read_roadmap(&tree()).await.unwrap_err().to_string(),
        "Windmill refused roadmap_get_tree: it answered 503 Service Unavailable"
    );
    assert_eq!(windmill.read_roadmap(&tree()).await.unwrap(), expected);
}

#[tokio::test]
async fn the_persons_roadmaps_are_listed_with_their_folders_and_those_inside_them() {
    let folder = tempfile::tempdir().unwrap();
    let windmill = windmill(&StandIn::new().await, folder.path()).await;
    let entry =
        |id: &str, title: &str, done: u64, total: u64, folder: Option<Folder>| RoadmapEntry {
            id: TreeId::new(id).unwrap(),
            title: title.to_owned(),
            done,
            total,
            folder,
        };

    let work = Folder {
        id: FolderId::new("folder-1"),
        name: "Work".to_owned(),
    };
    assert_eq!(
        windmill.list_roadmaps().await.unwrap(),
        [
            entry("t_1", "Synthetic roadmap", 1, 4, Some(work)),
            entry("t_3", "Small roadmap", 0, 2, None),
        ]
    );
    assert_eq!(
        windmill.list_inside(&tree()).await.unwrap(),
        [
            entry("t_2", "Split task", 0, 0, None),
            entry("t_00000000000000aa", "Roadmap inside a node", 0, 3, None),
        ]
    );
}

#[tokio::test]
async fn a_brief_holds_the_nodes_words_and_only_the_owners_guides() {
    let folder = tempfile::tempdir().unwrap();
    let windmill = windmill(&StandIn::new().await, folder.path()).await;
    let node = NodeId::new("big-task").unwrap();

    let brief = windmill.read_brief(&tree(), &node).await.unwrap();

    let guides = vec![Guide::new("Original roadmap", "Write simply.")];
    assert_eq!(
        brief,
        Brief::new(tree(), node, "Big task", "Do the big task.", guides)
    );
}

#[tokio::test]
async fn a_call_whose_token_is_refused_goes_out_again_with_a_new_one() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = StandIn::new().await;
    let windmill = windmill(&stand_in, folder.path()).await;
    stand_in.refuse_access();

    assert!(windmill.list_roadmaps().await.is_ok());
    assert_eq!(stand_in.turns(), 1);
}

#[tokio::test]
async fn a_call_after_the_sign_in_ended_asks_for_a_new_one_and_shows_no_token() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = StandIn::new().await;
    let windmill = windmill(&stand_in, folder.path()).await;
    stand_in.refuse_access();
    stand_in.end();

    let refused = windmill.list_roadmaps().await.unwrap_err();

    assert!(matches!(refused, RoadmapsError::SignedOut));
    assert!(!format!("{refused} {refused:?}").contains("access-0"));
}
