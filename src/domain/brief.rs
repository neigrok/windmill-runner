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

// What the agent is told of its node. The guides are the owner's, the farthest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    tree: TreeId,
    node: NodeId,
    label: String,
    description: String,
    guides: Vec<Guide>,
}

impl Brief {
    // How the runner learns that the agent is ready for what comes next.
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

    pub fn label(&self) -> &str {
        &self.label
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

    // For a node the agent had before, and left waiting for an answer or for other nodes.
    pub fn again_message(&self) -> String {
        format!(
            "Your node `{}` in the roadmap `{}`, {}, can be worked again. Read it and the nodes in front of it: if you \
             asked a question, its answer is written there. Then carry on from where you stopped.\n",
            self.node.as_str(),
            self.tree.as_str(),
            self.label
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_is_told_its_node_and_the_guides_above_it() {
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
