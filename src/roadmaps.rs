use std::future::Future;

use thiserror::Error;

use crate::domain::brief::Brief;
use crate::domain::roadmap::{NodeId, Roadmap};

#[derive(Debug, Error)]
pub enum RoadmapsError {
    #[error("Windmill did not answer {tool}: {reason}")]
    Unanswered { tool: &'static str, reason: String },
    #[error(
        "Windmill refused the agent's key. Make a new one and put it where keyCommand reads it"
    )]
    KeyRefused,
    #[error("Windmill refused {tool}: {reason}")]
    Refused { tool: &'static str, reason: String },
    #[error("Windmill's answer to {tool} could not be read: {reason}")]
    Unreadable { tool: &'static str, reason: String },
}

// Where the agent's work comes from: one roadmap.
pub trait Roadmaps {
    fn read_roadmap(&self) -> impl Future<Output = Result<Roadmap, RoadmapsError>>;

    fn read_brief(&self, node: &NodeId) -> impl Future<Output = Result<Brief, RoadmapsError>>;
}
