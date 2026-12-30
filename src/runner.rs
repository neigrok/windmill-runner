use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::coding_agent::{CodingAgent, Opening};
use crate::domain::brief::Nudge;
use crate::domain::errand::{Errand, SessionId};
use crate::domain::roadmap::{KindLabel, NodeId, Standing, TreeId};
use crate::domain::step::{Held, SessionState, Step, Telling};
use crate::errand_store::{ErrandStore, ErrandStoreError};
use crate::roadmaps::{Roadmaps, RoadmapsError};
use crate::terminals::{Terminals, TerminalsError};
use crate::worktrees::{Worktrees, WorktreesError};

#[derive(Debug, Error)]
pub enum RunnerError {
    #[error(transparent)]
    Roadmaps(#[from] RoadmapsError),
    #[error(transparent)]
    Terminals(#[from] TerminalsError),
    #[error(transparent)]
    Worktrees(#[from] WorktreesError),
    #[error(transparent)]
    Errands(#[from] ErrandStoreError),
    #[error("{}: its program ended before the session started. The screen says:\n{screen}", node.as_str())]
    NotStarted { node: NodeId, screen: String },
    #[error("the roadmap's legend has no kind with the agent's label")]
    KindGone,
}

impl RunnerError {
    // Whether a later round can go better with nothing changed in the runner's own setup.
    pub fn can_pass(&self) -> bool {
        match self {
            RunnerError::Roadmaps(RoadmapsError::KeyRefused) | RunnerError::NotStarted { .. } => {
                false
            }
            RunnerError::Roadmaps(
                RoadmapsError::Unanswered { .. }
                | RoadmapsError::Refused { .. }
                | RoadmapsError::Unreadable { .. },
            )
            | RunnerError::Terminals(_)
            | RunnerError::Worktrees(_)
            | RunnerError::Errands(_)
            | RunnerError::KindGone => true,
        }
    }
}

// One agent at work: each round it looks at its terminals and the roadmap, and does one step.
pub struct Runner<R, T> {
    roadmaps: R,
    terminals: T,
    worktrees: Worktrees,
    errands: ErrandStore,
    coding_agent: Box<dyn CodingAgent>,
    tree: TreeId,
    kind: KindLabel,
    tellings: HashMap<NodeId, Telling>,
    settled_rounds: HashMap<NodeId, u32>,
    has_looked: bool,
}

impl<R: Roadmaps, T: Terminals> Runner<R, T> {
    pub fn new(
        roadmaps: R,
        terminals: T,
        worktrees: Worktrees,
        errands: ErrandStore,
        coding_agent: Box<dyn CodingAgent>,
        tree: TreeId,
        kind: KindLabel,
    ) -> Runner<R, T> {
        Runner {
            roadmaps,
            terminals,
            worktrees,
            errands,
            coding_agent,
            tree,
            kind,
            tellings: HashMap::new(),
            settled_rounds: HashMap::new(),
            has_looked: false,
        }
    }

    // Until it is told to stop or cannot go on. Its sessions stay open either way.
    pub async fn run(
        &mut self,
        every: Duration,
        stop: &CancellationToken,
    ) -> Result<(), RunnerError> {
        let mut said = None;

        loop {
            let Some(done) = stop.run_until_cancelled(self.do_round()).await else {
                return Ok(());
            };
            let news = match done {
                Ok(news) => news,
                Err(error) if self.has_looked && error.can_pass() => {
                    Some(format!("{error}. Trying again"))
                }
                Err(error) => return Err(error),
            };

            if news != said {
                if let Some(news) = &news {
                    eprintln!("{news}");
                }
                said = news;
            }
            if stop.run_until_cancelled(tokio::time::sleep(every)).await.is_none() {
                return Ok(());
            }
        }
    }

    // Answers what a person may want to know, which is nothing while a session works.
    pub async fn do_round(&mut self) -> Result<Option<String>, RunnerError> {
        let step = self.look().await?;
        self.has_looked = true;

        match step {
            Step::Wait => Ok(None),
            Step::LetGo { errand } => self.let_go(&errand).await.map(Some),
            Step::Open { node } => {
                let brief = self.roadmaps.read_brief(&node).await?;
                let errand = Errand::new(node, SessionId::random(), SystemTime::now());
                let message = match self.worktrees.open(errand.node()).await?.is_new {
                    true => brief.first_message(),
                    false => brief.takeover_message(),
                };
                self.open(&errand, Opening::New, &message).await.map(Some)
            }
            Step::Resume { errand } => {
                self.nudge(&errand, Nudge::Unlocked, Telling::Told).await.map(Some)
            }
            Step::Reopen { errand } => {
                let message = Nudge::Unlocked.message(&self.tree, errand.node());
                self.open(&errand, Opening::Resumed, &message).await.map(Some)
            }
            Step::Remind { errand } => {
                self.nudge(&errand, Nudge::Reminder, Telling::Reminded).await.map(Some)
            }
            Step::TakeOver { errand } => {
                let brief = self.roadmaps.read_brief(errand.node()).await?;
                self.terminals.close(errand.session()).await?;
                let errand = errand.with_session(SessionId::random());
                self.open(&errand, Opening::New, &brief.takeover_message()).await.map(Some)
            }
            Step::CallOwner { node, reason } => Ok(Some(format!("{}: {reason}", node.as_str()))),
            Step::Stop { node, screen } => Err(RunnerError::NotStarted { node, screen }),
        }
    }

    async fn look(&mut self) -> Result<Step, RunnerError> {
        // The terminals come first: a session that ends in between has already changed the roadmap.
        let mut sessions = Vec::new();
        for errand in self.errands.find_all()? {
            let state = self.terminals.state(errand.session()).await?;
            let is_lost = matches!(
                &state,
                SessionState::NotStarted { screen }
                    if self.coding_agent.has_lost_conversation(errand.session(), screen)
            );
            let session = if is_lost { SessionState::Lost } else { state };
            sessions.push((errand, session));
        }
        let roadmap = self.roadmaps.read_roadmap().await?;

        // Without it every held node would look handed over, and be let go.
        if !roadmap.has_kind(&self.kind) {
            return Err(RunnerError::KindGone);
        }

        // A node that locked again is told anew once it unlocks.
        for (errand, _) in &sessions {
            let node = errand.node();
            match roadmap.standing(node, &self.kind) {
                Standing::Workable => {
                    self.settled_rounds.remove(node);
                }
                Standing::Waiting | Standing::NotOurs => {
                    self.tellings.remove(node);
                    *self.settled_rounds.entry(node.clone()).or_default() += 1;
                }
            }
        }
        let held: Vec<Held> = sessions
            .into_iter()
            .map(|(errand, session)| {
                let telling = self.tellings.get(errand.node()).copied().unwrap_or(Telling::Untold);
                let settled = self.settled_rounds.get(errand.node()).copied().unwrap_or_default();
                Held::new(errand, session, telling, settled)
            })
            .collect();

        Ok(Step::decide(&roadmap, &self.kind, &held))
    }

    async fn open(
        &mut self,
        errand: &Errand,
        opening: Opening,
        message: &str,
    ) -> Result<String, RunnerError> {
        let worktree = self.worktrees.open(errand.node()).await?;
        let launch = self.coding_agent.launch(errand, opening, message, &worktree.folder);

        // On disk before its terminal opens, so a runner that is cut short finds the session again.
        self.errands.save(errand)?;
        self.terminals.close(errand.session()).await?;
        self.terminals.open(&launch).await?;
        self.tellings.insert(errand.node().clone(), Telling::Told);

        let session = errand.session().as_uuid();
        Ok(format!(
            "{}: session {session} is open in herdr",
            errand.node().as_str()
        ))
    }

    async fn nudge(
        &mut self,
        errand: &Errand,
        nudge: Nudge,
        telling: Telling,
    ) -> Result<String, RunnerError> {
        self.terminals.type_in(errand.session(), &nudge.message(&self.tree, errand.node())).await?;
        self.tellings.insert(errand.node().clone(), telling);

        let node = errand.node().as_str();
        match nudge {
            Nudge::Unlocked => Ok(format!("{node}: its session goes on")),
            Nudge::Reminder => Ok(format!("{node}: its session stopped early and is reminded")),
        }
    }

    async fn let_go(&mut self, errand: &Errand) -> Result<String, RunnerError> {
        self.terminals.close(errand.session()).await?;
        let closed = self.worktrees.close(errand.node()).await;
        self.errands.remove(errand.node())?;
        self.settled_rounds.remove(errand.node());

        let node = errand.node().as_str();
        match closed {
            Ok(()) => Ok(format!("{node}: no longer the agent's, so it is let go")),
            Err(error) => Ok(format!(
                "{node}: no longer the agent's, so it is let go. Its worktree stays at {}: {error}",
                self.worktrees.path(errand.node()).display()
            )),
        }
    }
}
