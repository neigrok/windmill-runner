use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use tempfile::TempDir;
use windmill_runner::claude::ClaudeCode;
use windmill_runner::domain::brief::Brief;
use windmill_runner::domain::errand::SessionId;
use windmill_runner::domain::roadmap::{KindLabel, Node, NodeId, NodeState, Roadmap, TreeId};
use windmill_runner::domain::step::SessionState;
use windmill_runner::errand_store::ErrandStore;
use windmill_runner::roadmaps::{Roadmaps, RoadmapsError};
use windmill_runner::runner::Runner;
use windmill_runner::terminals::{Launch, Terminals, TerminalsError};
use windmill_runner::worktrees::Worktrees;

// What the runner looks at and changes, shared by the fakes and the test.
#[derive(Default)]
pub struct Scene {
    pub nodes: Vec<(&'static str, NodeState)>,
    pub sessions: HashMap<SessionId, (NodeId, SessionState)>,
    pub failures: VecDeque<RoadmapsError>,
    pub completes_when_looked_at: Option<&'static str>,
    pub kind_is_gone: bool,
    pub opens_fail: bool,
    pub events: Vec<String>,
}

pub struct FakeRoadmaps(Rc<RefCell<Scene>>);

impl Roadmaps for FakeRoadmaps {
    async fn read_roadmap(&self) -> Result<Roadmap, RoadmapsError> {
        if let Some(failure) = self.0.borrow_mut().failures.pop_front() {
            return Err(failure);
        }

        let scene = self.0.borrow();
        let nodes = scene.nodes.iter().map(|(id, state)| {
            let id = NodeId::new(id).unwrap();
            Node::new(id, KindLabel::new("Developer"), *state, false)
        });
        let kinds = if scene.kind_is_gone {
            None
        } else {
            KindLabel::new("Developer")
        };
        Ok(Roadmap::new(kinds.into_iter().collect(), nodes.collect()))
    }

    async fn read_brief(&self, node: &NodeId) -> Result<Brief, RoadmapsError> {
        let tree = TreeId::new("t_0000000000000001").unwrap();
        Ok(Brief::new(
            tree,
            node.clone(),
            "Synthetic label",
            "Synthetic description",
            vec![],
        ))
    }
}

pub struct FakeTerminals(Rc<RefCell<Scene>>);

impl Terminals for FakeTerminals {
    async fn state(&self, session: SessionId) -> Result<SessionState, TerminalsError> {
        let mut scene = self.0.borrow_mut();
        if let Some(id) = scene.completes_when_looked_at.take() {
            scene.set_node(id, NodeState::Complete);
        }

        Ok(scene.sessions.get(&session).map_or(SessionState::Absent, |(_, state)| state.clone()))
    }

    async fn open(&self, launch: &Launch) -> Result<(), TerminalsError> {
        let mut scene = self.0.borrow_mut();
        if scene.opens_fail {
            return Err(TerminalsError::Silent {
                method: "terminal.run",
            });
        }
        let opened_by = launch.arguments[launch.arguments.len() - 3].clone();
        scene.events.push(format!("open {} {opened_by}", launch.node.as_str()));
        scene.sessions.insert(launch.session, (launch.node.clone(), SessionState::Working));

        Ok(())
    }

    async fn type_in(&self, session: SessionId, text: &str) -> Result<(), TerminalsError> {
        let mut scene = self.0.borrow_mut();
        let first_sentence = text.split_inclusive(['.', ',']).next().unwrap_or_default().to_owned();
        scene.events.push(format!("type {first_sentence}"));
        let Some((_, state)) = scene.sessions.get_mut(&session) else {
            return Err(TerminalsError::NoTerminal);
        };
        *state = SessionState::Working;

        Ok(())
    }

    async fn close(&self, session: SessionId) -> Result<(), TerminalsError> {
        let mut scene = self.0.borrow_mut();
        if let Some((node, _)) = scene.sessions.remove(&session) {
            scene.events.push(format!("close {}", node.as_str()));
        }

        Ok(())
    }
}

impl Scene {
    pub fn set_node(&mut self, id: &str, state: NodeState) {
        let node = self.nodes.iter_mut().find(|(node, _)| *node == id).unwrap();
        node.1 = state;
    }

    pub fn set_session(&mut self, id: &str, state: SessionState) {
        let session = self.sessions.values_mut().find(|(node, _)| node.as_str() == id).unwrap();
        session.1 = state;
    }

    pub fn take_events(&mut self) -> Vec<String> {
        std::mem::take(&mut self.events)
    }
}

pub struct World {
    folder: TempDir,
    pub scene: Rc<RefCell<Scene>>,
}

impl World {
    pub fn new(nodes: &[(&'static str, NodeState)]) -> World {
        let folder = tempfile::tempdir().unwrap();
        let origin = folder.path().join("origin");
        let clone = folder.path().join("clone");
        fs::create_dir_all(&origin).unwrap();
        Self::git(&origin, &["init", "--quiet", "--initial-branch", "main"]);
        Self::git(
            &origin,
            &[
                "commit",
                "--quiet",
                "--allow-empty",
                "--message",
                "Original",
            ],
        );
        Self::git(
            &origin,
            &["clone", "--quiet", ".", &clone.to_string_lossy()],
        );

        let scene = Scene {
            nodes: nodes.to_vec(),
            ..Scene::default()
        };
        World {
            folder,
            scene: Rc::new(RefCell::new(scene)),
        }
    }

    // A runner as it starts, with nothing in memory. The one before it has to be gone.
    pub async fn start_runner(&self) -> Runner<FakeRoadmaps, FakeTerminals> {
        let tree = TreeId::new("t_0000000000000001").unwrap();
        let clone = self.folder.path().join("clone");
        let claude = Box::new(ClaudeCode {
            program: PathBuf::from("synthetic-claude"),
            model: "synthetic-model".to_owned(),
            settings: PathBuf::from("/synthetic/permissions.json"),
            permissions: "{}".to_owned(),
            endpoint: "https://example.com/mcp".to_owned(),
            key_command: "synthetic-command".to_owned(),
        });

        Runner::new(
            FakeRoadmaps(Rc::clone(&self.scene)),
            FakeTerminals(Rc::clone(&self.scene)),
            Worktrees::new(&clone, &self.worktrees(), tree).await.unwrap(),
            ErrandStore::new(&self.folder.path().join("errands")).unwrap(),
            claude,
            TreeId::new("t_0000000000000001").unwrap(),
            KindLabel::new("Developer").unwrap(),
        )
    }

    pub fn worktree_names(&self) -> Vec<String> {
        let folders = fs::read_dir(self.worktrees()).unwrap();
        let mut names: Vec<String> =
            folders.map(|folder| folder.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();

        names
    }

    pub fn worktrees(&self) -> PathBuf {
        self.folder.path().join("worktrees")
    }

    fn git(folder: &Path, arguments: &[&str]) {
        let status = Command::new("git")
            .args([
                "-c",
                "user.name=John Doe",
                "-c",
                "user.email=john@example.com",
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(arguments)
            .current_dir(folder)
            .status()
            .unwrap();
        assert!(status.success());
    }
}
