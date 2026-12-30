use std::path::Path;

use crate::coding_agent::{CodingAgent, Opening};
use crate::domain::errand::{Errand, SessionId};
use crate::terminals::Launch;

// OpenCode, started by the user's own command and with their own settings.
pub struct OpenCode {
    command: Vec<String>,
}

impl OpenCode {
    pub fn new(command: Vec<String>) -> OpenCode {
        OpenCode { command }
    }
}

impl CodingAgent for OpenCode {
    // OpenCode opens a session by its id whether it is new or not. With a server of its own, it ends with its terminal.
    fn launch(&self, errand: &Errand, _opening: Opening, message: &str, folder: &Path) -> Launch {
        let session = format!("ses_{}", errand.session().as_uuid().simple());

        let mut arguments =
            ["/usr/bin/env", "-u", "OPENCODE_SESSION_ID"].map(str::to_owned).to_vec();
        arguments.extend(self.command.iter().cloned());
        arguments.extend(
            ["--standalone", "--session", &session, "--prompt", message].map(str::to_owned),
        );

        Launch {
            node: errand.node().clone(),
            session: errand.session(),
            folder: folder.to_owned(),
            arguments,
        }
    }

    // It never says so: it starts an empty conversation under the same id.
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
    fn a_session_is_opened_by_the_users_own_command() {
        let opencode = OpenCode::new(vec!["opencode".to_owned()]);
        let node = NodeId::new("big-task").unwrap();
        let errand = Errand::new(node, SessionId::new(Uuid::nil()), UNIX_EPOCH);

        let launch = opencode.launch(
            &errand,
            Opening::New,
            "Carry on.",
            Path::new("/worktrees/big-task"),
        );

        assert_eq!(launch.folder, Path::new("/worktrees/big-task"));
        assert_eq!(
            launch.arguments,
            [
                "/usr/bin/env",
                "-u",
                "OPENCODE_SESSION_ID",
                "opencode",
                "--standalone",
                "--session",
                "ses_00000000000000000000000000000000",
                "--prompt",
                "Carry on.",
            ]
        );
    }
}
