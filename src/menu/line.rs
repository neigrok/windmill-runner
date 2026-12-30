use crate::menu::page::{Body, Page};
use crate::menu::question::{Answer, Question};
use crate::terminal::keys::Key;

// Asks for a line of the person's own, which is never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    title: String,
    text: String,
}

impl Line {
    pub fn new(title: &str) -> Line {
        Line {
            title: title.to_owned(),
            text: String::new(),
        }
    }
}

impl Question for Line {
    type Given = String;

    fn page(&self) -> Page {
        Page::new(&self.title, Body::Typed(self.text.clone()))
    }

    fn press(&mut self, key: Key) -> Option<Answer<String>> {
        match key {
            Key::Interrupt => return Some(Answer::Leave),
            Key::Escape => return Some(Answer::Back),
            Key::Enter => {
                let line = self.text.trim();
                return (!line.is_empty()).then(|| Answer::Given(line.to_owned()));
            }
            Key::Letter(letter) => self.text.push(letter),
            Key::Erase => {
                self.text.pop();
            }
            Key::EraseLine => self.text.clear(),
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Control | Key::Other => {}
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_line_can_be_corrected_and_is_never_empty() {
        let mut line = Line::new("Type a command");
        let mut type_in = |text: &str| -> Vec<Answer<String>> {
            let keys = text.chars().map(Key::new);
            keys.filter_map(|key| line.press(key)).collect()
        };

        assert_eq!(type_in("\r \r"), []);
        assert_eq!(
            type_in("wrong\x15claude --model opuz\x7fs\r"),
            [Answer::Given("claude --model opus".to_owned())]
        );
    }
}
