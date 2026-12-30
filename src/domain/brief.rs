use std::fmt::Write;

use crate::domain::roadmap::{NodeId, TreeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guide {
    title: String,
    text: String,
}

impl Guide {
    pub fn new(title: &str, text: &str) -> Guide {
        Guide {
            title: title.to_owned(),
            text: text.to_owned(),
        }
    }
}

// What a new session is told of its node. The guides are the owner's, the farthest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    tree: TreeId,
    node: NodeId,
    label: String,
    description: String,
    guides: Vec<Guide>,
}

impl Brief {
    // How the runner learns that a session is ready for what comes next.
    const WHEN_YOU_STOP: &'static str = "
# When you stop

Mark your node complete when it is done. If you need the owner, put a node of theirs in front of yours and end your
turn: you are told when yours can be worked again.
";

    pub fn new(
        tree: TreeId,
        node: NodeId,
        label: &str,
        description: &str,
        guides: Vec<Guide>,
    ) -> Brief {
        Brief {
            tree,
            node,
            label: label.to_owned(),
            description: description.to_owned(),
            guides,
        }
    }

    pub fn first_message(&self) -> String {
        let mut message = format!(
            "Your node is `{}` in the roadmap `{}`: {}\n\n{}\n",
            self.node.as_str(),
            self.tree.as_str(),
            self.label,
            self.description
        );

        if !self.guides.is_empty() {
            message.push_str("\n# The guides above it, the farthest first\n");
        }
        for guide in &self.guides {
            let _ = write!(message, "\n## {}\n\n{}\n", guide.title, guide.text);
        }
        message.push_str(Self::WHEN_YOU_STOP);

        message
    }

    pub fn takeover_message(&self) -> String {
        format!(
            "{}\nAn earlier session worked on this node, and its conversation is gone. Before you go on, read what it \
             left on the node, on the nodes in front of it and on your branch, and merge origin/main.\n",
            self.first_message()
        )
    }
}

// What a session that knows its node is told when it is to go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nudge {
    Unlocked,
    Reminder,
}

impl Nudge {
    pub fn message(self, tree: &TreeId, node: &NodeId) -> String {
        let tree = tree.as_str();
        let node = node.as_str();
        match self {
            Nudge::Unlocked => format!(
                "Your node `{node}` in the roadmap `{tree}` can be worked again. Read it and the nodes in front of it: if \
                 you asked a question, its answer is written on it. Then carry on from where you stopped."
            ),
            Nudge::Reminder => format!(
                "You stopped, but your node `{node}` in the roadmap `{tree}` is still available. Read it and the nodes in \
                 front of it, then finish it. If you need the owner, put a question node in front of it. If it is \
                 done, write the evidence on it and complete it."
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_session_is_told_its_node_and_the_guides_above_it() {
        let brief = Brief::new(
            TreeId::new("t_0000000000000001").unwrap(),
            NodeId::new("big-task").unwrap(),
            "Big task",
            "Do the big task.",
            vec![
                Guide::new("Original roadmap", "Write simply."),
                Guide::new("Smaller roadmap", "Test everything."),
            ],
        );

        assert_eq!(
            brief.first_message(),
            "Your node is `big-task` in the roadmap `t_0000000000000001`: Big task\n\
             \n\
             Do the big task.\n\
             \n\
             # The guides above it, the farthest first\n\
             \n\
             ## Original roadmap\n\
             \n\
             Write simply.\n\
             \n\
             ## Smaller roadmap\n\
             \n\
             Test everything.\n\
             \n\
             # When you stop\n\
             \n\
             Mark your node complete when it is done. If you need the owner, put a node of theirs in front of yours \
             and end your\n\
             turn: you are told when yours can be worked again.\n"
        );
    }
}
