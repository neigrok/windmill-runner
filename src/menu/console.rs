use std::collections::VecDeque;
use std::future::Future;
use std::io::{self, Write};
use std::pin::pin;
use std::time::Duration;

use tokio::time::sleep;

use crate::menu::page::{Body, Page};
use crate::menu::question::{Answer, Question};
use crate::terminal::keys::{Key, KeyReader};
use crate::terminal::tty::Input;

// Shows the menu's pages and takes the person's answers. A terminal that is closed answers that they leave.
pub struct Console<W: Write> {
    out: W,
    input: Input,
    reader: KeyReader,
    pressed: VecDeque<Key>,
    has_page: bool,
}

impl<W: Write> Console<W> {
    // The rest of a cut sequence comes much sooner than a person's next key.
    const ESCAPE_ALONE: Duration = Duration::from_millis(50);

    pub fn new(out: W, input: Input) -> Console<W> {
        Console {
            out,
            input,
            reader: KeyReader::default(),
            pressed: VecDeque::new(),
            has_page: false,
        }
    }

    pub async fn ask<Q: Question>(&mut self, mut question: Q) -> io::Result<Answer<Q::Given>> {
        loop {
            let Some(key) = self.next_key(&question.page()).await? else {
                return Ok(Answer::Leave);
            };
            if let Some(answer) = question.press(key) {
                return Ok(answer);
            }
        }
    }

    // The person can turn away from work that is under way. It is dropped then.
    pub async fn wait<T>(
        &mut self,
        title: &str,
        work: impl Future<Output = T>,
    ) -> io::Result<Answer<T>> {
        let page = Page::new(title, Body::Waiting);
        let mut work = pin!(work);

        loop {
            tokio::select! {
                done = &mut work => return Ok(Answer::Given(done)),
                key = self.next_key(&page) => match key? {
                    None | Some(Key::Interrupt) => return Ok(Answer::Leave),
                    Some(Key::Escape) => return Ok(Answer::Back),
                    Some(
                        Key::Up
                        | Key::Down
                        | Key::Enter
                        | Key::Erase
                        | Key::EraseLine
                        | Key::Letter(_),
                    ) => {}
                },
            }
        }
    }

    // Stays above the menu. The terminal wraps it, so that a long address can be copied whole.
    pub fn say(&mut self, words: &str) -> io::Result<()> {
        self.clear()?;

        let clean = words.chars().filter(|character| !character.is_control() || *character == '\n');
        let lines = clean.collect::<String>().replace('\n', "\r\n");
        write!(self.out, "{lines}\r\n")?;
        self.out.flush()
    }

    // For an agent, which finds the terminal as if there had been no menu.
    pub fn lend(&mut self) -> io::Result<&mut Input> {
        self.clear()?;
        self.pressed.clear();

        Ok(&mut self.input)
    }

    fn clear(&mut self) -> io::Result<()> {
        if !self.has_page {
            return Ok(());
        }
        self.has_page = false;

        self.out.write_all(b"\r\x1b[J\x1b[?25h")?;
        self.out.flush()
    }

    async fn next_key(&mut self, page: &Page) -> io::Result<Option<Key>> {
        loop {
            if let Some(key) = self.pressed.pop_front() {
                return Ok(Some(key));
            }

            let size = *self.input.size.borrow_and_update();
            self.has_page = true;
            self.out.write_all(&page.draw(size))?;
            self.out.flush()?;

            tokio::select! {
                pressed = self.input.keys.recv() => match pressed {
                    Some(pressed) => self.pressed.extend(self.reader.read(&pressed)),
                    None => return Ok(None),
                },
                Ok(()) = self.input.size.changed() => {}
                () = sleep(Self::ESCAPE_ALONE), if self.reader.holds_escape() => {
                    self.reader.drop_escape();
                    self.pressed.push_back(Key::Escape);
                }
            }
        }
    }
}

// However the run ends, the page goes and the cursor comes back.
impl<W: Write> Drop for Console<W> {
    fn drop(&mut self) {
        let _ = self.clear();
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
    use tokio::sync::watch;

    use super::*;
    use crate::menu::list::{Choice, List};
    use crate::terminal::screen::Size;

    fn console() -> (UnboundedSender<Vec<u8>>, Console<Vec<u8>>) {
        let (key_sender, keys) = unbounded_channel();
        let (_, size) = watch::channel(Size {
            rows: 8,
            columns: 40,
        });

        (key_sender, Console::new(Vec::new(), Input { keys, size }))
    }

    fn list() -> List<&'static str> {
        let choices = ["one", "two", "three"].map(|name| Choice::new(name, name));

        List::new("Choose", choices.to_vec()).marking(&"two")
    }

    #[tokio::test]
    async fn arrows_move_from_what_was_chosen_before_and_past_the_ends() {
        let ask = async |pressed: &[u8]| {
            let (keys, mut console) = console();
            keys.send(pressed.to_vec()).unwrap();
            console.ask(list()).await.unwrap()
        };

        assert_eq!(ask(b"\r").await, Answer::Given("two"));
        assert_eq!(ask(b"\x1b[A\r").await, Answer::Given("one"));
        assert_eq!(ask(b"\x1bOB\r").await, Answer::Given("three"));
        assert_eq!(ask(b"\x1b[B\x1b[B\r").await, Answer::Given("one"));
        assert_eq!(ask(b"\x1bOA\x1bOA\r").await, Answer::Given("three"));
        assert_eq!(ask(b"\x03").await, Answer::Leave);
    }

    #[tokio::test]
    async fn an_escape_goes_back_and_an_arrow_that_comes_in_two_parts_does_not() {
        let (keys, mut console) = console();
        keys.send(b"\x1b".to_vec()).unwrap();
        assert_eq!(console.ask(list()).await.unwrap(), Answer::Back);

        keys.send(b"\x1b".to_vec()).unwrap();
        keys.send(b"[A\r".to_vec()).unwrap();
        assert_eq!(console.ask(list()).await.unwrap(), Answer::Given("one"));
    }

    #[tokio::test]
    async fn work_under_way_can_be_left_and_a_closed_terminal_leaves_it() {
        let (keys, mut console) = console();
        keys.send(b"x\x1b[27u".to_vec()).unwrap();
        let turned_away = console.wait("Reading", std::future::pending::<()>()).await.unwrap();
        assert_eq!(turned_away, Answer::Back);

        let done = console.wait("Reading", async { 7 }).await.unwrap();
        assert_eq!(done, Answer::Given(7));

        drop(keys);
        let closed = console.wait("Reading", std::future::pending::<()>()).await.unwrap();
        assert_eq!(closed, Answer::Leave);
    }

    #[tokio::test]
    async fn the_page_goes_and_what_was_said_stays() {
        let (keys, mut console) = console();
        let mut terminal = vt100::Parser::new(8.try_into().unwrap(), 40.try_into().unwrap(), 0);

        console.say("Say yes in your browser").unwrap();
        keys.send(b"\r".to_vec()).unwrap();
        console.ask(list()).await.unwrap();
        terminal.process(&console.out);
        assert!(terminal.screen().hide_cursor());
        console.out.clear();
        console.lend().unwrap();
        terminal.process(&console.out);

        assert_eq!(terminal.screen().contents(), "Say yes in your browser");
        assert_eq!(terminal.screen().cursor_position(), (1, 0));
        assert!(!terminal.screen().hide_cursor());
    }
}
