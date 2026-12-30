use std::time::SystemTime;

use uuid::Uuid;

use crate::domain::roadmap::NodeId;

// A coding agent's conversation, by the id the runner gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(Uuid);

impl SessionId {
    pub fn new(id: Uuid) -> SessionId {
        SessionId(id)
    }

    pub fn random() -> SessionId {
        SessionId(Uuid::new_v4())
    }

    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

// A node the agent holds and the session that works it, which is all the roadmap cannot say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Errand {
    node: NodeId,
    session: SessionId,
    taken_at: SystemTime,
}

impl Errand {
    pub fn new(node: NodeId, session: SessionId, taken_at: SystemTime) -> Errand {
        Errand {
            node,
            session,
            taken_at,
        }
    }

    pub fn node(&self) -> &NodeId {
        &self.node
    }

    pub fn session(&self) -> SessionId {
        self.session
    }

    pub fn taken_at(&self) -> SystemTime {
        self.taken_at
    }

    pub fn with_session(self, session: SessionId) -> Errand {
        Errand { session, ..self }
    }
}
