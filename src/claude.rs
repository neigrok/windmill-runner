use std::path::Path;

use crate::coding_agent::{CodingAgent, Opening};
use crate::domain::errand::{Errand, SessionId};
use crate::terminals::Launch;

// Claude Code, started by the user's own command and with their own settings.
pub struct ClaudeCode {
    command: Vec<String>,
}

impl ClaudeCode {
    const CONVERSATION_LOST: &'static str = "No conversation found";

    // herdr may itself have been started from a session, and these would tie the new one to it.
    const OTHER_SESSION: [&'static str; 6] = [
        "CLAUDECODE",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_MESSAGING_SOCKET",
        "CLAUDE_CODE_MESSAGING_TOKEN",
        "CLAUDE_CODE_SESSION_ID",
    ];

    pub fn new(command: Vec<String>) -> ClaudeCode {
        ClaudeCode { command }
    }
}

impl CodingAgent for ClaudeCode {
    fn launch(&self, errand: &Errand, opening: Opening, message: &str, folder: &Path) -> Launch {
        let opened_by = match opening {
            Opening::New => "--session-id",
            Opening::Resumed => "--resume",
        };
        let session = errand.session().as_uuid().to_string();

        let mut arguments = vec!["/usr/bin/env".to_owned()];
        for variable in Self::OTHER_SESSION {
            arguments.extend(["-u".to_owned(), variable.to_owned()]);
        }
        arguments.extend(self.command.iter().cloned());
        arguments.extend([opened_by, &session, message].map(str::to_owned));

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
    fn a_session_is_resumed_by_the_users_own_command() {
        let claude = ClaudeCode::new(["claude", "--model", "opus"].map(str::to_owned).to_vec());
        let node = NodeId::new("big-task").unwrap();
        let errand = Errand::new(node, SessionId::new(Uuid::nil()), UNIX_EPOCH);

        let launch = claude.launch(
            &errand,
            Opening::Resumed,
            "Carry on.",
            Path::new("/worktrees/big-task"),
        );

        assert_eq!(launch.folder, Path::new("/worktrees/big-task"));
        assert_eq!(
            launch.arguments,
            [
                "/usr/bin/env",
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
                "--model",
                "opus",
                "--resume",
                "00000000-0000-0000-0000-000000000000",
                "Carry on.",
            ]
        );
    }
}
