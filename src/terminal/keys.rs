use std::mem;

use crate::terminal::scanner::{Piece, Scanner};

// What a person pressed, however their terminal spells it. Keys that mean nothing to the runner are left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    Interrupt,
    Erase,
    EraseLine,
    Letter(char),
}

impl Key {
    pub fn new(character: char) -> Option<Key> {
        match character {
            '\r' => Some(Key::Enter),
            '\x1b' => Some(Key::Escape),
            '\x03' => Some(Key::Interrupt),
            '\x15' => Some(Key::EraseLine),
            '\x08' | '\x7f' => Some(Key::Erase),
            letter if !letter.is_control() => Some(Key::Letter(letter)),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct KeyReader {
    scanner: Scanner,
    // The first bytes of a character that has not come whole yet.
    partial: Vec<u8>,
}

impl KeyReader {
    // An escape alone may be the key, or a sequence that was cut. Only time tells them apart.
    pub fn holds_escape(&self) -> bool {
        self.scanner.holds_escape()
    }

    pub fn drop_escape(&mut self) {
        self.scanner.drop_escape();
    }

    pub fn read(&mut self, pressed: &[u8]) -> Vec<Key> {
        let mut keys = Vec::new();
        for piece in self.scanner.scan(pressed) {
            match piece {
                Piece::Text(text) => {
                    self.partial.extend(text);
                    let bytes = mem::take(&mut self.partial);
                    for chunk in bytes.utf8_chunks() {
                        keys.extend(chunk.valid().chars().filter_map(Key::new));
                        self.partial = chunk.invalid().to_vec();
                    }
                }
                Piece::Sequence(sequence) => keys.extend(Self::read_sequence(&sequence)),
            }
        }

        keys
    }

    fn read_sequence(sequence: &[u8]) -> Option<Key> {
        match sequence {
            [Scanner::ESCAPE] => Some(Key::Escape),
            [Scanner::ESCAPE, b'[' | b'O', .., b'A'] => Some(Key::Up),
            [Scanner::ESCAPE, b'[' | b'O', .., b'B'] => Some(Key::Down),
            [Scanner::ESCAPE, b'[' | b'O', .., b'C'] => Some(Key::Right),
            [Scanner::ESCAPE, b'[' | b'O', .., b'D'] => Some(Key::Left),
            // Some terminals send a key as `CSI code u`, and one pressed with Ctrl as `CSI code;5 u`.
            [Scanner::ESCAPE, b'[', code @ .., b'u'] => {
                let code = str::from_utf8(code).ok()?;
                let number: u32 = match code.strip_suffix(";5") {
                    Some(letter) => letter.parse::<u32>().ok()? & 0x1f,
                    None => code.parse().ok()?,
                };
                Key::new(char::from_u32(number)?)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_and_letters_are_read_however_they_are_spelled_and_cut() {
        let pressed =
            "\x1b[A\x1bOB\x1b[1;5A\x1b[C\x1bODЖ\x7f\r\x1b[13u\x1b[99;5u\x1b[27u".as_bytes();
        let expected = [
            Key::Up,
            Key::Down,
            Key::Up,
            Key::Right,
            Key::Left,
            Key::Letter('Ж'),
            Key::Erase,
            Key::Enter,
            Key::Enter,
            Key::Interrupt,
            Key::Escape,
        ];

        let at_once = KeyReader::default().read(pressed);
        let mut reader = KeyReader::default();
        let one_by_one: Vec<Key> = pressed.iter().flat_map(|byte| reader.read(&[*byte])).collect();

        assert_eq!(at_once, expected);
        assert_eq!(one_by_one, expected);
    }

    #[test]
    fn an_escape_is_held_until_it_is_known_to_be_the_key() {
        let mut reader = KeyReader::default();

        assert_eq!(reader.read(b"\x1b"), []);
        assert!(reader.holds_escape());
        reader.drop_escape();
        assert_eq!(reader.read(b"[A"), [Key::Letter('['), Key::Letter('A')]);

        assert_eq!(reader.read(b"\x1b\x1b[A"), [Key::Escape, Key::Up]);
    }
}
