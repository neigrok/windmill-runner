use std::future::Future;

use thiserror::Error;

use crate::domain::brief::Brief;
use crate::domain::catalogue::RoadmapEntry;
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

// Where the agent's work comes from.
pub trait Roadmaps {
    // Those at the top. One inside a node is listed with the roadmap that holds the node.
    fn list_roadmaps(&self) -> impl Future<Output = Result<Vec<RoadmapEntry>, RoadmapsError>>;

    fn list_inside(
        &self,
        tree: &TreeId,
    ) -> impl Future<Output = Result<Vec<RoadmapEntry>, RoadmapsError>> + Send;

    fn read_roadmap(&self, tree: &TreeId) -> impl Future<Output = Result<Roadmap, RoadmapsError>>;

    fn read_brief(
        &self,
        tree: &TreeId,
        node: &NodeId,
    ) -> impl Future<Output = Result<Brief, RoadmapsError>>;
}
