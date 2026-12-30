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
use std::path::PathBuf;
use std::time::Duration;

use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;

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
    let Some(path) = env::args_os().nth(1).map(PathBuf::from) else {
        return Err("usage: windmill-runner <config.json>".into());
    };
    let config = Config::read(&path)?;
    let own_folder = config.workspace.join(config.tree.as_str());

    let errands = ErrandStore::new(&own_folder.join("errands"))?;
    let worktrees_folder = own_folder.join("worktrees");
    let worktrees =
        Worktrees::new(&config.repository, &worktrees_folder, config.tree.clone()).await?;

    let http = reqwest::Client::builder().timeout(EVERY).build()?;
    let windmill = Windmill::new(http, &config.endpoint, config.key, config.tree.clone());
    let herdr = Herdr::new(&config.herdr, config.tree.clone());
    let coding_agent: Box<dyn CodingAgent> = match config.coding_agent {
        CodingAgentName::Claude => Box::new(ClaudeCode::new(config.command)),
        CodingAgentName::OpenCode => Box::new(OpenCode::new(config.command)),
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
