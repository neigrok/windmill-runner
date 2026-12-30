use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;
use windmill_runner::domain::errand::SessionId;
use windmill_runner::domain::roadmap::{NodeId, TreeId};
use windmill_runner::domain::step::SessionState;
use windmill_runner::herdr::Herdr;
use windmill_runner::terminals::{Launch, Terminals, TerminalsError};

// A program in herdr-core's place: it keeps each request and answers with the file named after the method.
struct FakeCore {
    folder: TempDir,
}

impl FakeCore {
    fn new(terminals: &Value) -> FakeCore {
        let core = FakeCore {
            folder: tempfile::tempdir().unwrap(),
        };
        let script = r#"#!/bin/sh
cd "$(dirname "$0")" || exit 1
read -r request
echo "$request" >> requests
method=$(echo "$request" | sed -E 's/.*"method":"([a-z.]+)".*/\1/')
cat "$method"
"#;
        let program = core.program();
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();

        core.answer(
            "terminal.list",
            &json!({"result": {"terminals": terminals}}),
        );
        for method in [
            "terminal.run",
            "terminal.send",
            "terminal.kill",
            "terminal.rm",
        ] {
            core.answer(method, &json!({"result": {}}));
        }

        core
    }

    fn program(&self) -> PathBuf {
        self.folder.path().join("herdr-core")
    }

    fn answer(&self, method: &str, reply: &Value) {
        fs::write(self.folder.path().join(method), format!("{reply}\n")).unwrap();
    }

    fn herdr(&self) -> Herdr {
        Herdr::new(&self.program(), TreeId::new("t_0000000000000001").unwrap())
    }

    fn requests(&self) -> Vec<(String, Value)> {
        let requests = fs::read_to_string(self.folder.path().join("requests")).unwrap();
        let requests = requests.lines().map(|line| {
            let request: Value = serde_json::from_str(line).unwrap();
            (
                request["method"].as_str().unwrap().to_owned(),
                request["params"].clone(),
            )
        });

        requests.collect()
    }
}

fn terminal(address: &str, state: &str, created_ms: u64, reported: bool, status: Value) -> Value {
    json!({
        "address": address,
        "argv": ["claude"],
        "state": state,
        "created_ms": created_ms,
        "reported": reported,
        "status": status,
        "foreground": null,
    })
}

fn listing() -> (String, Value) {
    let labels = json!({"windmill-runner.session": Uuid::nil()});
    (
        "terminal.list".to_owned(),
        json!({"all": true, "labels": labels}),
    )
}

#[tokio::test]
async fn a_live_terminal_counts_before_a_newer_finished_one() {
    let core = FakeCore::new(&json!([
        terminal("t3", "live", 30, true, json!({"state": "working"})),
        terminal("t4", "finished", 40, true, Value::Null),
        terminal("t2", "live", 20, true, json!({"state": "idle"})),
    ]));
    let session = SessionId::new(Uuid::nil());

    let state = core.herdr().state(session).await.unwrap();
    core.herdr().type_in(session, "Carry on.").await.unwrap();

    assert_eq!(state, SessionState::Working);
    let typed = json!({"terminal": "t3", "text": "Carry on."});
    assert_eq!(
        core.requests(),
        [listing(), listing(), ("terminal.send".to_owned(), typed)]
    );
}

#[tokio::test]
async fn a_program_that_ended_before_it_started_is_told_by_its_screen() {
    let core = FakeCore::new(&json!([terminal("t1", "finished", 10, false, Value::Null)]));
    core.answer(
        "terminal.read",
        &json!({"result": {"text": "\n unknown option \n"}}),
    );

    let state = core.herdr().state(SessionId::new(Uuid::nil())).await.unwrap();

    let screen = "unknown option".to_owned();
    assert_eq!(state, SessionState::NotStarted { screen });
}

#[tokio::test]
async fn closing_ends_what_is_live_and_removes_every_terminal_of_the_session() {
    let core = FakeCore::new(&json!([
        terminal("t2", "live", 20, true, Value::Null),
        terminal("t1", "finished", 10, true, Value::Null),
    ]));

    core.herdr().close(SessionId::new(Uuid::nil())).await.unwrap();

    let on = |method: &str, address: &str| (method.to_owned(), json!({"terminal": address}));
    assert_eq!(
        core.requests(),
        [
            listing(),
            on("terminal.rm", "t1"),
            on("terminal.kill", "t2"),
            on("terminal.rm", "t2"),
        ]
    );
}

#[tokio::test]
async fn a_session_opens_with_the_labels_the_app_shows_it_by() {
    let core = FakeCore::new(&json!([]));
    let launch = Launch {
        node: NodeId::new("big-task").unwrap(),
        session: SessionId::new(Uuid::nil()),
        folder: PathBuf::from("/worktrees/big-task"),
        arguments: vec!["claude".to_owned(), "Carry on.".to_owned()],
    };

    core.herdr().open(&launch).await.unwrap();

    let opened = json!({
        "argv": ["claude", "Carry on."],
        "cwd": "/worktrees/big-task",
        "labels": {
            "windmill-runner.session": Uuid::nil(),
            "herdr.space": "t_0000000000000001",
            "herdr.tab": "big-task",
        },
        "no_parent": true,
    });
    assert_eq!(core.requests(), [("terminal.run".to_owned(), opened)]);
}

#[tokio::test]
async fn a_refusal_is_told_in_herdrs_own_words() {
    let core = FakeCore::new(&json!([terminal("t1", "live", 10, true, Value::Null)]));
    let refusal = json!({"error": {"code": -32000, "message": "t1 is blocked (permission)"}});
    core.answer("terminal.send", &refusal);

    let refused = core.herdr().type_in(SessionId::new(Uuid::nil()), "Carry on.").await.unwrap_err();

    assert!(matches!(refused, TerminalsError::Refused { .. }));
    assert_eq!(
        refused.to_string(),
        "herdr refused terminal.send: t1 is blocked (permission)"
    );
}
