use std::time::Duration;

use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};

use crate::domain::agent::AgentState;
use crate::domain::feed::Feed;
use crate::domain::roadmap::{KindLabel, TreeId};
use crate::roadmaps::{Roadmaps, RoadmapsError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Checking,
    Handed {
        label: String,
        message: String,
        needs_fresh_conversation: bool,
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
    pub async fn run(
        mut self,
        mut agent: watch::Receiver<AgentState>,
        news: UnboundedSender<News>,
    ) {
        loop {
            let state = *agent.borrow_and_update();
            let _ = news.send(News::Checking);
            if let Err(error) = self.check(state, &news).await {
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
                        if *agent.borrow_and_update() == AgentState::Ready {
                            break;
                        }
                    }
                }
            }
        }
    }

    async fn check(
        &mut self,
        agent: AgentState,
        news: &UnboundedSender<News>,
    ) -> Result<(), RoadmapsError> {
        let roadmap = self.roadmaps.read_roadmap(&self.tree).await?;

        if agent == AgentState::Ready
            && let Some(handout) = self.feed.next(&roadmap, &self.kind)
        {
            let brief = self.roadmaps.read_brief(&self.tree, handout.node()).await?;
            self.feed.take(&handout, &roadmap);
            let _ = news.send(News::Handed {
                label: brief.label().to_owned(),
                message: brief.message(&handout),
                needs_fresh_conversation: handout.needs_fresh_conversation(),
            });
        }

        let _ = news.send(News::Checked {
            ready: roadmap.count_workable(&self.kind),
            has_current: self.feed.current().is_some(),
        });
        Ok(())
    }
}
