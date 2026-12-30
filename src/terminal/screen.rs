use std::collections::HashMap;
use std::time::{Duration, Instant};

use unicode_width::UnicodeWidthChar;

use crate::domain::agent::{AgentState, App, Report};
use crate::terminal::scanner::{Piece, Scanner};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub rows: u16,
    pub columns: u16,
}

// The part of a line that fits, ending in `…` where something is missing.
pub fn cut(line: &str, columns: usize) -> String {
    let characters = || line.chars().filter(|character| !character.is_control());
    let width: usize = characters().filter_map(UnicodeWidthChar::width).sum();
    if width <= columns {
        return characters().collect();
    }

    let mut width = 0;
    let fitting = characters().take_while(|character| {
        width += character.width().unwrap_or(0);
        width < columns
    });
    fitting.chain((columns > 0).then_some('…')).collect()
}

// What became of one read of the agent's output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Passed {
    pub shown: Vec<u8>,
    pub answered: Vec<u8>,
    pub reported: Vec<Report>,
}

// The agent's output on its way to the terminal. It goes through as it is, and only the last row is kept back.
pub struct Screen {
    size: Size,
    is_in_herdr: bool,
    scanner: Scanner,
    line: String,
    is_due: bool,
    takes_pastes: bool,
    is_alternate: bool,
    is_synchronized: bool,
    saved_at: Option<Instant>,
}

impl Screen {
    const FEWEST_ROWS: u16 = 5;
    const PATIENCE: Duration = Duration::from_secs(1);
    const REPORT: &'static [u8] = b"\x1b]7501;";
    const ANSWER: &'static [u8] =
        b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

    pub fn new(size: Size, is_in_herdr: bool) -> Screen {
        Screen {
            size,
            is_in_herdr,
            scanner: Scanner::default(),
            line: String::new(),
            is_due: false,
            takes_pastes: false,
            is_alternate: false,
            is_synchronized: false,
            saved_at: None,
        }
    }

    // The size the agent is told: one row less, unless there are too few.
    pub fn inner(&self) -> Size {
        Size {
            rows: if self.has_line() {
                self.size.rows - 1
            } else {
                self.size.rows
            },
            columns: self.size.columns,
        }
    }

    // A letter in the last column would leave the cursor hanging over the edge.
    pub fn line_columns(&self) -> usize {
        usize::from(self.size.columns).saturating_sub(1)
    }

    pub fn is_due(&self) -> bool {
        self.is_due && self.has_line()
    }

    // What to type for the agent to take the text as one piece.
    pub fn paste(&self, text: &str) -> Vec<u8> {
        let clean = text.trim().chars().filter(|character| {
            !character.is_control() || *character == '\n' || *character == '\t'
        });
        if self.takes_pastes {
            let clean: String = clean.collect();
            return format!("\x1b[200~{clean}\x1b[201~").into_bytes();
        }

        // Without pastes, each line end would send what came before it.
        let one_line: String =
            clean.map(|character| if character == '\n' { ' ' } else { character }).collect();
        one_line.into_bytes()
    }

    // The new line leaves the last row free wherever the cursor stood.
    pub fn enter(&mut self) -> Vec<u8> {
        self.is_due = true;
        if !self.has_line() {
            return Vec::new();
        }

        [b"\n\x1b[1A".to_vec(), self.margins()].concat()
    }

    pub fn resize(&mut self, size: Size) -> Vec<u8> {
        // A window that grew would keep the old line in its middle.
        let wiped = match size.rows > self.size.rows && self.has_line() {
            true => format!("\x1b7\x1b[{};1H\x1b[2K\x1b8", self.size.rows).into_bytes(),
            false => Vec::new(),
        };
        self.size = size;
        self.is_due = true;

        [wiped, self.margins()].concat()
    }

    pub fn set_line(&mut self, line: String) {
        if line != self.line {
            self.line = line;
            self.is_due = true;
        }
    }

    pub fn pass(&mut self, output: &[u8]) -> Passed {
        let mut passed = Passed::default();
        for piece in self.scanner.scan(output) {
            match piece {
                Piece::Text(text) => passed.shown.extend(text),
                Piece::Sequence(sequence) => self.pass_sequence(sequence, &mut passed),
            }
        }

        passed
    }

    // The status line, when it changed or was wiped and nothing of the agent's would be broken by it.
    pub fn draw(&mut self, now: Instant) -> Vec<u8> {
        // Drawing uses the terminal's one saved cursor, so it stays off while the agent uses it.
        let is_saved = self.saved_at.is_some_and(|at| now.duration_since(at) < Self::PATIENCE);
        let is_free = self.scanner.is_between() && !self.is_synchronized && !is_saved;
        if !self.is_due || !is_free || !self.has_line() {
            return Vec::new();
        }
        self.is_due = false;

        let fitting = cut(&self.line, self.line_columns());
        format!(
            "\x1b7\x1b[?6l\x1b[{};1H\x1b(B\x1b[0;38;5;252;48;5;236m{fitting}\x1b[K\x1b[0m\x1b8",
            self.size.rows
        )
        .into_bytes()
    }

    // Gives the whole terminal back, also after an agent that ended without cleaning up.
    pub fn leave(&mut self) -> Vec<u8> {
        let mut left =
            b"\x1b[?2026l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?1004l\x1b[?2004l"
                .to_vec();
        if self.is_alternate {
            left.extend(b"\x1b[?1049l");
        }
        if self.is_in_herdr {
            left.extend(b"\x1b]7501;state=clear\x1b\\");
        }
        left.extend(
            format!(
                "\x1b7\x1b[r\x1b[{};1H\x1b[0m\x1b[2K\x1b8\x1b[?25h",
                self.size.rows
            )
            .bytes(),
        );

        left
    }

    fn has_line(&self) -> bool {
        self.size.rows >= Self::FEWEST_ROWS
    }

    // Setting them moves the cursor, so it is put back.
    fn margins(&self) -> Vec<u8> {
        format!("\x1b7\x1b[1;{}r\x1b8", self.inner().rows).into_bytes()
    }

    fn pass_sequence(&mut self, sequence: Vec<u8>, passed: &mut Passed) {
        if let Some(report) = sequence.strip_prefix(Self::REPORT) {
            let is_question = report.starts_with(b"?");
            if is_question && !self.is_in_herdr {
                passed.answered.extend(Self::ANSWER);
                return;
            }
            passed.reported.extend(Self::read_report(report));
            passed.shown.extend(sequence);
            return;
        }

        match sequence.as_slice() {
            b"\x1b7" | b"\x1b[s" => self.saved_at = Some(Instant::now()),
            b"\x1b8" | b"\x1b[u" => self.saved_at = None,
            // A reset, whole or soft, also drops the margins.
            b"\x1bc" | b"\x1b[!p" => {
                self.is_due = true;
                passed.shown.extend(sequence);
                passed.shown.extend(self.margins());
                return;
            }
            _ => {}
        }

        let Some((last, parameters)) =
            sequence.strip_prefix(b"\x1b[").and_then(|control| control.split_last())
        else {
            passed.shown.extend(sequence);
            return;
        };
        let parameters = String::from_utf8_lossy(parameters).into_owned();
        let numbers: Option<Vec<u16>> = parameters
            .split(';')
            .map(|number| {
                if number.is_empty() {
                    Some(0)
                } else {
                    number.parse().ok()
                }
            })
            .collect();
        let rows = self.inner().rows;

        match (last, numbers.as_deref()) {
            // The agent's margins, never lower than its own last row.
            (b'r', Some(numbers)) => {
                let top = numbers.first().copied().unwrap_or(0).max(1);
                let bottom = match numbers.get(1).copied().unwrap_or(0) {
                    0 => rows,
                    bottom => bottom.min(rows),
                };
                passed.shown.extend(format!("\x1b[{top};{bottom}r").bytes());
                return;
            }
            // A row far below the last one means the last one.
            (b'H' | b'f' | b'd', Some([row, rest @ ..])) if *row > rows => {
                let rest: String = rest.iter().map(|number| format!(";{number}")).collect();
                passed.shown.extend(format!("\x1b[{rows}{rest}{}", char::from(*last)).bytes());
                return;
            }
            (b'J', Some(_)) => self.is_due = true,
            (b'h' | b'l', None) => {
                let is_on = *last == b'h';
                for mode in parameters.trim_start_matches('?').split(';') {
                    match mode {
                        "47" | "1047" | "1049" => {
                            self.is_alternate = is_on;
                            self.is_due = true;
                        }
                        "2004" => self.takes_pastes = is_on,
                        "2026" => self.is_synchronized = is_on,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        passed.shown.extend(sequence);
    }

    // `state=idle:app=opencode`. One with an `id` speaks of a single conversation, not of the agent.
    fn read_report(report: &[u8]) -> Option<Report> {
        let report = String::from_utf8_lossy(report);
        let fields: HashMap<&str, &str> = report
            .trim_end_matches(['\x07', '\x1b', '\\'])
            .split(':')
            .filter_map(|field| field.split_once('='))
            .collect();
        if fields.contains_key("id") {
            return None;
        }

        let state = match *fields.get("state")? {
            "idle" | "done" => AgentState::Ready,
            "working" => AgentState::Working,
            "blocked" | "error" => AgentState::Blocked,
            "clear" => AgentState::Unheard,
            _ => return None,
        };
        let app = fields.get("app").map_or(App::Other, |name| App::new(name));

        Some(Report { app, state })
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZero;

    use super::*;

    const SIZE: Size = Size {
        rows: 6,
        columns: 20,
    };

    // A real terminal's view of what the agent sent and the line under it.
    fn view(output: &[u8]) -> (Vec<String>, (u16, u16)) {
        let mut screen = Screen::new(SIZE, false);
        let [rows, columns] = [SIZE.rows, SIZE.columns].map(|count| NonZero::new(count).unwrap());
        let mut terminal = vt100::Parser::new(rows, columns, 0);
        screen.set_line("● status".to_owned());
        terminal.process(&screen.enter());
        for byte in output {
            terminal.process(&screen.pass(&[*byte]).shown);
            terminal.process(&screen.draw(Instant::now()));
        }

        let rows = terminal.screen().rows(0, SIZE.columns).collect();
        (rows, terminal.screen().cursor_position())
    }

    #[test]
    fn a_line_is_cut_by_the_room_its_letters_take() {
        assert_eq!(cut("Большая задача", 14), "Большая задача");
        assert_eq!(cut("Большая задача", 9), "Большая …");
        assert_eq!(cut("計画計画", 6), "計画…");
        assert_eq!(cut("red \x1b[31mtask", 20), "red [31mtask");
    }

    #[test]
    fn long_output_scrolls_above_the_status_line() {
        let (rows, cursor) = view(b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7");

        assert_eq!(rows, ["3", "4", "5", "6", "7", "● status"]);
        assert_eq!(cursor, (4, 1));
    }

    #[test]
    fn an_agent_that_draws_the_whole_screen_cannot_reach_the_status_line() {
        let (rows, cursor) = view(b"\x1b[?1049h\x1b[2J\x1b[r\x1b[999;1Hlast\x1b[1;1Hfirst");

        assert_eq!(rows, ["first", "", "", "", "last", "● status"]);
        assert_eq!(cursor, (0, 5));
    }

    #[test]
    fn the_agents_saved_cursor_and_colours_survive_the_status_line() {
        let (rows, cursor) = view(b"\x1b[31mab\x1b7\x1b[4;1Hcd\x1b[2J\x1b8e");

        assert_eq!(rows, ["  e", "", "", "", "", "● status"]);
        assert_eq!(cursor, (0, 3));
    }

    #[test]
    fn a_reset_leaves_the_last_row_to_the_status_line() {
        let (rows, _) = view(b"\x1bc1\r\n2\r\n3\r\n4\r\n5\r\n6");

        assert_eq!(rows, ["2", "3", "4", "5", "6", "● status"]);
    }

    #[test]
    fn a_window_that_grew_shows_the_status_line_once() {
        let mut screen = Screen::new(SIZE, false);
        let mut terminal = vt100::Parser::new(6.try_into().unwrap(), 20.try_into().unwrap(), 0);
        screen.set_line("● status".to_owned());
        terminal.process(&screen.enter());
        terminal.process(&screen.draw(Instant::now()));

        terminal.screen_mut().set_size(8.try_into().unwrap(), 20.try_into().unwrap());
        terminal.process(&screen.resize(Size { rows: 8, ..SIZE }));
        terminal.process(&screen.draw(Instant::now()));

        let rows: Vec<String> = terminal.screen().rows(0, 20).collect();
        assert_eq!(rows, ["", "", "", "", "", "", "", "● status"]);
    }

    #[test]
    fn reports_are_read_and_passed_on() {
        let sent = b"\x1b]7501;state=working:app=claude-code\x1b\\\x1b]7501;state=idle:id=ses_1\x1b\\\
            \x1b]7501;state=idle:app=opencode\x07\x1b]7501;state=blocked:app=agent\x07\x1b]7501;state=clear\x07";
        let report = |app: App, state: AgentState| Report { app, state };

        let passed = Screen::new(SIZE, false).pass(sent);

        let expected = Passed {
            shown: sent.to_vec(),
            answered: vec![],
            reported: vec![
                report(App::ClaudeCode, AgentState::Working),
                report(App::OpenCode, AgentState::Ready),
                report(App::Other, AgentState::Blocked),
                report(App::Other, AgentState::Unheard),
            ],
        };
        assert_eq!(passed, expected);
    }

    #[test]
    fn the_question_goes_to_herdr_and_is_answered_where_there_is_none() {
        let question = b"\x1b]7501;?\x1b\\";

        let in_herdr = Screen::new(SIZE, true).pass(question);
        let elsewhere = Screen::new(SIZE, false).pass(question);

        assert_eq!(
            (in_herdr.shown, in_herdr.answered),
            (question.to_vec(), vec![])
        );
        assert_eq!(
            (elsewhere.shown, elsewhere.answered),
            (vec![], Screen::ANSWER.to_vec())
        );
    }
}
