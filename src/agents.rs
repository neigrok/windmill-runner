use std::env;
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;

// The agents the runner knows by name, as far as they are installed.
pub struct Agents {
    path: OsString,
}

impl Agents {
    const KNOWN: [&'static str; 2] = ["claude", "opencode"];

    pub fn new(path: &OsStr) -> Agents {
        Agents {
            path: path.to_owned(),
        }
    }

    // The commands to offer, the one used last first, unless it is an agent that is gone since.
    pub fn offer(&self, last: Option<&str>) -> Vec<String> {
        let is_installed = |name: &&str| {
            env::split_paths(&self.path).any(|folder| {
                let file = folder.join(name).metadata();
                file.is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
            })
        };
        let is_gone = |name: &&str| Self::KNOWN.contains(name) && !is_installed(name);

        let last = last.filter(|command| !is_gone(command));
        let installed = Self::KNOWN.into_iter().filter(is_installed);
        let others = installed.filter(|name| Some(*name) != last);
        last.into_iter().chain(others).map(str::to_owned).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_command_used_last_is_offered_before_the_installed_agents() {
        let folder = tempfile::tempdir().unwrap();
        let install = |name: &str, mode: u32| {
            let path = folder.path().join(name);
            fs::write(&path, "").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        };
        let agents = Agents::new(folder.path().as_os_str());

        install("claude", 0o755);
        install("opencode", 0o644);
        assert_eq!(agents.offer(None), ["claude"]);
        assert_eq!(agents.offer(Some("opencode")), ["claude"]);

        install("other", 0o755);
        fs::set_permissions(
            folder.path().join("opencode"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        assert_eq!(agents.offer(Some("opencode")), ["opencode", "claude"]);
        assert_eq!(
            agents.offer(Some("claude --model opus")),
            ["claude --model opus", "claude", "opencode"]
        );
    }
}
