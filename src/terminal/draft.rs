use crate::terminal::keys::{Key, KeyReader};

// How much a person has typed and not sent, so that the runner never types into the middle of it.
#[derive(Debug, Default)]
pub struct Draft {
    keys: KeyReader,
    letters: usize,
    // A key was pressed that brings back an old text or completes one. Only the agent knows whether it did.
    may_be_recalled: bool,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.letters == 0
    }

    pub fn may_hold_text(&self) -> bool {
        self.letters > 0 || self.may_be_recalled
    }

    // What stood there was sent, or thrown away.
    pub fn clear(&mut self) {
        self.letters = 0;
        self.may_be_recalled = false;
    }

    // Answers whether a person pressed it, and not the terminal spoke of itself.
    pub fn note(&mut self, pressed: &[u8]) -> bool {
        let keys = self.keys.read(pressed);
        let is_pressed = !keys.is_empty() || self.keys.may_hold_key();

        for key in keys {
            match key {
                // Return sends it; Ctrl-C and Ctrl-U throw it away.
                Key::Enter | Key::Interrupt | Key::EraseLine => self.clear(),
                Key::Erase => self.letters = self.letters.saturating_sub(1),
                Key::Letter(_) => self.letters += 1,
                Key::Up | Key::Down | Key::Control => self.may_be_recalled = true,
                Key::Left | Key::Right | Key::Escape | Key::Other => {}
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
            draft.note(keys);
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
    fn a_key_that_can_bring_back_an_old_text_may_leave_one_until_it_is_sent() {
        let may_hold_text_after = |keys: &[u8]| {
            let mut draft = Draft::default();
            draft.note(keys);
            draft.may_hold_text()
        };

        assert!(may_hold_text_after(b"fix it"));
        assert!(may_hold_text_after(b"\x1b[A"));
        assert!(may_hold_text_after(b"\x12"));
        assert!(!may_hold_text_after(b"\x1b[A\r"));
        assert!(!may_hold_text_after(b"\t\x03"));
        assert!(!may_hold_text_after(b"\x1b[5~\x1b[C"));
    }

    #[test]
    fn what_the_terminal_itself_sends_is_neither_a_draft_nor_a_person() {
        let mut draft = Draft::default();

        assert!(!draft.note(b"\x1b[<35;10;5M\x1b[I\x1b]7501;?:states=idle\x1b\\\x1b[?62;22c"));
        assert!(draft.is_empty());

        // Arrows are what a terminal makes of the mouse's wheel.
        assert!(draft.note(b"\x1b[A\x1bOA"));
        assert!(draft.is_empty());
    }
}
