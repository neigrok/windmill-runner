use std::path::Path;

use crate::domain::errand::{Errand, SessionId};
use crate::terminals::Launch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    New,
    Resumed,
}

// The program a session runs in: how it is started, and how it says that a conversation is gone.
pub trait CodingAgent {
    fn launch(&self, errand: &Errand, opening: Opening, message: &str, folder: &Path) -> Launch;

    fn has_lost_conversation(&self, session: SessionId, screen: &str) -> bool;
}
