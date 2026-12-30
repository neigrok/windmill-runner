use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

use crate::coding_agent::{CodingAgent, Opening};
use crate::domain::errand::{Errand, SessionId};
use crate::terminals::Launch;

#[derive(Debug, Error)]
pub enum OpenCodeError {
    #[error("the list of what a session may do could not be read: {0}")]
    List(#[from] serde_json::Error),
    #[error("{} could not be written: {reason}", path.display())]
    Rules { path: PathBuf, reason: io::Error },
}

// OpenCode has a third effect, `ask`. It would wait for an answer that nobody gives.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Effect {
    Allow,
    Deny,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    action: String,
    resource: String,
    effect: Effect,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleList {
    permissions: Vec<Rule>,
}

// How OpenCode is started: with a configuration of its own in place of the user's, and held to a written list.
pub struct OpenCode {
    program: PathBuf,
    model: String,
    rules: Vec<Rule>,
    config_folder: PathBuf,
    bridge: Vec<String>,
}

impl OpenCode {
    const RULES: &'static str = include_str!("rules.md");
    const LIST: &'static str = "
# What you may do

This is your list. The last rule that matches a call decides, and what no rule allows is refused without asking anyone.
Read and search files with your file tools, not the shell.

A shell command with `>`, `<`, a backtick or `$(` in it is refused, even inside quotes. When a commit or a pull request
needs such text, write it to a file in a folder that git ignores, and pass the file: `git commit -F <file>`,
`gh pr create --body-file <file>`.
";

    // `config_folder` is the runner's own. OpenCode reads its rules there, and nothing of the user's.
    pub fn new(
        program: &Path,
        model: &str,
        list: &str,
        config_folder: &Path,
        bridge: Vec<String>,
    ) -> Result<OpenCode, OpenCodeError> {
        let list_in: RuleList = serde_json::from_str(list)?;

        // OpenCode allows what no rule names, so the list starts from nothing.
        let mut rules = vec![Rule {
            action: "*".to_owned(),
            resource: "*".to_owned(),
            effect: Effect::Deny,
        }];
        rules.extend(list_in.permissions);

        let path = config_folder.join("AGENTS.md");
        let text = format!(
            "{}{}\n```json\n{}\n```\n",
            Self::RULES,
            Self::LIST,
            list.trim_end()
        );
        fs::create_dir_all(config_folder)
            .and_then(|()| fs::write(&path, text))
            .map_err(|reason| OpenCodeError::Rules { path, reason })?;

        Ok(OpenCode {
            program: program.to_owned(),
            model: model.to_owned(),
            rules,
            config_folder: config_folder.to_owned(),
            bridge,
        })
    }
}

impl CodingAgent for OpenCode {
    // OpenCode opens a session by its id whether it is new or not.
    fn launch(&self, errand: &Errand, _opening: Opening, message: &str, folder: &Path) -> Launch {
        let config = json!({
            "model": self.model,
            "permissions": self.rules,
            "mcp": {"servers": {"windmill": {"type": "local", "command": self.bridge}}},
        });
        let session = format!("ses_{}", errand.session().as_uuid().simple());

        let arguments = [
            "/usr/bin/env",
            "-u",
            "OPENCODE_CONFIG",
            "-u",
            "OPENCODE_SESSION_ID",
            &format!("OPENCODE_CONFIG_DIR={}", self.config_folder.display()),
            &format!("OPENCODE_CONFIG_CONTENT={config}"),
            "OPENCODE_DISABLE_AUTOUPDATE=1",
            self.program.to_string_lossy().as_ref(),
            "--standalone",
            "--session",
            &session,
            "--prompt",
            message,
        ]
        .map(str::to_owned);

        Launch {
            node: errand.node().clone(),
            session: errand.session(),
            folder: folder.to_owned(),
            arguments: arguments.to_vec(),
        }
    }

    // It never says so. It starts an empty conversation, and the rules tell a session what to do then.
    fn has_lost_conversation(&self, _session: SessionId, _screen: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use uuid::Uuid;

    use super::*;
    use crate::domain::roadmap::NodeId;

    #[test]
    fn a_session_starts_from_nothing_allowed_and_with_no_key_in_its_arguments() {
        let folder = tempfile::tempdir().unwrap();
        let list = r#"{"permissions": [{"action": "read", "resource": "*", "effect": "allow"}]}"#;
        let bridge = ["windmill-runner", "bridge", "/config.json"].map(str::to_owned);
        let opencode = OpenCode::new(
            Path::new("opencode"),
            "synthetic/model",
            list,
            folder.path(),
            bridge.to_vec(),
        )
        .unwrap();
        let node = NodeId::new("big-task").unwrap();
        let errand = Errand::new(node, SessionId::new(Uuid::nil()), UNIX_EPOCH);

        let launch = opencode.launch(
            &errand,
            Opening::New,
            "Carry on.",
            Path::new("/worktrees/big-task"),
        );

        let config = concat!(
            r#"OPENCODE_CONFIG_CONTENT={"mcp":{"servers":{"windmill":{"#,
            r#""command":["windmill-runner","bridge","/config.json"],"type":"local"}}},"#,
            r#""model":"synthetic/model","permissions":["#,
            r#"{"action":"*","effect":"deny","resource":"*"},"#,
            r#"{"action":"read","effect":"allow","resource":"*"}]}"#,
        );
        assert_eq!(launch.folder, Path::new("/worktrees/big-task"));
        assert_eq!(
            launch.arguments,
            [
                "/usr/bin/env",
                "-u",
                "OPENCODE_CONFIG",
                "-u",
                "OPENCODE_SESSION_ID",
                &format!("OPENCODE_CONFIG_DIR={}", folder.path().display()),
                config,
                "OPENCODE_DISABLE_AUTOUPDATE=1",
                "opencode",
                "--standalone",
                "--session",
                "ses_00000000000000000000000000000000",
                "--prompt",
                "Carry on.",
            ]
        );
        let rules = fs::read_to_string(folder.path().join("AGENTS.md")).unwrap();
        assert!(rules.starts_with(include_str!("rules.md")));
        assert!(rules.ends_with(&format!("```json\n{list}\n```\n")));
    }

    #[test]
    fn a_list_that_would_wait_for_a_person_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let list = r#"{"permissions": [{"action": "shell", "resource": "*", "effect": "ask"}]}"#;

        let refused = OpenCode::new(Path::new("opencode"), "", list, folder.path(), vec![]);

        assert!(matches!(refused, Err(OpenCodeError::List(_))));
    }
}
