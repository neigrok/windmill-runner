use std::cell::RefCell;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::rc::Rc;
use std::time::Duration;

use pty_process::Command;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use windmill_runner::domain::agent::Agent;
use windmill_runner::domain::brief::Brief;
use windmill_runner::domain::catalogue::RoadmapEntry;
use windmill_runner::domain::roadmap::{KindLabel, Node, NodeId, NodeState, Roadmap, TreeId};
use windmill_runner::feeder::Feeder;
use windmill_runner::roadmaps::{Roadmaps, RoadmapsError};
use windmill_runner::terminal::proxy::Proxy;
use windmill_runner::terminal::screen::Size;
use windmill_runner::terminal::tty::Input;

// A roadmap of two nodes in a folder. A node is complete once `<id>.done` is there, and locked while `<id>.asks` is.
struct FolderRoadmap(PathBuf);

impl Roadmaps for FolderRoadmap {
    async fn list_roadmaps(&self) -> Result<Vec<RoadmapEntry>, RoadmapsError> {
        Ok(vec![])
    }

    async fn list_inside(&self, _tree: &TreeId) -> Result<Vec<RoadmapEntry>, RoadmapsError> {
        Ok(vec![])
    }

    async fn read_roadmap(&self, _tree: &TreeId) -> Result<Roadmap, RoadmapsError> {
        let developer = KindLabel::new("Developer").unwrap();
        let nodes = ["one", "two"].map(|id| {
            let has = |mark: &str| self.0.join(format!("{id}.{mark}")).exists();
            let state = match (has("done"), has("asks")) {
                (true, _) => NodeState::Complete,
                (false, true) => NodeState::Locked,
                (false, false) => NodeState::Available,
            };
            Node::new(
                NodeId::new(id).unwrap(),
                Some(developer.clone()),
                state,
                vec![],
                false,
            )
        });

        Ok(Roadmap::new(
            "Synthetic roadmap",
            vec![developer],
            nodes.to_vec(),
        ))
    }

    // It takes as long as a file `slow` is there, and says so with a file `reading`.
    async fn read_brief(&self, tree: &TreeId, node: &NodeId) -> Result<Brief, RoadmapsError> {
        while self.0.join("slow").exists() {
            fs::write(self.0.join("reading"), "").unwrap();
            sleep(Duration::from_millis(5)).await;
        }

        let label = format!("Task {}", node.as_str());

        Ok(Brief::new(
            tree.clone(),
            node.clone(),
            &label,
            "Do it.",
            vec![],
        ))
    }
}

#[derive(Clone, Default)]
struct Shown(Rc<RefCell<Vec<u8>>>);

impl Write for Shown {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Shown {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.borrow()).into_owned()
    }

    async fn wait_for(&self, text: &str) {
        while !self.text().contains(text) {
            sleep(Duration::from_millis(10)).await;
        }
    }
}

// Runs a shell script as the agent, while `person` presses keys and changes the window.
async fn run<P>(
    folder: &Path,
    script: &str,
    person: impl FnOnce(Shown, UnboundedSender<Vec<u8>>, watch::Sender<Size>) -> P,
) -> (ExitStatus, String)
where
    P: Future<Output = ()>,
{
    run_reminded(Duration::from_mins(10), folder, script, person).await
}

async fn run_reminded<P>(
    remind_after: Duration,
    folder: &Path,
    script: &str,
    person: impl FnOnce(Shown, UnboundedSender<Vec<u8>>, watch::Sender<Size>) -> P,
) -> (ExitStatus, String)
where
    P: Future<Output = ()>,
{
    let shown = Shown::default();
    let size = Size {
        rows: 24,
        columns: 100,
    };
    let (key_sender, keys) = unbounded_channel();
    let (size_sender, size_seen) = watch::channel(size);
    let mut input = Input {
        keys,
        size: size_seen,
    };

    let (news_sender, news) = unbounded_channel();
    let (agent, agent_seen) = watch::channel(Agent::new(remind_after));
    let feeder = Feeder::new(
        FolderRoadmap(folder.to_owned()),
        TreeId::new("t_1").unwrap(),
        KindLabel::new("Developer").unwrap(),
        Duration::from_millis(50),
    );
    let proxy = Proxy::new(shown.clone(), size, false, "Synthetic roadmap", agent);
    let command = Command::new("/bin/sh").args(["-c", script]).current_dir(folder);

    let all = async {
        tokio::join!(
            proxy.run(command, &mut input, news),
            feeder.run(agent_seen, news_sender),
            person(shown.clone(), key_sender, size_sender),
        )
    };
    let Ok((ended, (), ())) = timeout(Duration::from_secs(40), all).await else {
        panic!("the agent did not end:\n{:?}", shown.text());
    };

    (ended.unwrap(), shown.text())
}

const READY: &str = r"app=agent
ready() { printf '\033]7501;state=idle:app=%s\033\\' $app; }
working() { printf '\033]7501;state=working:app=%s\033\\' $app; }
stty -echo
";

#[tokio::test]
async fn an_agent_gets_the_next_node_each_time_it_is_ready() {
    let folder = tempfile::tempdir().unwrap();
    let script = [
        READY,
        "ready
        while read -r line; do
            working
            printf '%s\\n' \"$line\" | cut -c1-40 >> heard
            case \"$line\" in *'`one`'*) touch one.done;; *) touch two.done; exit 3;; esac
            ready
        done",
    ];

    let (ended, shown) = run(folder.path(), &script.concat(), async |_, _keys, _sizes| {}).await;

    assert_eq!(
        fs::read_to_string(folder.path().join("heard")).unwrap(),
        "Your node is `one` in the roadmap `t_1`:\nYour node is `two` in the roadmap `t_1`:\n"
    );
    assert_eq!(ended.code(), Some(3));
    assert!(shown.contains("● Synthetic roadmap · polling, 2 ready │ Task one · working"));
}

#[tokio::test]
async fn an_agent_forgets_the_node_before_unless_its_own_comes_back() {
    let folder = tempfile::tempdir().unwrap();
    let script = [
        READY,
        r#"app=claude-code; took=0; ready
        while read -r line; do
            working
            printf '%s\n' "$line" | cut -c1-40 >> heard
            case "$line" in /clear) ready; continue;; esac
            took=$((took + 1))
            case $took in
                1) touch one.asks;;
                2) rm one.asks; touch two.asks;;
                3) touch one.asks; (sleep 0.5; rm one.asks) &;;
                4) exit;;
            esac
            ready
        done"#,
    ];

    run(folder.path(), &script.concat(), async |_, _keys, _sizes| {}).await;

    assert_eq!(
        fs::read_to_string(folder.path().join("heard")).unwrap(),
        "Your node is `one` in the roadmap `t_1`:\n\
         /clear\n\
         Your node is `two` in the roadmap `t_1`:\n\
         /clear\n\
         Your node is `one` in the roadmap `t_1`:\n\
         Your node `one` in the roadmap `t_1`, Ta\n"
    );
}

#[tokio::test]
async fn a_command_that_did_not_run_is_erased_and_its_node_comes_all_the_same() {
    let folder = tempfile::tempdir().unwrap();
    let script = [
        READY,
        r#"app=opencode; ready; read -r line; working; touch one.done
        stty -icanon min 1; ready
        for part in command missed again; do read -r line; printf '%s\n' "$line" | cut -c1-23 >> heard; done"#,
    ];

    run(folder.path(), &script.concat(), async |_, _keys, _sizes| {}).await;

    assert_eq!(
        fs::read_to_string(folder.path().join("heard")).unwrap(),
        "/new\n\
         \u{7f}\u{7f}\u{7f}\u{7f}\u{7f}Your node is `two`\n\
         Your node is `two` in t\n"
    );
}

#[tokio::test]
async fn a_fresh_conversation_waits_until_the_person_has_sent_their_own_text() {
    let folder = tempfile::tempdir().unwrap();
    let script = [
        READY,
        r#"app=claude-code; ready; read -r line; working; touch one.done; echo up; read -r go; ready
        for part in own command node; do read -r line; printf '%s\n' "$line" | cut -c1-18 >> heard; done"#,
    ]
    .concat();
    let person = async |shown: Shown, keys: UnboundedSender<Vec<u8>>, _sizes| {
        shown.wait_for("up").await;
        keys.send(b"\rmy own".to_vec()).unwrap();
        shown.wait_for("Task two · waits until you send your text").await;
        keys.send(b" words\r".to_vec()).unwrap();
    };

    run(folder.path(), &script, person).await;

    assert_eq!(
        fs::read_to_string(folder.path().join("heard")).unwrap(),
        "my own words\n/clear\nYour node is `two`\n"
    );
}

#[tokio::test]
async fn a_node_waits_until_the_person_has_sent_their_own_text() {
    let folder = tempfile::tempdir().unwrap();
    let script = [
        READY,
        r#"printf '\033[?2004hup'; read -r go; ready; read -r own; read -r first; read -r rest
        printf '%s\n' "$own" "$first" > heard"#,
    ]
    .concat();
    let person = async |shown: Shown, keys: UnboundedSender<Vec<u8>>, _sizes| {
        shown.wait_for("up").await;
        keys.send(b"\rmy own".to_vec()).unwrap();
        shown.wait_for("waits until you send your text").await;
        keys.send(b" words\r".to_vec()).unwrap();
    };

    run(folder.path(), &script, person).await;

    assert_eq!(
        fs::read_to_string(folder.path().join("heard")).unwrap(),
        "my own words\n\u{1b}[200~Your node is `one` in the roadmap `t_1`: Task one\n"
    );
}

#[tokio::test]
async fn an_agent_that_stops_with_its_node_open_is_reminded_once_and_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let script = [
        READY,
        r#"app=claude-code; took=0; ready
        while read -r line; do
            working
            printf '%s\n' "$line" | cut -c1-60 >> heard
            took=$((took + 1))
            case $took in
                2) (sleep 1; touch one.done) &;;
                4) exit;;
            esac
            ready
        done"#,
    ];

    // Ctrl-R can bring back an old text, and the runner's own return sends whatever stood there.
    let after = Duration::from_millis(200);
    let person = async |_: Shown, keys: UnboundedSender<Vec<u8>>, _sizes| {
        keys.send(b"\x12".to_vec()).unwrap();
    };
    let (_, shown) = run_reminded(after, folder.path(), &script.concat(), person).await;

    // It stops again after the reminder and is told nothing for a second, until its node is done.
    assert_eq!(
        fs::read_to_string(folder.path().join("heard")).unwrap(),
        "Your node is `one` in the roadmap `t_1`: Task one  Do it.  #\n\
         Your node `one` in the roadmap `t_1`, Task one, is still ope\n\
         /clear\n\
         Your node is `two` in the roadmap `t_1`: Task two  Do it.  #\n"
    );
    assert!(shown.contains("Task one · stopped, its node is still open"));
}

#[tokio::test]
async fn a_reminder_is_dropped_when_a_person_writes_before_it_is_typed() {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name);
    let script = [
        READY,
        r#"ready
        read -r line; working; printf '%s\n' "$line" | cut -c1-18 >> heard; touch slow; ready
        read -r line; printf '%s\n' "$line" | cut -c1-18 >> heard; rm slow; sleep 0.5
        working; touch one.done; ready
        read -r line; printf '%s\n' "$line" | cut -c1-18 >> heard"#,
    ];
    let person = async |_: Shown, keys: UnboundedSender<Vec<u8>>, _sizes| {
        while !path("reading").exists() {
            sleep(Duration::from_millis(5)).await;
        }
        keys.send(b"my own words\r".to_vec()).unwrap();
    };

    run_reminded(
        Duration::from_secs(1),
        folder.path(),
        &script.concat(),
        person,
    )
    .await;

    assert_eq!(
        fs::read_to_string(path("heard")).unwrap(),
        "Your node is `one`\nmy own words\nYour node is `two`\n"
    );
}

#[tokio::test]
async fn a_node_the_agent_missed_while_it_started_is_typed_again() {
    let folder = tempfile::tempdir().unwrap();
    let script = [
        READY,
        "ready; read -r missed; read -r line; working; printf '%s' \"$line\" | cut -c1-18 > heard",
    ];

    run(folder.path(), &script.concat(), async |_, _keys, _sizes| {}).await;

    assert_eq!(
        fs::read_to_string(folder.path().join("heard")).unwrap(),
        "Your node is `one`\n"
    );
}

#[tokio::test]
async fn keys_signals_and_the_windows_size_reach_the_agent() {
    let folder = tempfile::tempdir().unwrap();
    let script = "trap 'echo interrupted; exit 7' INT
        stty size
        until [ \"$(stty size)\" = '39 120' ]; do sleep 0.05; done
        echo resized
        while :; do sleep 0.05; done";
    let person =
        async |shown: Shown, keys: UnboundedSender<Vec<u8>>, sizes: watch::Sender<Size>| {
            shown.wait_for("23 100").await;
            let size = Size {
                rows: 40,
                columns: 120,
            };
            sizes.send(size).unwrap();
            shown.wait_for("resized").await;
            keys.send(b"\x03".to_vec()).unwrap();
        };

    let (ended, shown) = run(folder.path(), script, person).await;

    assert_eq!(ended.code(), Some(7));
    assert!(shown.contains("interrupted"));
}

#[tokio::test]
async fn an_agent_that_suspends_itself_on_ctrl_z_is_brought_back() {
    let folder = tempfile::tempdir().unwrap();
    let script =
        "trap 'echo back; exit 5' CONT; stty susp undef; echo up; read -r go; kill -STOP $$";
    let person = async |shown: Shown, keys: UnboundedSender<Vec<u8>>, _sizes| {
        shown.wait_for("up").await;
        keys.send(b"\n".to_vec()).unwrap();
        keys.send(b"\x1a".to_vec()).unwrap();
    };

    let (ended, shown) = run(folder.path(), script, person).await;

    assert_eq!(ended.code(), Some(5));
    assert!(shown.contains("back"));
}
