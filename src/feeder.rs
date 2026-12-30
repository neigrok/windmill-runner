use std::time::{self, Duration};

use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};

use crate::domain::agent::{Agent, AgentState};
use crate::domain::feed::{Feed, Handout};
use crate::domain::roadmap::{KindLabel, NodeId, TreeId};
use crate::roadmaps::{Roadmaps, RoadmapsError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Checking,
    Handed {
        node: NodeId,
        label: String,
        message: String,
    },
    // The agent's own node again. What happens before it is typed can make it needless.
    Reminder {
        message: String,
    },
    Checked {
        ready: usize,
        has_current: bool,
    },
    Lost {
        reason: String,
    },
}

// Polls the roadmap, and hands the next node over once the agent is ready for it.
pub struct Feeder<R> {
    roadmaps: R,
    tree: TreeId,
    kind: KindLabel,
    every: Duration,
    feed: Feed,
}

impl<R: Roadmaps> Feeder<R> {
    pub fn new(roadmaps: R, tree: TreeId, kind: KindLabel, every: Duration) -> Feeder<R> {
        Feeder {
            roadmaps,
            tree,
            kind,
            every,
            feed: Feed::default(),
        }
    }

    // Until the agent is gone. An agent that gets ready is not kept waiting for the next poll.
    pub async fn run(mut self, mut agent: watch::Receiver<Agent>, news: UnboundedSender<News>) {
        loop {
            let seen = agent.borrow_and_update().clone();
            let _ = news.send(News::Checking);
            if let Err(error) = self.check(&seen, &news).await {
                let _ = news.send(News::Lost {
                    reason: error.to_string(),
                });
            }

            let due = Instant::now() + self.every;
            loop {
                tokio::select! {
                    () = sleep_until(due) => break,
                    changed = agent.changed() => {
                        if changed.is_err() {
                            return;
                        }
                        if agent.borrow_and_update().state() == AgentState::Ready {
                            break;
                        }
                    }
                }
            }
        }
    }

    async fn check(
        &mut self,
        agent: &Agent,
        news: &UnboundedSender<News>,
    ) -> Result<(), RoadmapsError> {
        let roadmap = self.roadmaps.read_roadmap(&self.tree).await?;

        let now = time::Instant::now();
        if agent.state() == AgentState::Ready
            && let Some(handout) = self.feed.next(&roadmap, &self.kind, agent, now)
        {
            let brief = self.roadmaps.read_brief(&self.tree, handout.node()).await?;
            let message = brief.message(&handout);

            match handout {
                Handout::Reminder(_) => {
                    let _ = news.send(News::Reminder { message });
                }
                Handout::New(node) | Handout::Again(node) | Handout::Forgotten(node) => {
                    self.feed.take(node.clone(), &roadmap);
                    let _ = news.send(News::Handed {
                        node,
                        label: brief.label().to_owned(),
                        message,
                    });
                }
            }
        }

        let _ = news.send(News::Checked {
            ready: roadmap.count_workable(&self.kind),
            has_current: self.feed.current().is_some(),
        });
        Ok(())
    }
}
