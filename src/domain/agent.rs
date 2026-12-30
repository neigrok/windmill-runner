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
    pub fn clear_command(self) -> Option<&'static str> {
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
