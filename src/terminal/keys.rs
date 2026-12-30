use std::mem;
use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use crate::terminal::scanner::{Piece, Scanner};

// What a person pressed, however their terminal spells it.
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
    // Page Up and the like. It leaves the text as it is.
    Scroll,
    // One that the runner does not know. It may bring back an old text or complete one.
    Other,
}

impl Key {
    pub fn new(character: char) -> Key {
        match character {
            '\r' => Key::Enter,
            '\x1b' => Key::Escape,
            '\x03' => Key::Interrupt,
            '\x15' => Key::EraseLine,
            '\x08' | '\x7f' => Key::Erase,
            control if control.is_control() => Key::Other,
            letter => Key::Letter(letter),
        }
    }
}

#[derive(Debug, Default)]
pub struct KeyReader {
    scanner: Scanner,
    // The first bytes of a character that has not come whole yet.
    partial: Vec<u8>,
    // How many letters a paste has brought so far, while it comes.
    pasted: Option<usize>,
    read_at: Option<Instant>,
}

impl KeyReader {
    // The rest of a cut sequence comes much sooner than a person's next key.
    pub const ALONE: Duration = Duration::from_millis(50);
    const PASTE_STARTS: &'static [u8] = b"\x1b[200~";
    const PASTE_ENDS: &'static [u8] = b"\x1b[201~";
    const CTRL: u32 = 4;
    // Caps Lock and Num Lock.
    const LOCKS: u32 = 64 | 128;
    const KEYPAD_ENTER: u32 = 57414;
    // Where the keypad and the function keys are.
    const WITHOUT_CHARACTER: RangeInclusive<u32> = 0xe000..=0xf8ff;

    // Whether it may be a key, or a sequence that was cut. Only time tells them apart.
    pub fn holds_key(&self) -> bool {
        self.pasted.is_none() && self.scanner.holds_key()
    }

    pub fn take_late_key(&mut self) -> Option<Key> {
        if !self.holds_key() || self.read_at.is_none_or(|at| at.elapsed() < Self::ALONE) {
            return None;
        }

        match self.scanner.take_key().as_slice() {
            [] => None,
            [Scanner::ESCAPE] => Some(Key::Escape),
            _ => Some(Key::Other),
        }
    }

    pub fn read(&mut self, pressed: &[u8]) -> Vec<Key> {
        // The rest of a cut sequence can be late on a slow line. Nobody types it as one piece.
        let is_rest = matches!(pressed, [b'[' | b'O', _, ..])
            || pressed.ends_with(b"\x07")
            || pressed.ends_with(b"\x1b\\");
        let late_key = if is_rest { None } else { self.take_late_key() };
        let mut keys = Vec::from_iter(late_key);
        self.read_at = Some(Instant::now());

        for piece in self.scanner.scan(pressed) {
            match piece {
                Piece::Text(text) => {
                    self.partial.extend(text);
                    let bytes = mem::take(&mut self.partial);
                    for chunk in bytes.utf8_chunks() {
                        for character in chunk.valid().chars() {
                            // A line end inside a paste sends nothing.
                            keys.push(match &mut self.pasted {
                                Some(count) => {
                                    *count += 1;
                                    match character.is_control() {
                                        true => Key::Letter(' '),
                                        false => Key::Letter(character),
                                    }
                                }
                                None => Key::new(character),
                            });
                        }
                        self.partial = chunk.invalid().to_vec();
                    }
                }
                Piece::Sequence(sequence) => match sequence.as_slice() {
                    Self::PASTE_STARTS => self.pasted = Some(0),
                    // One without letters can be a picture, which the agent fetches itself.
                    Self::PASTE_ENDS => {
                        let is_unknown = self.pasted.take() == Some(0);
                        keys.extend(is_unknown.then_some(Key::Other));
                    }
                    _ => keys.extend(Self::read_sequence(&sequence)),
                },
            }
        }

        keys
    }

    fn read_sequence(sequence: &[u8]) -> Option<Key> {
        match sequence {
            // What the terminal says of itself: its answers, the mouse, and whether the window is in front.
            [Scanner::ESCAPE, b']' | b'P' | b'_' | b'^' | b'X', ..]
            | [Scanner::ESCAPE, b'[', b'?' | b'<' | b'=' | b'>', ..]
            | [
                Scanner::ESCAPE,
                b'[',
                ..,
                b'I' | b'O' | b'M' | b'R' | b'c' | b'n' | b't' | b'y',
            ] => None,
            // A key that is let go, from terminals that tell this too.
            [Scanner::ESCAPE, b'[', .., b':', b'3', _] => None,

            [Scanner::ESCAPE] => Some(Key::Escape),
            [Scanner::ESCAPE, b'[' | b'O', .., b'A'] => Some(Key::Up),
            [Scanner::ESCAPE, b'[' | b'O', .., b'B'] => Some(Key::Down),
            [Scanner::ESCAPE, b'[' | b'O', .., b'C'] => Some(Key::Right),
            [Scanner::ESCAPE, b'[' | b'O', .., b'D'] => Some(Key::Left),
            [Scanner::ESCAPE, b'[' | b'O', .., b'H' | b'F']
            | [Scanner::ESCAPE, b'[', b'5' | b'6', .., b'~'] => Some(Key::Scroll),
            // Some terminals send a key as `CSI code u`, and one pressed with others as `CSI code;modifiers u`.
            [Scanner::ESCAPE, b'[', code @ .., b'u'] => {
                let code = str::from_utf8(code).unwrap_or_default();
                // What follows a colon tells more of the same key.
                let mut fields = code.split(';').filter_map(|field| field.split(':').next());
                let code: u32 = fields.next().unwrap_or_default().parse().unwrap_or_default();
                let modifiers = match fields.next() {
                    None | Some("") => 0,
                    Some(modifiers) => {
                        modifiers.parse::<u32>().map_or(u32::MAX, |sum| sum.saturating_sub(1))
                    }
                };

                let character = match modifiers & !Self::LOCKS {
                    0 if code == Self::KEYPAD_ENTER => Some('\r'),
                    0 if Self::WITHOUT_CHARACTER.contains(&code) => None,
                    0 => char::from_u32(code),
                    Self::CTRL => char::from_u32(code & 0x1f),
                    _ => None,
                };
                Some(character.map_or(Key::Other, Key::new))
            }
            _ => Some(Key::Other),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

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
    fn every_key_shows_a_person_and_what_the_terminal_says_of_itself_does_not() {
        let read = |pressed: &str| KeyReader::default().read(pressed.as_bytes());

        assert_eq!(
            read("\t\x12\x1b[9u\x1b[114;5u\x1bOP\x1b[Z\x1bb\x1b[13;2u"),
            [Key::Other; 8]
        );
        assert_eq!(read("\x1b[5~\x1b[6;2~\x1b[H\x1bOF"), [Key::Scroll; 4]);
        assert_eq!(
            read("\x1b[99;69u\x1b[99;133u\x1b[99;5:1u"),
            [Key::Interrupt; 3]
        );
        assert_eq!(
            read("\x1b[57414;129u\x1b[57421;129u"),
            [Key::Enter, Key::Other]
        );
        assert_eq!(read("\x1b[97;1:3u\x1b[1;1:3A\x1b[97;3u"), [Key::Other]);

        let mouse_and_focus = "\x1b[<35;10;5M\x1b[<0;10;5m\x1b[I\x1b[O";
        let answers = "\x1b[?62;22c\x1b[12;40R\x1b[?1u\x1b]11;rgb:0/0/0\x1b\\\x1b[6;20;10t";
        assert_eq!(read(&format!("{mouse_and_focus}{answers}")), []);
    }

    #[test]
    fn a_later_key_is_no_part_of_the_one_before_it_and_the_rest_of_an_answer_is() {
        let mut reader = KeyReader::default();

        assert_eq!(reader.read(b"\x1b]"), []);
        assert_eq!(reader.read(b"11;rgb:0/0/0\x1b\\"), []);

        // Alt with P, a letter, Esc, and a letter.
        assert_eq!(reader.read(b"\x1bP"), []);
        thread::sleep(KeyReader::ALONE);
        assert_eq!(reader.read(b"a\x1b"), [Key::Other, Key::Letter('a')]);
        thread::sleep(KeyReader::ALONE);
        assert_eq!(reader.read(b"b"), [Key::Escape, Key::Letter('b')]);
    }

    #[test]
    fn a_sequence_that_was_cut_is_read_whole_however_late_its_rest_comes() {
        let mut reader = KeyReader::default();

        assert_eq!(reader.read(b"\x1b"), []);
        thread::sleep(KeyReader::ALONE);
        assert_eq!(reader.read(b"[A"), [Key::Up]);

        // An answer, cut behind its first byte and behind its second.
        assert_eq!(reader.read(b"\x1b"), []);
        thread::sleep(KeyReader::ALONE);
        assert_eq!(reader.read(b"]11;rgb:0/0/0\x1b\\"), []);
        assert_eq!(reader.read(b"\x1b]"), []);
        thread::sleep(KeyReader::ALONE);
        assert_eq!(reader.read(b"11;rgb:0/0/0\x07"), []);

        // The end of a paste, even in three parts.
        assert_eq!(reader.read(b"\x1b[200~a\x1b"), [Key::Letter('a')]);
        thread::sleep(KeyReader::ALONE);
        assert_eq!(reader.read(b"["), []);
        thread::sleep(KeyReader::ALONE);
        assert_eq!(reader.read(b"201~\r"), [Key::Enter]);
    }

    #[test]
    fn an_escape_is_held_until_it_is_known_to_be_the_key() {
        let mut reader = KeyReader::default();

        assert_eq!(reader.read(b"\x1b"), []);
        assert!(reader.holds_key());
        assert_eq!(reader.take_late_key(), None);
        thread::sleep(KeyReader::ALONE);
        assert_eq!(reader.take_late_key(), Some(Key::Escape));
        assert_eq!(reader.read(b"[A"), [Key::Letter('['), Key::Letter('A')]);

        assert_eq!(reader.read(b"\x1b\x1b[A"), [Key::Escape, Key::Up]);
    }
}
