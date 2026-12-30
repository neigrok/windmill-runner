use crate::terminal::keys::{Key, KeyReader};

// How much a person has typed and not sent, so that the runner never types into the middle of it.
#[derive(Debug, Default)]
pub struct Draft {
    keys: KeyReader,
    letters: usize,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.letters == 0
    }

    pub fn note(&mut self, pressed: &[u8]) {
        for key in self.keys.read(pressed) {
            match key {
                // Return sends it; Ctrl-C and Ctrl-U throw it away.
                Key::Enter | Key::Interrupt | Key::EraseLine => self.letters = 0,
                Key::Erase => self.letters = self.letters.saturating_sub(1),
                Key::Letter(_) => self.letters += 1,
                Key::Up | Key::Down | Key::Left | Key::Right | Key::Escape => {}
            }
        }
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
        assert!(!is_empty_after(b"\x1b[200~pasted\x1b[201~"));
        assert!(is_empty_after(b"fix it\r"));
        assert!(is_empty_after(b"fix it\x03"));
        assert!(is_empty_after("né\x7f\x7f".as_bytes()));
        assert!(is_empty_after(b"fix it\x1b[13u"));
        assert!(is_empty_after(b"fix it\x1b[99;5u"));
        assert!(!is_empty_after(b"fix it\x1b[97;5u"));
    }

    #[test]
    fn what_the_terminal_itself_sends_is_no_draft() {
        let mut draft = Draft::default();

        draft.note(b"\x1b[<35;10;5M\x1b[I\x1b[A\x1bOA\x1b]7501;?:states=idle\x1b\\\x1b[?62;22c");

        assert!(draft.is_empty());
    }
}
