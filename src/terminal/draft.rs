use std::time::{Duration, Instant};

use crate::domain::agent::AgentState;
use crate::terminal::keys::{Key, KeyReader};

// How much a person has typed and not sent, so that the runner never types into the middle of it.
#[derive(Debug, Default)]
pub struct Draft {
    keys: KeyReader,
    letters: usize,
    uncounted: Uncounted,
}

// What may stand there beside the letters: only the agent knows what a key has brought back, and what a return did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Uncounted {
    #[default]
    Nothing,
    Possible,
    Returned(Instant),
}

impl Draft {
    // An agent says at once that it works on what was sent. Later it has woken by itself.
    const WORKS_WITHIN: Duration = Duration::from_secs(10);

    pub fn is_empty(&self) -> bool {
        self.letters == 0
    }

    pub fn may_hold_text(&self) -> bool {
        !self.is_empty() || self.uncounted != Uncounted::Nothing || self.keys.holds_key()
    }

    // The runner pressed return itself, which sent whatever stood there.
    pub fn clear(&mut self) {
        self.keys.take_late_key();
        self.letters = 0;
        self.uncounted = Uncounted::Nothing;
    }

    // The agent starts to work, so a return just before it did send the text and not only choose from a list.
    pub fn note_work(&mut self, now: Instant) {
        if let Uncounted::Returned(at) = self.uncounted
            && now.duration_since(at) < Self::WORKS_WITHIN
        {
            self.uncounted = Uncounted::Nothing;
        }
    }

    // Answers whether a person pressed it, and not the terminal spoke of itself.
    pub fn note(&mut self, pressed: &[u8], agent: AgentState) -> bool {
        let keys = self.keys.read(pressed);
        let is_pressed = !keys.is_empty() || self.keys.holds_key();

        for key in keys {
            match key {
                Key::Letter(_) => self.letters += 1,
                Key::Erase => self.letters = self.letters.saturating_sub(1),
                Key::Enter if self.is_empty() && self.uncounted == Uncounted::Nothing => {}
                Key::Enter => {
                    self.letters = 0;
                    // Typed text waits for an agent that works already, and no new work shows that it was sent.
                    let is_queued =
                        agent == AgentState::Working && self.uncounted == Uncounted::Nothing;
                    if !is_queued {
                        self.uncounted = Uncounted::Returned(Instant::now());
                    }
                }
                Key::Interrupt | Key::EraseLine => {
                    self.letters = 0;
                    self.uncounted = Uncounted::Possible;
                }
                Key::Up | Key::Down | Key::Left | Key::Right | Key::Escape | Key::Other => {
                    self.uncounted = Uncounted::Possible;
                }
                Key::Scroll => {}
            }
        }
        is_pressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_is_a_draft_until_it_is_sent_or_erased() {
        let is_empty_after = |keys: &[u8]| {
            let mut draft = Draft::default();
            draft.note(keys, AgentState::Ready);
            draft.is_empty()
        };

        assert!(!is_empty_after(b"fix it"));
        assert!(!is_empty_after(b"\x1b[200~pasted\r\n\x1b[201~"));
        assert!(is_empty_after(b"\x1b[200~pasted\r\n\x1b[201~\r"));
        assert!(is_empty_after(b"fix it\r"));
        assert!(is_empty_after(b"fix it\x03"));
        assert!(is_empty_after("né\x7f\x7f".as_bytes()));
        assert!(is_empty_after(b"fix it\x1b[13u"));
        assert!(is_empty_after(b"fix it\x1b[99;5u"));
        assert!(!is_empty_after(b"fix it\x1b[97;5u"));
    }

    #[test]
    fn only_a_return_that_work_starts_after_shows_that_no_text_is_left() {
        let may_hold_text_after = |keys: &[u8]| {
            let mut draft = Draft::default();
            draft.note(keys, AgentState::Ready);
            let before_work = draft.may_hold_text();
            draft.note_work(Instant::now());
            (before_work, draft.may_hold_text())
        };

        // An arrow, Ctrl-R, Esc twice, a picture, and a return that may have chosen an old text from a list.
        assert_eq!(may_hold_text_after(b"\x1b[A"), (true, true));
        assert_eq!(may_hold_text_after(b"\x12"), (true, true));
        assert_eq!(may_hold_text_after(b"\x1b\x1b"), (true, true));
        assert_eq!(may_hold_text_after(b"\x1b[200~\x1b[201~"), (true, true));
        assert_eq!(may_hold_text_after(b"\x1b[27u\x1b[27u\r"), (true, false));

        assert_eq!(may_hold_text_after(b"fix it\r"), (true, false));
        assert_eq!(may_hold_text_after(b"\x1b[5~a\x7f\r"), (false, false));
    }

    #[test]
    fn an_agent_that_wakes_by_itself_shows_nothing_of_a_return_long_before() {
        let mut draft = Draft::default();

        draft.note(b"\x12\r", AgentState::Ready);
        draft.note_work(Instant::now() + Duration::from_mins(1));

        assert!(draft.may_hold_text());
    }

    #[test]
    fn a_return_while_the_agent_works_sends_what_was_typed_but_shows_nothing_of_an_old_text() {
        let may_hold_text_after = |keys: &[u8]| {
            let mut draft = Draft::default();
            draft.note(keys, AgentState::Working);
            draft.may_hold_text()
        };

        assert!(!may_hold_text_after(b"fix it\r"));
        assert!(!may_hold_text_after(b"\x1b[200~pasted\r\x1b[201~\r"));
        assert!(may_hold_text_after(b"\x12fix\r"));
    }

    #[test]
    fn what_the_terminal_itself_sends_is_neither_a_draft_nor_a_person() {
        let mut draft = Draft::default();

        assert!(!draft.note(
            b"\x1b[<35;10;5M\x1b[I\x1b]7501;?:states=idle\x1b\\\x1b[?62;22c",
            AgentState::Ready
        ));
        assert!(draft.is_empty());

        // Arrows are what a terminal makes of the mouse's wheel.
        assert!(draft.note(b"\x1b[A\x1bOA", AgentState::Ready));
        assert!(draft.is_empty());
    }
}
