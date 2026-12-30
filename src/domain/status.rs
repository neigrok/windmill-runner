use std::fmt;

use crate::domain::agent::AgentState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    Connected { ready: usize },
    Lost { reason: String },
}

// How far the next node is on its way to the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handover {
    Done,
    Coming,
    HeldByDraft,
    Failed,
}

// The one line the runner adds under the agent: its roadmap, how the polling goes, and the node being worked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub roadmap: String,
    pub link: Link,
    pub is_checking: bool,
    pub current: Option<String>,
    pub agent: AgentState,
    pub handover: Handover,
}

impl Status {
    pub fn new(roadmap: &str) -> Status {
        Status {
            roadmap: roadmap.to_owned(),
            link: Link::Connecting,
            is_checking: false,
            current: None,
            agent: AgentState::Unheard,
            handover: Handover::Done,
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let dot = if self.is_checking { "◌" } else { "●" };
        match &self.link {
            Link::Connecting => write!(formatter, "◌ {} · connecting", self.roadmap)?,
            Link::Connected { ready } => {
                write!(formatter, "{dot} {} · polling, {ready} ready", self.roadmap)?;
            }
            Link::Lost { reason } => write!(formatter, "✗ {} · {reason}", self.roadmap)?,
        }

        let node = self.current.as_deref().unwrap_or("no node");
        let agent = match (self.agent, self.handover) {
            (AgentState::Unheard, _) => "the agent has not said it is ready",
            (AgentState::Working, _) => "working",
            (AgentState::Blocked, _) => "waits for you",
            (AgentState::Ready, Handover::HeldByDraft) => "waits until you send your text",
            (AgentState::Ready, Handover::Coming) => "handing it over",
            (AgentState::Ready, Handover::Failed) => "did not start on it",
            (AgentState::Ready, Handover::Done) if self.current.is_some() => {
                "stopped, its node is still open"
            }
            (AgentState::Ready, Handover::Done) => "ready",
        };
        write!(formatter, " │ {node} · {agent}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_shows_the_roadmap_the_polling_and_the_current_node() {
        let status = Status {
            link: Link::Connected { ready: 3 },
            current: Some("Big task".to_owned()),
            agent: AgentState::Working,
            ..Status::new("Synthetic roadmap")
        };

        assert_eq!(
            status.to_string(),
            "● Synthetic roadmap · polling, 3 ready │ Big task · working"
        );
    }
}
