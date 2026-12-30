use std::mem;

// What a terminal is sent, cut where it may be cut: plain bytes, or one whole control sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Text(Vec<u8>),
    Sequence(Vec<u8>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Place {
    #[default]
    Text,
    Escape,
    Intermediate,
    // `ESC O`, which some keys start with. One more byte belongs to it.
    SingleShift,
    Control,
    String,
    StringEscape,
}

#[derive(Debug, Default)]
pub struct Scanner {
    place: Place,
    held: Vec<u8>,
    // How many bytes the last character still lacks.
    lacking: u8,
}

impl Scanner {
    pub const ESCAPE: u8 = 0x1b;
    const BELL: u8 = 0x07;

    // Whether something of the runner's own can go in here without breaking a sequence or a character.
    pub fn is_between(&self) -> bool {
        self.place == Place::Text && self.lacking == 0
    }

    // The escape key, or the start of a sequence that is still on its way.
    pub fn holds_escape(&self) -> bool {
        self.held == [Self::ESCAPE]
    }

    pub fn drop_escape(&mut self) {
        if self.holds_escape() {
            self.held.clear();
            self.place = Place::Text;
        }
    }

    // Alt with a letter, such as `ESC P`, or the start of a string that is still on its way.
    pub fn holds_string_start(&self) -> bool {
        self.place == Place::String && self.held.len() == 2
    }

    pub fn drop_string_start(&mut self) {
        if self.holds_string_start() {
            self.held.clear();
            self.place = Place::Text;
        }
    }

    pub fn scan(&mut self, bytes: &[u8]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let mut text = Vec::new();

        for &byte in bytes {
            if self.place == Place::StringEscape && byte != b'\\' {
                // The string was broken off, and this byte belongs to the sequence after it.
                self.held.pop();
                pieces.push(Piece::Sequence(mem::replace(
                    &mut self.held,
                    vec![Self::ESCAPE],
                )));
                self.place = Place::Escape;
            }

            let is_whole = match self.place {
                Place::Text if byte == Self::ESCAPE => {
                    if !text.is_empty() {
                        pieces.push(Piece::Text(mem::take(&mut text)));
                    }
                    self.place = Place::Escape;
                    self.lacking = 0;
                    false
                }
                Place::Text => {
                    self.lacking = match byte {
                        0x80..0xc0 => self.lacking.saturating_sub(1),
                        0xc0..0xe0 => 1,
                        0xe0..0xf0 => 2,
                        0xf0..=0xff => 3,
                        _ => 0,
                    };
                    text.push(byte);
                    continue;
                }
                // The sequence was broken off, and this byte starts the next one.
                Place::Escape | Place::SingleShift if byte == Self::ESCAPE => {
                    pieces.push(Piece::Sequence(mem::take(&mut self.held)));
                    self.place = Place::Escape;
                    false
                }
                Place::Escape => match byte {
                    b'[' => {
                        self.place = Place::Control;
                        false
                    }
                    b']' | b'P' | b'_' | b'^' | b'X' => {
                        self.place = Place::String;
                        false
                    }
                    0x20..0x30 => {
                        self.place = Place::Intermediate;
                        false
                    }
                    b'O' => {
                        self.place = Place::SingleShift;
                        false
                    }
                    _ => true,
                },
                Place::Intermediate => !(0x20..0x30).contains(&byte),
                Place::SingleShift => true,
                Place::Control => (0x40..0x7f).contains(&byte),
                Place::String if byte == Self::ESCAPE => {
                    self.place = Place::StringEscape;
                    false
                }
                Place::String => byte == Self::BELL,
                Place::StringEscape => true,
            };

            self.held.push(byte);
            if is_whole {
                pieces.push(Piece::Sequence(mem::take(&mut self.held)));
                self.place = Place::Text;
            }
        }

        if !text.is_empty() {
            pieces.push(Piece::Text(text));
        }
        pieces
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequences_come_whole_however_they_were_cut() {
        let sent = b"one\x1b[1;2Htwo\x1b]7501;?\x1b\\\x1b(B\x1b7\x1bOA\x1b]0;title\x07end";
        let expected = [
            Piece::Text(b"one".to_vec()),
            Piece::Sequence(b"\x1b[1;2H".to_vec()),
            Piece::Text(b"two".to_vec()),
            Piece::Sequence(b"\x1b]7501;?\x1b\\".to_vec()),
            Piece::Sequence(b"\x1b(B".to_vec()),
            Piece::Sequence(b"\x1b7".to_vec()),
            Piece::Sequence(b"\x1bOA".to_vec()),
            Piece::Sequence(b"\x1b]0;title\x07".to_vec()),
            Piece::Text(b"end".to_vec()),
        ];

        let at_once = Scanner::default().scan(sent);
        let mut scanner = Scanner::default();
        let one_by_one: Vec<Piece> = sent.iter().flat_map(|byte| scanner.scan(&[*byte])).collect();

        let sequences = |pieces: &[Piece]| -> Vec<Piece> {
            let is_sequence = |piece: &&Piece| matches!(piece, Piece::Sequence(_));
            pieces.iter().filter(is_sequence).cloned().collect()
        };
        assert_eq!(at_once, expected);
        assert_eq!(sequences(&one_by_one), sequences(&expected));
    }

    #[test]
    fn the_middle_of_a_character_or_a_sequence_is_no_place_to_cut() {
        let is_between_after = |bytes: &[u8]| {
            let mut scanner = Scanner::default();
            scanner.scan(bytes);
            scanner.is_between()
        };

        assert!(is_between_after("a│".as_bytes()));
        assert!(!is_between_after(&"│".as_bytes()[..2]));
        assert!(!is_between_after(b"\x1b[1;"));
        assert!(!is_between_after(b"\x1b]0;title"));
    }
}
