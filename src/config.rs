use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use thiserror::Error;

use crate::domain::roadmap::{KindLabel, TreeId};
use crate::windmill::AgentKey;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("{} could not be read: {reason}", path.display())]
    Unreadable { path: PathBuf, reason: String },
    #[error("{field}: {reason}")]
    Invalid { field: &'static str, reason: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConfigFile {
    endpoint: String,
    key_command: String,
    tree: String,
    kind: String,
    repository: PathBuf,
    workspace: PathBuf,
    coding_agent: CodingAgentName,
    command: Option<Vec<String>>,
    herdr: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CodingAgentName {
    Claude,
    OpenCode,
}

// One agent: the roadmap and the kind it serves, where it works and the command that starts it.
pub struct Config {
    pub endpoint: String,
    pub key: AgentKey,
    pub tree: TreeId,
    pub kind: KindLabel,
    pub repository: PathBuf,
    pub workspace: PathBuf,
    pub coding_agent: CodingAgentName,
    pub command: Vec<String>,
    pub herdr: PathBuf,
}

impl Config {
    pub fn read(path: &Path) -> Result<Config, ConfigError> {
        let unreadable = |reason: String| ConfigError::Unreadable {
            path: path.to_owned(),
            reason,
        };
        let text = fs::read_to_string(path).map_err(|error| unreadable(error.to_string()))?;
        let file: ConfigFile =
            serde_json::from_str(&text).map_err(|error| unreadable(error.to_string()))?;

        let folders = [
            ("repository", &file.repository),
            ("workspace", &file.workspace),
        ];
        if let Some((field, path)) = folders.into_iter().find(|(_, path)| !path.is_absolute()) {
            return Err(ConfigError::Invalid {
                field,
                reason: format!("{} is not an absolute path", path.display()),
            });
        }

        let tree = TreeId::new(&file.tree).map_err(|error| ConfigError::Invalid {
            field: "tree",
            reason: error.to_string(),
        })?;
        let kind = KindLabel::new(&file.kind).ok_or_else(|| ConfigError::Invalid {
            field: "kind",
            reason: "it is blank".to_owned(),
        })?;

        // Whatever the command printed stays out of the error: it may be the key.
        let printed = Command::new("sh").args(["-c", &file.key_command]).output();
        let printed = printed.map_err(|error| ConfigError::Invalid {
            field: "keyCommand",
            reason: format!("it could not be run: {error}"),
        })?;
        let key = String::from_utf8_lossy(&printed.stdout).trim().to_owned();
        if !printed.status.success() || key.is_empty() {
            return Err(ConfigError::Invalid {
                field: "keyCommand",
                reason: format!("it printed no key ({})", printed.status),
            });
        }

        let usual_command = match file.coding_agent {
            CodingAgentName::Claude => "claude",
            CodingAgentName::OpenCode => "opencode",
        };
        let command = file.command.unwrap_or_else(|| vec![usual_command.to_owned()]);
        if command.is_empty() {
            return Err(ConfigError::Invalid {
                field: "command",
                reason: "it is empty".to_owned(),
            });
        }

        Ok(Config {
            endpoint: file.endpoint,
            key: AgentKey::new(&key),
            tree,
            kind,
            repository: file.repository,
            workspace: file.workspace,
            coding_agent: file.coding_agent,
            command,
            herdr: file.herdr.unwrap_or_else(|| PathBuf::from("herdr-core")),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_failed_key_command_is_named_and_what_it_printed_is_not() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config.json");
        let file = json!({
            "endpoint": "https://example.com/mcp",
            "keyCommand": "echo synthetic-key; exit 44",
            "tree": "t_0000000000000001",
            "kind": "Developer",
            "repository": folder.path(),
            "workspace": folder.path(),
            "codingAgent": "opencode",
        });
        fs::write(&path, file.to_string()).unwrap();

        let Err(refused) = Config::read(&path) else {
            unreachable!("the command failed");
        };

        assert_eq!(
            refused.to_string(),
            "keyCommand: it printed no key (exit status: 44)"
        );
    }
}
