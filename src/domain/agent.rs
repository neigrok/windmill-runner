use crate::domain::roadmap::NodeId;

// What the agent last said it was doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentState {
    #[default]
    Unheard,
    Working,
    Ready,
    Blocked,
}

// Which agent it is, by the name it gives itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum App {
    ClaudeCode,
    OpenCode,
    #[default]
    Other,
}

impl App {
    pub fn new(name: &str) -> App {
        match name {
            "claude-code" => App::ClaudeCode,
            "opencode" => App::OpenCode,
            _ => App::Other,
        }
    }

    // What a person types to start a fresh conversation. The old one is kept by the agent.
    fn clear_command(self) -> Option<&'static str> {
        match self {
            App::ClaudeCode => Some("/clear"),
            App::OpenCode => Some("/new"),
            App::Other => None,
        }
    }
}

// One status report of the agent's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub app: App,
    pub state: AgentState,
}

// The agent inside the runner: what it said of itself, and the nodes it has started on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Agent {
    app: App,
    state: AgentState,
    // In the conversation it is in now, and in those before it.
    remembered: Vec<NodeId>,
    forgotten: Vec<NodeId>,
}

impl Agent {
    pub fn state(&self) -> AgentState {
        self.state
    }

    pub fn remembers(&self, node: &NodeId) -> bool {
        self.remembered.contains(node)
    }

    pub fn has_forgotten(&self, node: &NodeId) -> bool {
        !self.remembers(node) && self.forgotten.contains(node)
    }

    // Answers whether its state is a new one.
    pub fn hear(&mut self, report: Report) -> bool {
        let is_new = report.state != self.state;
        self.app = report.app;
        self.state = report.state;

        is_new
    }

    pub fn start(&mut self, node: NodeId) {
        if !self.remembers(&node) {
            self.remembered.push(node);
        }
    }

    // What to type before the node, when the conversation is about another one. It stays when no node was worked in it
    // yet: a person may have resumed or prepared it.
    pub fn clear_command(&self, node: &NodeId) -> Option<&'static str> {
        if self.remembered.is_empty() || self.remembers(node) {
            return None;
        }

        self.app.clear_command()
    }

    pub fn forget(&mut self) {
        self.forgotten.append(&mut self.remembered);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(app: App) -> Agent {
        let mut agent = Agent::default();
        agent.hear(Report {
            app,
            state: AgentState::Ready,
        });
        agent
    }

    #[test]
    fn a_conversation_is_cleared_once_and_only_for_another_node() {
        let one = NodeId::new("one").unwrap();
        let two = NodeId::new("two").unwrap();
        let mut agent = agent(App::ClaudeCode);

        assert_eq!(agent.clear_command(&one), None);
        agent.start(one.clone());
        assert_eq!(agent.clear_command(&one), None);
        assert_eq!(agent.clear_command(&two), Some("/clear"));

        agent.forget();
        assert_eq!(agent.clear_command(&two), None);
        agent.start(two);
        assert!(agent.has_forgotten(&one));
        assert_eq!(agent.clear_command(&one), Some("/clear"));
    }

    #[test]
    fn an_agent_without_a_known_command_keeps_its_one_conversation() {
        let one = NodeId::new("one").unwrap();
        let two = NodeId::new("two").unwrap();
        let mut agent = agent(App::new("agent"));
        agent.start(one.clone());

        assert_eq!(agent.clear_command(&two), None);
        agent.start(two);
        assert!(agent.remembers(&one));
    }
}
