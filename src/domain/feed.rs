use crate::domain::roadmap::{KindLabel, NodeId, Roadmap, Standing};

// The node to hand over, by what the agent's conversation holds of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handout {
    // The agent has just started. A person may have prepared or resumed its conversation.
    First(NodeId),
    // Another node was handed over before it.
    Next(NodeId),
    // It was itself the last one handed over, so the agent remembers it.
    Again(NodeId),
    // The agent had it before, and another node since.
    Returned(NodeId),
}

impl Handout {
    pub fn node(&self) -> &NodeId {
        match self {
            Handout::First(node)
            | Handout::Next(node)
            | Handout::Again(node)
            | Handout::Returned(node) => node,
        }
    }

    // Whether the conversation is about another node, and would only be in the way.
    pub fn needs_fresh_conversation(&self) -> bool {
        match self {
            Handout::First(_) | Handout::Again(_) => false,
            Handout::Next(_) | Handout::Returned(_) => true,
        }
    }
}

// The agent's node, with what was in front of it when it was handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Current {
    node: NodeId,
    prerequisites: Vec<NodeId>,
}

// The node the agent has now, and those that wait for a person or for other nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Feed {
    current: Option<Current>,
    waiting: Vec<NodeId>,
    // The one handed over last, also when it is done or waits.
    last: Option<NodeId>,
}

impl Feed {
    pub fn current(&self) -> Option<&NodeId> {
        self.current.as_ref().map(|current| &current.node)
    }

    // For an agent that is ready. It gets nothing while its node stands as it did: it may be talking to a person.
    pub fn next(&mut self, roadmap: &Roadmap, kind: &KindLabel) -> Option<Handout> {
        if let Some(current) = self.current.take() {
            let is_as_before = roadmap.prerequisites(&current.node) == current.prerequisites;
            match roadmap.standing(&current.node, kind) {
                Standing::Workable if is_as_before => {
                    self.current = Some(current);
                    return None;
                }
                // The agent put something in front of it, which may be answered already.
                Standing::Workable | Standing::Waiting => self.waiting.push(current.node),
                Standing::NotOurs => {}
            }
        }
        self.waiting.retain(|node| roadmap.standing(node, kind) != Standing::NotOurs);

        let held: Vec<&NodeId> = self.waiting.iter().collect();
        let node = roadmap.next_node(kind, &held)?.clone();
        let handout = match &self.last {
            None => Handout::First(node),
            Some(last) if *last == node => Handout::Again(node),
            Some(_) if self.waiting.contains(&node) => Handout::Returned(node),
            Some(_) => Handout::Next(node),
        };

        Some(handout)
    }

    pub fn take(&mut self, handout: &Handout, roadmap: &Roadmap) {
        let node = handout.node().clone();
        self.waiting.retain(|waiting| *waiting != node);
        self.last = Some(node.clone());
        self.current = Some(Current {
            prerequisites: roadmap.prerequisites(&node).to_vec(),
            node,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::roadmap::{Node, NodeState};

    fn roadmap(nodes: &[(&str, NodeState)]) -> Roadmap {
        let developer = KindLabel::new("Developer");
        let nodes = nodes.iter().map(|(id, state)| {
            let (id, prerequisites) = id.split_once(" after ").unwrap_or((id, ""));
            let prerequisites = NodeId::new(prerequisites).into_iter().collect();
            Node::new(node(id), developer.clone(), *state, prerequisites, false)
        });

        Roadmap::new(
            "Synthetic roadmap",
            developer.clone().into_iter().collect(),
            nodes.collect(),
        )
    }

    fn node(id: &str) -> NodeId {
        NodeId::new(id).unwrap()
    }

    #[test]
    fn the_next_node_comes_only_when_the_one_before_it_is_done() {
        let developer = KindLabel::new("Developer").unwrap();
        let mut feed = Feed::default();
        let start = roadmap(&[("one", NodeState::Available), ("two", NodeState::Available)]);
        let later = roadmap(&[("one", NodeState::Complete), ("two", NodeState::Available)]);

        assert_eq!(
            feed.next(&start, &developer),
            Some(Handout::First(node("one")))
        );
        feed.take(&Handout::First(node("one")), &start);
        assert_eq!(feed.next(&start, &developer), None);
        assert_eq!(
            feed.next(&later, &developer),
            Some(Handout::Next(node("two")))
        );
    }

    #[test]
    fn a_node_that_waited_for_an_answer_comes_back_before_new_ones() {
        let developer = KindLabel::new("Developer").unwrap();
        let mut feed = Feed::default();
        let start = roadmap(&[("asks", NodeState::Available)]);
        feed.take(&Handout::First(node("asks")), &start);
        let asked = roadmap(&[("new", NodeState::Available), ("asks", NodeState::Locked)]);
        let answered = roadmap(&[
            ("new", NodeState::Complete),
            ("newer", NodeState::Available),
            ("asks", NodeState::Available),
        ]);

        let meanwhile = feed.next(&asked, &developer).unwrap();
        assert_eq!(meanwhile, Handout::Next(node("new")));
        feed.take(&meanwhile, &asked);
        let back = feed.next(&answered, &developer).unwrap();
        assert_eq!(back, Handout::Returned(node("asks")));
        feed.take(&back, &answered);
        assert_eq!(
            (feed.current(), feed.waiting.len()),
            (Some(&node("asks")), 0)
        );
    }

    #[test]
    fn a_node_that_waited_with_nothing_in_between_is_still_remembered() {
        let developer = KindLabel::new("Developer").unwrap();
        let mut feed = Feed::default();
        let start = roadmap(&[("asks", NodeState::Available)]);
        feed.take(&Handout::First(node("asks")), &start);

        let while_asked = feed.next(&roadmap(&[("asks", NodeState::Locked)]), &developer);
        let once_answered = feed.next(&start, &developer);

        assert_eq!(while_asked, None);
        assert_eq!(once_answered, Some(Handout::Again(node("asks"))));
    }

    #[test]
    fn only_a_conversation_about_another_node_is_cleared() {
        let handouts = [
            Handout::First(node("one")),
            Handout::Next(node("two")),
            Handout::Again(node("two")),
            Handout::Returned(node("one")),
        ];

        assert_eq!(
            handouts.map(|handout| handout.needs_fresh_conversation()),
            [false, true, false, true]
        );
    }

    #[test]
    fn an_answer_that_came_before_the_agent_stopped_brings_its_node_back_once() {
        let developer = KindLabel::new("Developer").unwrap();
        let mut feed = Feed::default();
        let start = roadmap(&[
            ("new", NodeState::Available),
            ("asks", NodeState::Available),
        ]);
        let answered = roadmap(&[
            ("new", NodeState::Available),
            ("asks after question", NodeState::Available),
        ]);
        feed.take(&Handout::First(node("asks")), &start);

        let back = feed.next(&answered, &developer).unwrap();
        assert_eq!(back, Handout::Again(node("asks")));
        feed.take(&back, &answered);
        assert_eq!(feed.next(&answered, &developer), None);
    }

    #[test]
    fn nothing_is_current_once_the_last_node_is_done() {
        let developer = KindLabel::new("Developer").unwrap();
        let mut feed = Feed::default();
        let start = roadmap(&[("last", NodeState::Available)]);
        feed.take(&Handout::First(node("last")), &start);

        let next = feed.next(&roadmap(&[("last", NodeState::Complete)]), &developer);

        assert_eq!((next, feed.current()), (None, None));
    }
}
