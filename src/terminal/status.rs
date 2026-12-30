use unicode_width::UnicodeWidthStr;

use crate::domain::agent::AgentState;
use crate::terminal::screen::cut;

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

    // What the agent does is the last to give way in a narrow window, and the roadmap's title the first.
    pub fn line(&self, columns: usize) -> String {
        let (dot, link) = match &self.link {
            Link::Connecting => ("◌", "connecting".to_owned()),
            Link::Connected { ready } => {
                let dot = if self.is_checking { "◌" } else { "●" };
                (dot, format!("polling, {ready} ready"))
            }
            Link::Lost { reason } => ("✗", reason.clone()),
        };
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

        let around = format!("{dot}  ·  │  · {agent}").width();
        let room = columns.saturating_sub(around);
        let titles = self.roadmap.width() + node.width();
        let link = cut(&link, room.saturating_sub(titles).max(room / 2));

        let room = room.saturating_sub(link.width());
        let roadmap = cut(
            &self.roadmap,
            room.saturating_sub(node.width()).max(room / 3),
        );
        let node = cut(node, room.saturating_sub(roadmap.width()));

        format!("{dot} {roadmap} · {link} │ {node} · {agent}")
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
            status.line(80),
            "● Synthetic roadmap · polling, 3 ready │ Big task · working"
        );
    }

    #[test]
    fn what_the_agent_does_is_seen_in_a_narrow_window_too() {
        let status = Status {
            link: Link::Connected { ready: 3 },
            current: Some("Big task with a long title".to_owned()),
            agent: AgentState::Blocked,
            ..Status::new("Synthetic roadmap with a title that is longer than most")
        };

        let lines = [100, 80, 60, 40].map(|columns| status.line(columns));

        assert_eq!(
            lines,
            [
                "● Synthetic roadmap with a title th… · polling, 3 ready │ Big task with a long title · waits for you",
                "● Synthetic roa… · polling, 3 ready │ Big task with a long title · waits for you",
                "● Synth… · polling, 3 ready │ Big task with… · waits for you",
                "● S… · polling… │ Big t… · waits for you",
            ]
        );
    }

    #[test]
    fn a_long_reason_leaves_room_for_the_node() {
        let status = Status {
            link: Link::Lost {
                reason: "Windmill refused roadmap_get_tree: it answered 503 Service Unavailable"
                    .to_owned(),
            },
            current: Some("Big task".to_owned()),
            agent: AgentState::Working,
            ..Status::new("Synthetic roadmap")
        };

        assert_eq!(
            status.line(80),
            "✗ Synthetic roadmap · Windmill refused roadmap_get_tree: i… │ Big task · working"
        );
    }
}
