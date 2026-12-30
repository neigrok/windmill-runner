use std::future::Future;

use thiserror::Error;

use crate::domain::brief::Brief;
use crate::domain::roadmap::{NodeId, Roadmap, TreeId};

#[derive(Debug, Error)]
pub enum RoadmapsError {
    #[error("Windmill did not answer {tool}: {reason}")]
    Unanswered { tool: &'static str, reason: String },
    #[error("not signed in. `Sign in again` is in the runner's menu")]
    SignedOut,
    #[error("Windmill refused {tool}: {reason}")]
    Refused { tool: &'static str, reason: String },
    #[error("Windmill's answer to {tool} could not be read: {reason}")]
    Unreadable { tool: &'static str, reason: String },
}

// One of the person's roadmaps, as the list of them shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoadmapEntry {
    pub id: TreeId,
    pub title: String,
    pub done: u64,
    pub total: u64,
}

// Where the agent's work comes from.
pub trait Roadmaps {
    fn list_roadmaps(&self) -> impl Future<Output = Result<Vec<RoadmapEntry>, RoadmapsError>>;

    fn read_roadmap(&self, tree: &TreeId) -> impl Future<Output = Result<Roadmap, RoadmapsError>>;

    fn read_brief(
        &self,
        tree: &TreeId,
        node: &NodeId,
    ) -> impl Future<Output = Result<Brief, RoadmapsError>>;
}
