use std::time::Instant;

use crate::domain::agent::Agent;
use crate::domain::roadmap::{KindLabel, NodeId, Roadmap, Standing};

// The node to hand over, by what the agent knows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handout {
    New(NodeId),
    // The agent started on it in the conversation it is in now.
    Again(NodeId),
    // The agent started on it in a conversation before this one.
    Forgotten(NodeId),
    // The agent has it, and stopped without a word.
    Reminder(NodeId),
}

impl Handout {
    pub fn node(&self) -> &NodeId {
        match self {
            Handout::New(node)
            | Handout::Again(node)
            | Handout::Forgotten(node)
            | Handout::Reminder(node) => node,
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
}

impl Feed {
    pub fn current(&self) -> Option<&NodeId> {
        self.current.as_ref().map(|current| &current.node)
    }

    // For an agent that is ready. While its node stands as it did it may be talking to a person, so it only gets a
    // reminder, and that once it was left alone.
    pub fn next(
        &mut self,
        roadmap: &Roadmap,
        kind: &KindLabel,
        agent: &Agent,
        now: Instant,
    ) -> Option<Handout> {
        if let Some(current) = self.current.take() {
            let is_as_before = roadmap.prerequisites(&current.node) == current.prerequisites;
            match roadmap.standing(&current.node, kind) {
                Standing::Workable if is_as_before => {
                    let node = current.node.clone();
                    self.current = Some(current);
                    return agent.needs_reminder(now).then_some(Handout::Reminder(node));
                }
                // The agent put something in front of it, which may be answered already.
                Standing::Workable | Standing::Waiting => self.waiting.push(current.node),
                Standing::NotOurs => {}
            }
        }
        self.waiting.retain(|node| roadmap.standing(node, kind) != Standing::NotOurs);

        let held: Vec<&NodeId> = self.waiting.iter().collect();
        let node = roadmap.next_node(kind, &held)?.clone();
        if agent.remembers(&node) {
            return Some(Handout::Again(node));
        }
        if agent.has_forgotten(&node) {
            return Some(Handout::Forgotten(node));
        }

        Some(Handout::New(node))
    }

    pub fn take(&mut self, node: NodeId, roadmap: &Roadmap) {
        self.waiting.retain(|waiting| *waiting != node);
        self.current = Some(Current {
            prerequisites: roadmap.prerequisites(&node).to_vec(),
            node,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::domain::agent::{AgentState, App, Report};
    use crate::domain::roadmap::{Node, NodeState};

    fn agent() -> Agent {
        Agent::new(Duration::from_mins(10))
    }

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
        let agent = agent();
        let mut feed = Feed::default();
        let start = roadmap(&[("one", NodeState::Available), ("two", NodeState::Available)]);
        let later = roadmap(&[("one", NodeState::Complete), ("two", NodeState::Available)]);

        assert_eq!(
            feed.next(&start, &developer, &agent, Instant::now()),
            Some(Handout::New(node("one")))
        );
        feed.take(node("one"), &start);
        assert_eq!(feed.next(&start, &developer, &agent, Instant::now()), None);
        assert_eq!(
            feed.next(&later, &developer, &agent, Instant::now()),
            Some(Handout::New(node("two")))
        );
    }

    #[test]
    fn a_node_that_waited_for_an_answer_comes_back_before_new_ones() {
        let developer = KindLabel::new("Developer").unwrap();
        let mut agent = agent();
        let mut feed = Feed::default();
        let start = roadmap(&[("asks", NodeState::Available)]);
        feed.take(node("asks"), &start);
        agent.start(node("asks"));
        let asked = roadmap(&[("new", NodeState::Available), ("asks", NodeState::Locked)]);
        let answered = roadmap(&[
            ("new", NodeState::Complete),
            ("newer", NodeState::Available),
            ("asks", NodeState::Available),
        ]);

        let meanwhile = feed.next(&asked, &developer, &agent, Instant::now());
        assert_eq!(meanwhile, Some(Handout::New(node("new"))));
        feed.take(node("new"), &asked);
        agent.forget();
        agent.start(node("new"));

        let back = feed.next(&answered, &developer, &agent, Instant::now());
        assert_eq!(back, Some(Handout::Forgotten(node("asks"))));
        feed.take(node("asks"), &answered);
        assert_eq!(
            (feed.current(), feed.waiting.len()),
            (Some(&node("asks")), 0)
        );
    }

    #[test]
    fn an_answer_that_came_before_the_agent_stopped_brings_its_node_back_once() {
        let developer = KindLabel::new("Developer").unwrap();
        let mut agent = agent();
        let mut feed = Feed::default();
        let start = roadmap(&[
            ("new", NodeState::Available),
            ("asks", NodeState::Available),
        ]);
        let answered = roadmap(&[
            ("new", NodeState::Available),
            ("asks after question", NodeState::Available),
        ]);
        feed.take(node("asks"), &start);
        agent.start(node("asks"));

        let back = feed.next(&answered, &developer, &agent, Instant::now());
        assert_eq!(back, Some(Handout::Again(node("asks"))));
        feed.take(node("asks"), &answered);
        assert_eq!(
            feed.next(&answered, &developer, &agent, Instant::now()),
            None
        );
    }

    #[test]
    fn a_node_that_changed_before_the_agent_started_on_it_is_still_new() {
        let developer = KindLabel::new("Developer").unwrap();
        let agent = agent();
        let mut feed = Feed::default();
        let start = roadmap(&[("big", NodeState::Available)]);
        let changed = roadmap(&[("big after small", NodeState::Available)]);
        feed.take(node("big"), &start);

        let back = feed.next(&changed, &developer, &agent, Instant::now());

        assert_eq!(back, Some(Handout::New(node("big"))));
    }

    #[test]
    fn an_agent_left_alone_is_reminded_only_of_a_node_that_is_still_open() {
        let developer = KindLabel::new("Developer").unwrap();
        let stopped = Instant::now();
        let later = stopped + Duration::from_mins(10);
        let mut agent = agent();
        let ready = Report {
            app: App::OpenCode,
            state: AgentState::Ready,
        };
        agent.start(node("one"));
        agent.hear(ready, stopped);

        let next = |state: NodeState, now: Instant| {
            let mut feed = Feed::default();
            feed.take(node("one"), &roadmap(&[("one", NodeState::Available)]));
            feed.next(&roadmap(&[("one", state)]), &developer, &agent, now)
        };

        assert_eq!(next(NodeState::Available, stopped), None);
        assert_eq!(
            next(NodeState::Available, later),
            Some(Handout::Reminder(node("one")))
        );
        assert_eq!(next(NodeState::Complete, later), None);
        assert_eq!(next(NodeState::Locked, later), None);
    }

    #[test]
    fn nothing_is_current_once_the_last_node_is_done() {
        let developer = KindLabel::new("Developer").unwrap();
        let mut feed = Feed::default();
        let start = roadmap(&[("last", NodeState::Available)]);
        let done = roadmap(&[("last", NodeState::Complete)]);
        feed.take(node("last"), &start);

        let next = feed.next(&done, &developer, &agent(), Instant::now());

        assert_eq!((next, feed), (None, Feed::default()));
    }
}
