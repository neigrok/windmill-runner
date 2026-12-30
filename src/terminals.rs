use std::future::Future;
use std::io;
use std::path::PathBuf;

use thiserror::Error;

use crate::domain::errand::SessionId;
use crate::domain::roadmap::NodeId;
use crate::domain::step::SessionState;

#[derive(Debug, Error)]
pub enum TerminalsError {
    #[error("herdr could not be run: {0}")]
    NotRun(#[from] io::Error),
    #[error("herdr did not answer {method}")]
    Silent { method: &'static str },
    #[error("herdr refused {method}: {reason}")]
    Refused {
        method: &'static str,
        reason: String,
    },
    #[error("herdr's answer to {method} could not be read: {reason}")]
    Unreadable {
        method: &'static str,
        reason: String,
    },
    #[error("the session has no open terminal to type in")]
    NoTerminal,
}

// A session to open in a terminal. herdr keeps the arguments on disk, so nothing secret goes there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub node: NodeId,
    pub session: SessionId,
    pub folder: PathBuf,
    pub arguments: Vec<String>,
}

// Where sessions live. A terminal outlives the runner, and a person can look into it and type.
pub trait Terminals {
    fn state(
        &self,
        session: SessionId,
    ) -> impl Future<Output = Result<SessionState, TerminalsError>>;

    fn open(&self, launch: &Launch) -> impl Future<Output = Result<(), TerminalsError>>;

    fn type_in(
        &self,
        session: SessionId,
        text: &str,
    ) -> impl Future<Output = Result<(), TerminalsError>>;

    fn close(&self, session: SessionId) -> impl Future<Output = Result<(), TerminalsError>>;
}
