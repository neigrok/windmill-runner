pub mod bridge;
pub mod claude;
pub mod coding_agent;
pub mod config;
pub mod domain;
pub mod errand_store;
pub mod herdr;
pub mod opencode;
pub mod roadmaps;
pub mod runner;
pub mod terminals;
pub mod windmill;
pub mod worktrees;

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::path::{self, Path};
use std::time::Duration;

use tokio::io::{BufReader, stdin, stdout};
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;

use crate::bridge::Bridge;
use crate::claude::ClaudeCode;
use crate::coding_agent::CodingAgent;
use crate::config::{CodingAgentName, Config};
use crate::errand_store::ErrandStore;
use crate::herdr::Herdr;
use crate::opencode::OpenCode;
use crate::runner::Runner;
use crate::windmill::Windmill;
use crate::worktrees::Worktrees;

const EVERY: Duration = Duration::from_secs(30);

pub async fn run() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    match arguments.as_slice() {
        [path] => work(Path::new(path)).await,
        [command, path] if command == "bridge" => bridge(Path::new(path)).await,
        _ => Err("usage: windmill-runner [bridge] <config.json>".into()),
    }
}

async fn bridge(path: &Path) -> Result<(), Box<dyn Error>> {
    let config = Config::read(path)?;
    let http = reqwest::Client::builder().timeout(EVERY).build()?;
    let bridge = Bridge::new(http, &config.endpoint, config.key);

    bridge.run(BufReader::new(stdin()), stdout()).await?;
    Ok(())
}

async fn work(path: &Path) -> Result<(), Box<dyn Error>> {
    let config = Config::read(path)?;
    let own_folder = config.workspace.join(config.tree.as_str());

    let errands = ErrandStore::new(&own_folder.join("errands"))?;
    let worktrees_folder = own_folder.join("worktrees");
    let worktrees =
        Worktrees::new(&config.repository, &worktrees_folder, config.tree.clone()).await?;

    let http = reqwest::Client::builder().timeout(EVERY).build()?;
    let windmill = Windmill::new(http, &config.endpoint, config.key, config.tree.clone());
    let herdr = Herdr::new(&config.herdr, config.tree.clone());
    let coding_agent: Box<dyn CodingAgent> = match config.coding_agent {
        CodingAgentName::Claude => Box::new(ClaudeCode {
            program: config.program,
            model: config.model,
            settings: config.settings,
            permissions: config.permissions,
            endpoint: config.endpoint,
            key_command: config.key_command,
        }),
        CodingAgentName::OpenCode => {
            // A session starts it from its worktree, so both paths are whole.
            let bridge = [
                env::current_exe()?.to_string_lossy().into_owned(),
                "bridge".to_owned(),
                path::absolute(path)?.to_string_lossy().into_owned(),
            ];
            Box::new(OpenCode::new(
                &config.program,
                &config.model,
                &config.permissions,
                &own_folder.join("opencode"),
                bridge.to_vec(),
            )?)
        }
    };
    let mut runner = Runner::new(
        windmill,
        herdr,
        worktrees,
        errands,
        coding_agent,
        config.tree,
        config.kind,
    );

    // Ctrl-C, a stop and a closed terminal end the runner alone. The next start finds its sessions.
    let stop = CancellationToken::new();
    let mut interrupted = signal(SignalKind::interrupt())?;
    let mut terminated = signal(SignalKind::terminate())?;
    let mut hung_up = signal(SignalKind::hangup())?;
    let stopped = stop.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = interrupted.recv() => {}
            _ = terminated.recv() => {}
            _ = hung_up.recv() => {}
        }
        stopped.cancel();
    });

    runner.run(EVERY, &stop).await?;
    Ok(())
}
