use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::time::timeout;

use crate::domain::errand::SessionId;
use crate::domain::roadmap::TreeId;
use crate::domain::step::SessionState;
use crate::terminals::{Launch, Terminals, TerminalsError};

#[derive(Deserialize)]
struct ReplyIn<T> {
    result: Option<T>,
    error: Option<ErrorIn>,
}

#[derive(Deserialize)]
struct ErrorIn {
    message: String,
}

#[derive(Deserialize)]
struct TerminalsIn {
    terminals: Vec<TerminalIn>,
}

#[derive(Clone, Debug, Deserialize)]
struct TerminalIn {
    address: String,
    argv: Vec<String>,
    state: LifeIn,
    created_ms: u64,
    // Whether its program ever said how it is, which a coding agent does once it has started.
    #[serde(default)]
    reported: bool,
    status: Option<StatusIn>,
    foreground: Option<ForegroundIn>,
}

#[derive(Clone, Debug, Deserialize)]
struct ForegroundIn {
    argv: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
enum LifeIn {
    Finished,
    Live,
}

#[derive(Clone, Debug, Deserialize)]
struct StatusIn {
    state: StatusWordIn,
    msg: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum StatusWordIn {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

#[derive(Deserialize)]
struct ScreenIn {
    text: String,
}

impl TerminalIn {
    // None where only the screen can say why the program ended before it started.
    fn session_state(&self) -> Option<SessionState> {
        match (self.state, &self.status) {
            (LifeIn::Live, Some(status)) => Some(status.session_state()),
            (LifeIn::Live, None) if self.runs_its_program() => Some(SessionState::Starting),
            (LifeIn::Live, None) => Some(SessionState::Closed),
            (LifeIn::Finished, _) if self.reported => Some(SessionState::Closed),
            (LifeIn::Finished, _) => None,
        }
    }

    // After a crash herdr brings a terminal back with a shell in it. `env` replaces itself with the rest of its line.
    fn runs_its_program(&self) -> bool {
        self.foreground.as_ref().is_none_or(|foreground| self.argv.ends_with(&foreground.argv))
    }
}

impl StatusIn {
    fn session_state(&self) -> SessionState {
        let on = |otherwise: &str| self.msg.clone().unwrap_or_else(|| otherwise.to_owned());

        match self.state {
            StatusWordIn::Working => SessionState::Working,
            // `done` turns into `idle` once a person has looked.
            StatusWordIn::Idle | StatusWordIn::Done => SessionState::Idle,
            StatusWordIn::Blocked => SessionState::Blocked {
                on: on("a question on its screen"),
            },
            StatusWordIn::Error => SessionState::Blocked {
                on: on("an error on its screen"),
            },
        }
    }
}

// herdr's terminals through its core's API, one JSON-RPC request to a connection.
pub struct Herdr {
    program: PathBuf,
    tree: TreeId,
}

impl Herdr {
    const SESSION_LABEL: &'static str = "windmill-runner.session";

    // The app shows only the terminals that say which space and tab they belong to.
    const SPACE_LABEL: &'static str = "herdr.space";
    const TAB_LABEL: &'static str = "herdr.tab";

    // Typing waits up to a minute for a person who is in the middle of a line.
    const PATIENCE: Duration = Duration::from_secs(90);

    pub fn new(program: &Path, tree: TreeId) -> Herdr {
        Herdr {
            program: program.to_owned(),
            tree,
        }
    }

    // The session's terminals, the one that counts last: a live one, then the newest.
    async fn find_terminals(&self, session: SessionId) -> Result<Vec<TerminalIn>, TerminalsError> {
        let filter = json!({
            "all": true,
            "labels": {Self::SESSION_LABEL: session.as_uuid()},
        });
        let mut found: TerminalsIn = self.call("terminal.list", filter).await?;
        found.terminals.sort_by_key(|terminal| (terminal.state, terminal.created_ms));

        Ok(found.terminals)
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: &'static str,
        params: Value,
    ) -> Result<T, TerminalsError> {
        let mut core = Command::new(&self.program)
            .arg("connect")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let (Some(mut stdin), Some(stdout)) = (core.stdin.take(), core.stdout.take()) else {
            unreachable!("both are asked for as pipes");
        };

        let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        stdin.write_all(format!("{request}\n").as_bytes()).await?;

        let mut lines = BufReader::new(stdout).lines();
        let Ok(answered) = timeout(Self::PATIENCE, lines.next_line()).await else {
            return Err(TerminalsError::Silent { method });
        };
        let Some(line) = answered? else {
            return Err(TerminalsError::Silent { method });
        };

        let unreadable = |reason: String| TerminalsError::Unreadable { method, reason };
        let reply: ReplyIn<T> =
            serde_json::from_str(&line).map_err(|error| unreadable(error.to_string()))?;
        if let Some(error) = reply.error {
            return Err(TerminalsError::Refused {
                method,
                reason: error.message,
            });
        }

        reply.result.ok_or_else(|| unreadable("it holds neither a result nor an error".to_owned()))
    }
}

impl Terminals for Herdr {
    async fn state(&self, session: SessionId) -> Result<SessionState, TerminalsError> {
        let terminals = self.find_terminals(session).await?;
        let Some(terminal) = terminals.last() else {
            return Ok(SessionState::Absent);
        };
        if let Some(state) = terminal.session_state() {
            return Ok(state);
        }

        let last_lines = json!({"terminal": terminal.address, "lines": 20});
        let screen: ScreenIn = self.call("terminal.read", last_lines).await?;
        Ok(SessionState::NotStarted {
            screen: screen.text.trim().to_owned(),
        })
    }

    async fn open(&self, launch: &Launch) -> Result<(), TerminalsError> {
        let terminal = json!({
            "argv": launch.arguments,
            "cwd": launch.folder,
            "labels": {
                Self::SESSION_LABEL: launch.session.as_uuid(),
                Self::SPACE_LABEL: self.tree.as_str(),
                Self::TAB_LABEL: launch.node.as_str(),
            },
            "no_parent": true,
        });
        let _: IgnoredAny = self.call("terminal.run", terminal).await?;

        Ok(())
    }

    async fn type_in(&self, session: SessionId, text: &str) -> Result<(), TerminalsError> {
        let terminals = self.find_terminals(session).await?;
        let Some(live) = terminals.last().filter(|terminal| terminal.state == LifeIn::Live) else {
            return Err(TerminalsError::NoTerminal);
        };

        let typed = json!({"terminal": live.address, "text": text});
        let _: IgnoredAny = self.call("terminal.send", typed).await?;

        Ok(())
    }

    async fn close(&self, session: SessionId) -> Result<(), TerminalsError> {
        for terminal in self.find_terminals(session).await? {
            let address = json!({"terminal": terminal.address});
            if terminal.state == LifeIn::Live {
                let _: IgnoredAny = self.call("terminal.kill", address.clone()).await?;
            }
            let _: IgnoredAny = self.call("terminal.rm", address).await?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_how_a_session_is_from_what_herdr_says_of_its_terminal() {
        let terminal = |state: &str, reported: bool, status: Value, foreground: Value| {
            let terminal: TerminalIn = serde_json::from_value(json!({
                "address": "t1",
                "argv": ["/usr/bin/env", "-u", "CLAUDECODE", "claude", "Carry on."],
                "state": state,
                "created_ms": 1,
                "reported": reported,
                "status": status,
                "foreground": foreground,
            }))
            .unwrap();
            terminal.session_state()
        };
        let claude = json!({"argv": ["claude", "Carry on."], "name": "claude"});
        let shell = json!({"argv": ["/bin/zsh", "-l"], "name": "zsh"});
        let status = |state: &str| json!({"app": "claude-code", "state": state});
        let trust = json!({"kind": "permission", "msg": "trust this folder", "state": "blocked"});

        let states = [
            terminal("live", false, Value::Null, claude.clone()),
            terminal("live", true, status("working"), claude.clone()),
            terminal("live", true, trust, claude.clone()),
            terminal("live", true, status("done"), claude.clone()),
            terminal("live", true, status("idle"), claude),
            terminal("live", false, Value::Null, shell),
            terminal("finished", true, Value::Null, Value::Null),
            terminal("finished", false, Value::Null, Value::Null),
        ];

        assert_eq!(
            states,
            [
                Some(SessionState::Starting),
                Some(SessionState::Working),
                Some(SessionState::Blocked {
                    on: "trust this folder".to_owned()
                }),
                Some(SessionState::Idle),
                Some(SessionState::Idle),
                Some(SessionState::Closed),
                Some(SessionState::Closed),
                None,
            ]
        );
    }
}
