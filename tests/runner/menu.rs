use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use pty_process::{Command, OwnedReadPty, OwnedWritePty, Size};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::{sleep, timeout};

use crate::stand_in::StandIn;

// The person at a real terminal: what they see on it, and the keys they press.
struct Person {
    terminal: vt100::Parser,
    output: OwnedReadPty,
    keys: OwnedWritePty,
}

impl Person {
    async fn see(&mut self, text: &str) {
        let mut buffer = [0; 4096];
        while !self.terminal.screen().contents().contains(text) {
            match timeout(Duration::from_secs(20), self.output.read(&mut buffer)).await {
                Ok(Ok(count @ 1..)) => self.terminal.process(&buffer[..count]),
                ended => panic!(
                    "{text:?} did not come, {ended:?}:\n{}",
                    self.terminal.screen().contents()
                ),
            }
        }
    }

    async fn press(&mut self, keys: &[u8]) {
        self.keys.write_all(keys).await.unwrap();
    }

    // From the row that starts so to the last one that is not empty.
    fn rows_from(&self, start: &str) -> Vec<String> {
        let contents = self.terminal.screen().contents();
        let rows = contents.lines().skip_while(|row| !row.starts_with(start));

        rows.map(|row| row.trim_end().to_owned()).collect()
    }
}

fn install(path: &Path, script: &str) {
    fs::write(path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn arrows_and_enter_lead_from_signing_in_to_a_running_agent_and_back() {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name);
    let windmill = StandIn::new().await;
    install(
        &path("browser"),
        r#"printf '%s' "$1" > "$0.new" && mv "$0.new" "$0.url""#,
    );
    install(
        &path("claude"),
        r#"echo "at work"; read -r line; echo "heard $line""#,
    );

    let script = r#"stty -g > before; "$RUNNER"; stty -g > after; echo "started again"; "$RUNNER"; echo "left""#;
    let (pty, pts) = pty_process::open().unwrap();
    pty.resize(Size::new(24, 80)).unwrap();
    let mut shell = Command::new("/bin/sh")
        .args(["-c", script])
        .current_dir(folder.path())
        .env("RUNNER", env!("CARGO_BIN_EXE_windmill-runner"))
        .env("WINDMILL_ENDPOINT", &windmill.endpoint)
        .env("XDG_DATA_HOME", path("data"))
        .env("BROWSER", path("browser"))
        .env("PATH", format!("{}:/usr/bin:/bin", folder.path().display()))
        .env_remove("HC_TERMINAL_ID")
        .spawn(pts)
        .unwrap();
    let (output, keys) = pty.into_split();
    let mut person = Person {
        terminal: vt100::Parser::new(24.try_into().unwrap(), 80.try_into().unwrap(), 0),
        output,
        keys,
    };

    person.see("❯ Sign in to Windmill in the browser").await;
    person.press(b"\r").await;
    person.see("Waiting for your browser").await;
    while !path("browser.url").exists() {
        sleep(Duration::from_millis(10)).await;
    }
    let url = fs::read_to_string(path("browser.url")).unwrap();
    reqwest::get(url).await.unwrap();

    person.see("❯ ▸ Work  folder of 1").await;
    person.press(b"\x1b[C\x1b[B").await;
    // Everything is read by then: the line of keys says nothing of what is missing.
    person.see("❯   ▸ Synthetic roadmap  1 of 4 done").await;
    person.see("\n/ search").await;
    windmill.refuse_next("roadmap_find_nodes");
    person.press(b"r").await;
    person.see("✗ 1 not read · / search").await;
    person.press(b"r").await;
    person.see("\n/ search").await;
    windmill.refuse_next("roadmap_get_tree");
    person.press(b"\r").await;
    person.see("❯ Try again").await;
    person.press(b"\r").await;
    person.see("❯ owner  1 ready").await;
    person.press(b"\x1b[B").await;
    person.see("❯ developer  1 ready").await;
    person.press(b"\r").await;
    person.see("❯ claude").await;
    person.press(b"\r").await;

    person.see("at work").await;
    person.press(b"hello\r").await;
    person.see("❯ claude").await;
    // The page's last line, which can come in a later read.
    person.see("Ctrl-C leave").await;
    assert_eq!(
        person.rows_from("heard"),
        [
            "heard hello",
            "",
            "Start your agent on developer nodes of Synthetic roadmap",
            "❯ claude",
            "  Another command",
            "  Another roadmap",
            "  Sign in again",
            "  Leave",
            "↑↓ move · Enter choose · Esc back · Ctrl-C leave",
        ]
    );
    person.press(b"\x03").await;

    person.see("started again").await;
    assert_eq!(
        person.rows_from("heard")[..3],
        ["heard hello", "", "started again"]
    );
    assert_eq!(
        fs::read_to_string(path("before")).unwrap(),
        fs::read_to_string(path("after")).unwrap()
    );
    person.see("❯ claude").await;
    person.press(b"\x1b[B\x1b[B\r").await;

    // It opens at the roadmap chosen last, inside its folder.
    person.see("❯   ▸ Synthetic roadmap  1 of 4 done").await;
    person.press(b"/trip").await;
    person.see("Nothing matches").await;
    person.press(b"\x15INSIDE").await;
    person.see("❯ Roadmap inside a node  0 of 3 done · in Synthetic roadmap, in Work").await;
    person.press(b"\r").await;
    person.see("Choose your agent's kind of node in Roadmap inside a node").await;
    person.press(b"\r").await;
    person.see("Start your agent on developer nodes of Roadmap inside a node").await;

    person.press(b"\x1bOA").await;
    person.see("❯ Leave").await;
    person.press(b"\r").await;
    person.see("left").await;
    assert!(!person.terminal.screen().hide_cursor());
    assert!(shell.wait().await.unwrap().success());
}
