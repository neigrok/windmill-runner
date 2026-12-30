use std::fmt::Write;

use crate::domain::feed::Handout;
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
turn: you are told when yours can be worked again. Before you end it, write on your node what is done and where you
stopped, because you may come back to it without your memory of it.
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

    pub fn message(&self, handout: &Handout) -> String {
        let node = self.node.as_str();
        let tree = self.tree.as_str();
        let label = &self.label;

        let before = match handout {
            Handout::Again(_) => {
                return format!(
                    "Your node `{node}` in the roadmap `{tree}`, {label}, can be worked again. Read it and the nodes in \
                     front of it: if you asked a question, its answer is written there. Then carry on from where you \
                     stopped.\n"
                );
            }
            Handout::Reminder(_) => {
                return format!(
                    "Your node `{node}` in the roadmap `{tree}`, {label}, is still open, and you have stopped. If there \
                     is work left on it, carry on. Otherwise one of these is so:\n\
                     - It is done: mark it complete.\n\
                     - You need the owner: put a node of theirs with your question in front of it.\n\
                     - You are waiting for something that will wake you, such as a build, or you are talking with a \
                     person: end your turn, nothing else is needed.\n"
                );
            }
            Handout::New(_) => "",
            Handout::Forgotten(_) => {
                "It was worked before, in another conversation. What was done and what was answered is written on it \
                 and on the nodes in front of it. Read them, then carry on from there.\n\n"
            }
        };

        let description = &self.description;
        let mut message = format!(
            "Your node is `{node}` in the roadmap `{tree}`: {label}\n\n{before}{description}\n"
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
            brief.message(&Handout::New(brief.node.clone())),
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
             turn: you are told when yours can be worked again. Before you end it, write on your node what is done \
             and where you\n\
             stopped, because you may come back to it without your memory of it.\n"
        );
    }

    #[test]
    fn a_reminder_names_the_open_node_and_the_ways_on() {
        let node = NodeId::new("big-task").unwrap();
        let tree = TreeId::new("t_0000000000000001").unwrap();
        let brief = Brief::new(tree, node.clone(), "Big task", "Do the big task.", vec![]);

        assert_eq!(
            brief.message(&Handout::Reminder(node)),
            "Your node `big-task` in the roadmap `t_0000000000000001`, Big task, is still open, and you have stopped. \
             If there is work left on it, carry on. Otherwise one of these is so:\n\
             - It is done: mark it complete.\n\
             - You need the owner: put a node of theirs with your question in front of it.\n\
             - You are waiting for something that will wake you, such as a build, or you are talking with a person: \
             end your turn, nothing else is needed.\n"
        );
    }

    #[test]
    fn a_node_that_comes_back_is_told_in_full_only_to_an_agent_that_forgot_it() {
        let brief = Brief::new(
            TreeId::new("t_0000000000000001").unwrap(),
            NodeId::new("big-task").unwrap(),
            "Big task",
            "Do the big task.",
            vec![Guide::new("Original roadmap", "Write simply.")],
        );

        let remembered = brief.message(&Handout::Again(brief.node.clone()));
        let forgotten = brief.message(&Handout::Forgotten(brief.node.clone()));

        assert_eq!(
            remembered,
            "Your node `big-task` in the roadmap `t_0000000000000001`, Big task, can be worked again. Read it and the \
             nodes in front of it: if you asked a question, its answer is written there. Then carry on from where you \
             stopped.\n"
        );
        assert_eq!(
            forgotten,
            "Your node is `big-task` in the roadmap `t_0000000000000001`: Big task\n\
             \n\
             It was worked before, in another conversation. What was done and what was answered is written on it and \
             on the nodes in front of it. Read them, then carry on from there.\n\
             \n\
             Do the big task.\n\
             \n\
             # The guides above it, the farthest first\n\
             \n\
             ## Original roadmap\n\
             \n\
             Write simply.\n"
                .to_owned()
                + Brief::WHEN_YOU_STOP
        );
    }
}
