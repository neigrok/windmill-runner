use std::time::{Duration, Instant};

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    app: App,
    state: AgentState,
    // In the conversation it is in now, and in those before it.
    remembered: Vec<NodeId>,
    forgotten: Vec<NodeId>,
    // How long it may be left alone with an open node.
    remind_after: Duration,
    // Since when it has changed its state no more, and no person has pressed a key.
    alone_since: Option<Instant>,
    may_have_unsent_text: bool,
    is_reminded: bool,
}

impl Agent {
    pub fn new(remind_after: Duration) -> Agent {
        Agent {
            app: App::default(),
            state: AgentState::default(),
            remembered: Vec::new(),
            forgotten: Vec::new(),
            remind_after,
            alone_since: None,
            may_have_unsent_text: false,
            is_reminded: false,
        }
    }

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
    pub fn hear(&mut self, report: Report, now: Instant) -> bool {
        let is_new = report.state != self.state;
        self.app = report.app;
        self.state = report.state;
        if is_new {
            self.alone_since = Some(now);
        }

        is_new
    }

    // A person pressed a key, and may have left text that they did not send.
    pub fn attend(&mut self, may_have_unsent_text: bool, now: Instant) {
        self.may_have_unsent_text = may_have_unsent_text;
        self.alone_since = Some(now);
    }

    // Whether it stopped, nobody is with it, and it was not told so since it started on its node.
    pub fn needs_reminder(&self, now: Instant) -> bool {
        let alone_for = self.alone_since.map(|since| now.duration_since(since));
        let is_left_alone = alone_for.is_some_and(|time| time >= self.remind_after);

        self.state == AgentState::Ready
            && is_left_alone
            && !self.may_have_unsent_text
            && !self.is_reminded
    }

    pub fn remind(&mut self) {
        self.is_reminded = true;
    }

    pub fn start(&mut self, node: NodeId) {
        self.is_reminded = false;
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
        let mut agent = Agent::new(Duration::from_mins(10));
        let ready = Report {
            app,
            state: AgentState::Ready,
        };
        agent.hear(ready, Instant::now());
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

    #[test]
    fn an_agent_left_alone_needs_one_reminder_for_each_start() {
        let start = Instant::now();
        let after = |minutes: u64| start + Duration::from_mins(minutes);
        let mut agent = Agent::new(Duration::from_mins(10));
        let report = |state: AgentState| Report {
            app: App::OpenCode,
            state,
        };
        agent.start(NodeId::new("one").unwrap());

        agent.hear(report(AgentState::Ready), start);
        agent.hear(report(AgentState::Ready), after(5));
        assert!(!agent.needs_reminder(after(9)));
        assert!(agent.needs_reminder(after(10)));

        agent.remind();
        agent.hear(report(AgentState::Working), after(11));
        agent.hear(report(AgentState::Ready), after(12));
        assert!(!agent.needs_reminder(after(60)));

        agent.start(NodeId::new("one").unwrap());
        assert!(agent.needs_reminder(after(60)));
    }

    #[test]
    fn a_key_starts_the_time_again_and_unsent_text_stops_it() {
        let start = Instant::now();
        let after = |minutes: u64| start + Duration::from_mins(minutes);
        let mut agent = Agent::new(Duration::from_mins(10));
        let ready = Report {
            app: App::OpenCode,
            state: AgentState::Ready,
        };
        agent.hear(ready, start);

        agent.attend(false, after(9));
        assert!(!agent.needs_reminder(after(18)));
        assert!(agent.needs_reminder(after(19)));

        agent.attend(true, after(20));
        assert!(!agent.needs_reminder(after(60)));
        agent.attend(false, after(61));
        assert!(!agent.needs_reminder(after(70)));
        assert!(agent.needs_reminder(after(71)));
    }

    #[test]
    fn an_agent_that_works_or_asks_or_says_nothing_of_itself_needs_no_reminder() {
        let start = Instant::now();
        let states = [
            AgentState::Unheard,
            AgentState::Working,
            AgentState::Blocked,
        ];

        let reminded = states.map(|state| {
            let mut agent = Agent::new(Duration::from_mins(10));
            let report = Report {
                app: App::ClaudeCode,
                state,
            };
            agent.hear(report, start);
            agent.attend(false, start);
            agent.needs_reminder(start + Duration::from_mins(60))
        });

        assert_eq!(reminded, [false, false, false]);
    }
}
