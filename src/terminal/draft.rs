use crate::terminal::scanner::{Piece, Scanner};

// How much a person has typed and not sent, so that the runner never types into the middle of it.
#[derive(Debug, Default)]
pub struct Draft {
    scanner: Scanner,
    letters: usize,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.letters == 0
    }

    pub fn note(&mut self, keys: &[u8]) {
        for piece in self.scanner.scan(keys) {
            match piece {
                Piece::Text(text) => text.iter().for_each(|byte| self.press(u32::from(*byte))),
                Piece::Sequence(sequence) => {
                    // Some terminals send a key as `CSI code u`, and one pressed with Ctrl as `CSI code;5 u`.
                    let key = sequence
                        .strip_prefix(b"\x1b[")
                        .and_then(|rest| rest.strip_suffix(b"u"))
                        .and_then(|code| str::from_utf8(code).ok())
                        .and_then(|code| match code.strip_suffix(";5") {
                            Some(letter) => letter.parse().ok().map(|letter: u32| letter & 0x1f),
                            None => code.parse().ok(),
                        });
                    if let Some(key) = key {
                        self.press(key);
                    }
                }
            }
        }
    }

    fn press(&mut self, key: u32) {
        match key {
            // Return sends it; Ctrl-C and Ctrl-U throw it away.
            0x0d | 0x03 | 0x15 => self.letters = 0,
            0x08 | 0x7f => self.letters = self.letters.saturating_sub(1),
            // The later bytes of one character.
            0x80..0xc0 => {}
            0x20.. => self.letters += 1,
            _ => {}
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

        draft.note(b"\x1b[<35;10;5M\x1b[I\x1b[A\x1b]7501;?:states=idle\x1b\\\x1b[?62;22c");

        assert!(draft.is_empty());
    }
}
