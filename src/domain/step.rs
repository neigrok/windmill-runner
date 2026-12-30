use std::fmt;

use crate::domain::errand::Errand;
use crate::domain::roadmap::{KindLabel, NodeId, Roadmap, Standing};

// What a session's terminal says of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionState {
    Absent,
    Starting,
    Working,
    Idle,
    Blocked { on: String },
    Closed,
    NotStarted { screen: String },
    Lost,
}

// How far the session was told to work its node, since the node last unlocked or the runner started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Telling {
    Untold,
    Told,
    Reminded,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    errand: Errand,
    session: SessionState,
    telling: Telling,
    settled_rounds: u32,
}

impl Held {
    // Twenty rounds are ten minutes, which is long enough for a session's last words.
    const LAST_WORDS: u32 = 20;

    // `settled_rounds` counts the rounds since the node could last be worked.
    pub fn new(
        errand: Errand,
        session: SessionState,
        telling: Telling,
        settled_rounds: u32,
    ) -> Held {
        Held {
            errand,
            session,
            telling,
            settled_rounds,
        }
    }

    // A server it left running keeps a session `working` for good.
    fn is_busy(&self) -> bool {
        self.session == SessionState::Working && self.settled_rounds < Self::LAST_WORDS
    }

    // What to do for a node that can be worked, by how its session is.
    pub fn next_step(&self) -> Step {
        let errand = self.errand.clone();
        let call = |reason: CallReason| Step::CallOwner {
            node: self.errand.node().clone(),
            reason,
        };

        match (&self.session, self.telling) {
            (SessionState::Working, _) => Step::Wait,
            (SessionState::Starting, _) => call(CallReason::StillStarting),
            (SessionState::Blocked { on }, _) => call(CallReason::Blocked { on: on.clone() }),
            (SessionState::Lost, _) => Step::TakeOver { errand },

            (SessionState::Idle, Telling::Untold) => Step::Resume { errand },
            (SessionState::Idle, Telling::Told) => Step::Remind { errand },
            (SessionState::Idle, Telling::Reminded) => call(CallReason::StoppedAgain),

            (
                SessionState::Absent | SessionState::Closed | SessionState::NotStarted { .. },
                Telling::Untold,
            ) => Step::Reopen { errand },
            (SessionState::Absent | SessionState::Closed, Telling::Told | Telling::Reminded) => {
                call(CallReason::Closed)
            }
            (SessionState::NotStarted { screen }, Telling::Told | Telling::Reminded) => {
                Step::Stop {
                    node: self.errand.node().clone(),
                    screen: screen.clone(),
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallReason {
    StillStarting,
    Blocked { on: String },
    Closed,
    StoppedAgain,
}

impl fmt::Display for CallReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CallReason::StillStarting => write!(formatter, "its session has not started yet"),
            CallReason::Blocked { on } => write!(formatter, "its session waits for you: {on}"),
            CallReason::Closed => write!(
                formatter,
                "its session was closed and the node is still available. Start the runner again to go on"
            ),
            CallReason::StoppedAgain => write!(
                formatter,
                "its session stopped twice and the node is still available. Type to it to go on"
            ),
        }
    }
}

// The one thing a round does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Wait,
    LetGo { errand: Errand },
    Open { node: NodeId },
    Resume { errand: Errand },
    Reopen { errand: Errand },
    Remind { errand: Errand },
    TakeOver { errand: Errand },
    CallOwner { node: NodeId, reason: CallReason },
    Stop { node: NodeId, screen: String },
}

impl Step {
    // `held` is in the order the nodes were taken.
    pub fn decide(roadmap: &Roadmap, kind: &KindLabel, held: &[Held]) -> Step {
        // One session at a time, and one that has completed its node may still be writing.
        if held.iter().any(Held::is_busy) {
            return Step::Wait;
        }

        let finished = held
            .iter()
            .find(|held| roadmap.standing(held.errand.node(), kind) == Standing::NotOurs);
        if let Some(finished) = finished {
            return Step::LetGo {
                errand: finished.errand.clone(),
            };
        }

        let held_ids: Vec<&NodeId> = held.iter().map(|held| held.errand.node()).collect();
        let Some(node) = roadmap.next_node(kind, &held_ids) else {
            return Step::Wait;
        };
        let Some(held) = held.iter().find(|held| held.errand.node() == node) else {
            return Step::Open { node: node.clone() };
        };

        held.next_step()
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use uuid::Uuid;

    use super::*;
    use crate::domain::errand::SessionId;
    use crate::domain::roadmap::{Node, NodeState};

    fn developer() -> KindLabel {
        KindLabel::new("Developer").unwrap()
    }

    fn node(id: &str, state: NodeState) -> Node {
        Node::new(NodeId::new(id).unwrap(), Some(developer()), state, false)
    }

    fn errand(id: &str) -> Errand {
        Errand::new(
            NodeId::new(id).unwrap(),
            SessionId::new(Uuid::nil()),
            UNIX_EPOCH,
        )
    }

    fn call(reason: CallReason) -> Step {
        Step::CallOwner {
            node: NodeId::new("big-task").unwrap(),
            reason,
        }
    }

    // The step for one held node that can be worked.
    fn step(session: SessionState, telling: Telling) -> Step {
        let roadmap = Roadmap::new(vec![], vec![node("big-task", NodeState::Available)]);

        Step::decide(
            &roadmap,
            &developer(),
            &[Held::new(errand("big-task"), session, telling, 0)],
        )
    }

    #[test]
    fn waits_while_any_session_works_even_one_whose_node_is_complete() {
        let roadmap = Roadmap::new(
            vec![],
            vec![
                node("done-task", NodeState::Complete),
                node("new-task", NodeState::Available),
            ],
        );
        let writing_its_last_words =
            Held::new(errand("done-task"), SessionState::Working, Telling::Told, 0);

        let next = Step::decide(&roadmap, &developer(), &[writing_its_last_words]);

        assert_eq!(next, Step::Wait);
    }

    #[test]
    fn stops_waiting_for_a_session_that_goes_on_long_after_its_node_is_settled() {
        let roadmap = Roadmap::new(
            vec![],
            vec![
                node("done-task", NodeState::Complete),
                node("task-with-question", NodeState::Locked),
                node("new-task", NodeState::Available),
            ],
        );
        let working = |id: &str, settled_rounds: u32| {
            Held::new(
                errand(id),
                SessionState::Working,
                Telling::Told,
                settled_rounds,
            )
        };
        let decide = |held: Held| Step::decide(&roadmap, &developer(), &[held]);

        assert_eq!(decide(working("done-task", 19)), Step::Wait);
        assert_eq!(
            decide(working("done-task", 20)),
            Step::LetGo {
                errand: errand("done-task")
            }
        );
        assert_eq!(decide(working("task-with-question", 19)), Step::Wait);
        assert_eq!(
            decide(working("task-with-question", 20)),
            Step::Open {
                node: NodeId::new("new-task").unwrap()
            }
        );
    }

    #[test]
    fn lets_go_of_a_node_that_is_no_longer_ours_before_it_opens_a_new_one() {
        let roadmap = Roadmap::new(
            vec![],
            vec![
                node("done-task", NodeState::Complete),
                node("new-task", NodeState::Available),
            ],
        );
        let done = Held::new(errand("done-task"), SessionState::Idle, Telling::Told, 0);

        let next = Step::decide(&roadmap, &developer(), &[done]);

        assert_eq!(
            next,
            Step::LetGo {
                errand: errand("done-task")
            }
        );
    }

    #[test]
    fn opens_a_new_node_while_a_held_one_waits_for_its_answer() {
        let roadmap = Roadmap::new(
            vec![],
            vec![
                node("task-with-question", NodeState::Locked),
                node("new-task", NodeState::Available),
            ],
        );
        let waiting = Held::new(
            errand("task-with-question"),
            SessionState::Idle,
            Telling::Told,
            0,
        );

        let next = Step::decide(&roadmap, &developer(), &[waiting]);

        assert_eq!(
            next,
            Step::Open {
                node: NodeId::new("new-task").unwrap()
            }
        );
    }

    #[test]
    fn waits_when_no_node_can_be_worked() {
        let roadmap = Roadmap::new(vec![], vec![node("task-with-question", NodeState::Locked)]);
        let waiting = Held::new(
            errand("task-with-question"),
            SessionState::Closed,
            Telling::Untold,
            0,
        );

        let next = Step::decide(&roadmap, &developer(), &[waiting]);

        assert_eq!(next, Step::Wait);
    }

    #[test]
    fn a_node_that_unlocked_goes_back_to_its_session_whether_that_is_still_open_or_not() {
        let errand = errand("big-task");
        let resume = Step::Resume {
            errand: errand.clone(),
        };
        let reopen = Step::Reopen { errand };

        assert_eq!(step(SessionState::Idle, Telling::Untold), resume);
        assert_eq!(step(SessionState::Closed, Telling::Untold), reopen);
        assert_eq!(step(SessionState::Absent, Telling::Untold), reopen);
    }

    #[test]
    fn a_session_that_stops_early_is_reminded_once_and_then_the_owner_is_called() {
        let remind = Step::Remind {
            errand: errand("big-task"),
        };

        assert_eq!(step(SessionState::Idle, Telling::Told), remind);
        assert_eq!(
            step(SessionState::Idle, Telling::Reminded),
            call(CallReason::StoppedAgain)
        );
    }

    #[test]
    fn a_new_session_takes_over_when_the_conversation_is_lost() {
        let take_over = Step::TakeOver {
            errand: errand("big-task"),
        };

        assert_eq!(step(SessionState::Lost, Telling::Told), take_over);
    }

    #[test]
    fn the_owner_is_called_to_a_session_that_only_a_person_can_move() {
        let blocked = SessionState::Blocked {
            on: "trust this folder".to_owned(),
        };

        assert_eq!(
            step(blocked, Telling::Told),
            call(CallReason::Blocked {
                on: "trust this folder".to_owned()
            })
        );
        assert_eq!(
            step(SessionState::Closed, Telling::Told),
            call(CallReason::Closed)
        );
        assert_eq!(
            step(SessionState::Starting, Telling::Told),
            call(CallReason::StillStarting)
        );
    }

    #[test]
    fn stops_with_what_the_screen_says_when_its_program_did_not_start() {
        let not_started = SessionState::NotStarted {
            screen: "unknown option".to_owned(),
        };

        assert_eq!(
            step(not_started, Telling::Told),
            Step::Stop {
                node: NodeId::new("big-task").unwrap(),
                screen: "unknown option".to_owned(),
            }
        );
    }
}
