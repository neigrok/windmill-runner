use std::path::{Path, PathBuf};

use serde_json::json;

use crate::coding_agent::{CodingAgent, Opening};
use crate::domain::errand::{Errand, SessionId};
use crate::terminals::Launch;

// How Claude Code is started: on the subscription, and held to a written list of what it may do.
pub struct ClaudeCode {
    pub program: PathBuf,
    pub model: String,
    pub settings: PathBuf,
    pub permissions: String,
    pub endpoint: String,
    pub key_command: String,
}

impl ClaudeCode {
    const RULES: &'static str = include_str!("rules.md");
    const LIST: &'static str = "
# What you may do

This is your list. You may also read files in your folder, and run the common commands that only read, such as `ls`,
`cat`, `grep`, `git status`, `git log` and `git diff`. Everything else is refused without asking anyone.
";
    const CONVERSATION_LOST: &'static str = "No conversation found";

    // Any of these would take a session off the subscription.
    const OTHER_ACCOUNTS: [&'static str; 11] = [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_IDENTITY_TOKEN_FILE",
        "ANTHROPIC_PROFILE",
        "CLAUDE_CODE_USE_ANTHROPIC_AWS",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_FOUNDRY",
        "CLAUDE_CODE_USE_GATEWAY",
        "CLAUDE_CODE_USE_MANTLE",
        "CLAUDE_CODE_USE_VERTEX",
    ];

    // herdr may itself have been started from a session, and these would tie the new one to it.
    const OTHER_SESSION: [&'static str; 6] = [
        "CLAUDECODE",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_MESSAGING_SOCKET",
        "CLAUDE_CODE_MESSAGING_TOKEN",
        "CLAUDE_CODE_SESSION_ID",
    ];
}

impl CodingAgent for ClaudeCode {
    fn launch(&self, errand: &Errand, opening: Opening, message: &str, folder: &Path) -> Launch {
        let mut arguments = vec!["/usr/bin/env".to_owned()];
        for variable in Self::OTHER_ACCOUNTS.into_iter().chain(Self::OTHER_SESSION) {
            arguments.extend(["-u".to_owned(), variable.to_owned()]);
        }

        // Claude Code runs the command itself, so the key is in no argument, variable or file.
        let print_headers = format!(
            r#"printf '{{"Authorization":"Bearer %s"}}' "$({})""#,
            self.key_command
        );
        let servers = json!({"mcpServers": {"windmill": {
            "type": "http",
            "url": self.endpoint,
            "headersHelper": print_headers,
        }}});
        let rules = format!(
            "{}{}\n```json\n{}\n```\n",
            Self::RULES,
            Self::LIST,
            self.permissions.trim_end()
        );
        let opened_by = match opening {
            Opening::New => "--session-id",
            Opening::Resumed => "--resume",
        };

        arguments.extend(
            [
                self.program.to_string_lossy().as_ref(),
                "--permission-mode",
                "dontAsk",
                "--setting-sources",
                "project",
                "--settings",
                self.settings.to_string_lossy().as_ref(),
                "--strict-mcp-config",
                "--mcp-config",
                &servers.to_string(),
                "--model",
                &self.model,
                "--append-system-prompt",
                &rules,
                opened_by,
                &errand.session().as_uuid().to_string(),
                message,
            ]
            .map(str::to_owned),
        );

        Launch {
            node: errand.node().clone(),
            session: errand.session(),
            folder: folder.to_owned(),
            arguments,
        }
    }

    // Claude Code deletes a conversation after a while, and says this when it is asked to resume it.
    fn has_lost_conversation(&self, session: SessionId, screen: &str) -> bool {
        screen.contains(Self::CONVERSATION_LOST) && screen.contains(&session.as_uuid().to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use uuid::Uuid;

    use super::*;
    use crate::domain::roadmap::NodeId;

    #[test]
    fn a_session_starts_on_the_subscription_with_its_list_and_a_command_for_the_key() {
        let claude = ClaudeCode {
            program: PathBuf::from("claude"),
            model: "opus".to_owned(),
            settings: PathBuf::from("/lists/permissions.json"),
            permissions: "{\"permissions\": {}}\n".to_owned(),
            endpoint: "https://example.com/mcp".to_owned(),
            key_command: "print-the-key".to_owned(),
        };
        let node = NodeId::new("big-task").unwrap();
        let errand = Errand::new(node, SessionId::new(Uuid::nil()), UNIX_EPOCH);

        let launch = claude.launch(
            &errand,
            Opening::Resumed,
            "Carry on.",
            Path::new("/worktrees/big-task"),
        );

        let rules = format!(
            "{}{}\n```json\n{{\"permissions\": {{}}}}\n```\n",
            include_str!("rules.md"),
            ClaudeCode::LIST
        );
        assert_eq!(launch.folder, Path::new("/worktrees/big-task"));
        assert_eq!(
            launch.arguments,
            [
                "/usr/bin/env",
                "-u",
                "ANTHROPIC_API_KEY",
                "-u",
                "ANTHROPIC_AUTH_TOKEN",
                "-u",
                "ANTHROPIC_BASE_URL",
                "-u",
                "ANTHROPIC_IDENTITY_TOKEN_FILE",
                "-u",
                "ANTHROPIC_PROFILE",
                "-u",
                "CLAUDE_CODE_USE_ANTHROPIC_AWS",
                "-u",
                "CLAUDE_CODE_USE_BEDROCK",
                "-u",
                "CLAUDE_CODE_USE_FOUNDRY",
                "-u",
                "CLAUDE_CODE_USE_GATEWAY",
                "-u",
                "CLAUDE_CODE_USE_MANTLE",
                "-u",
                "CLAUDE_CODE_USE_VERTEX",
                "-u",
                "CLAUDECODE",
                "-u",
                "CLAUDE_CODE_CHILD_SESSION",
                "-u",
                "CLAUDE_CODE_ENTRYPOINT",
                "-u",
                "CLAUDE_CODE_MESSAGING_SOCKET",
                "-u",
                "CLAUDE_CODE_MESSAGING_TOKEN",
                "-u",
                "CLAUDE_CODE_SESSION_ID",
                "claude",
                "--permission-mode",
                "dontAsk",
                "--setting-sources",
                "project",
                "--settings",
                "/lists/permissions.json",
                "--strict-mcp-config",
                "--mcp-config",
                r#"{"mcpServers":{"windmill":{"headersHelper":"printf '{\"Authorization\":\"Bearer %s\"}' \"$(print-the-key)\"","type":"http","url":"https://example.com/mcp"}}}"#,
                "--model",
                "opus",
                "--append-system-prompt",
                &rules,
                "--resume",
                "00000000-0000-0000-0000-000000000000",
                "Carry on.",
            ]
        );
    }
}
