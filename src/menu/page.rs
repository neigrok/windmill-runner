use unicode_width::UnicodeWidthStr;

use crate::terminal::screen::{Size, cut};

// One thing to choose, and what is worth knowing of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    // The columns that it stands to the right.
    pub indent: usize,
    pub label: String,
    pub detail: String,
    // More of it, for a window that has the room.
    pub aside: String,
}

// Whether the rows can be searched, and the search that is open now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchLine {
    Absent,
    Offered,
    // The hint says what can be typed, as long as nothing is.
    Open { text: String, hint: &'static str },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    // Something is under way, and there is nothing to choose.
    Waiting,
    Rows {
        rows: Vec<Row>,
        marked: usize,
        search: SearchLine,
        // What is worth knowing of the rows as a whole.
        note: String,
    },
    Typed(String),
}

// What the menu shows at one moment. It is drawn under what the terminal already holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    title: String,
    body: Body,
}

impl Page {
    const MARK: &'static str = "❯ ";
    const NO_MARK: &'static str = "  ";
    const SEARCH_MARK: &'static str = "/";
    // Less than this of an aside says nothing.
    const LEAST_ASIDE: usize = 10;

    pub fn new(title: &str, body: Body) -> Page {
        Page {
            title: title.to_owned(),
            body,
        }
    }

    // The cursor ends where it began, so that the next page covers this one, also in a window that changed.
    pub fn draw(&self, size: Size) -> Vec<u8> {
        let lines = self.lines(size);
        let back = match lines.len() {
            0 | 1 => String::new(),
            count => format!("\x1b[{}A", count - 1),
        };

        // A line that the terminal finds wider than it is here must not go on in a second row.
        let drawn = lines.join("\r\n");
        format!("\x1b[?25l\x1b[?7l\r\x1b[J{drawn}\r{back}\x1b[?7h").into_bytes()
    }

    // In a low window the first line and the keys make room for what there is to choose.
    fn lines(&self, size: Size) -> Vec<String> {
        let height = usize::from(size.rows);
        let columns = usize::from(size.columns);
        let room = height.saturating_sub(2).max(1);

        let (position, body) = match &self.body {
            Body::Waiting => (String::new(), vec![]),
            Body::Typed(text) => {
                let line = Self::typed_line(Self::MARK, text, "", columns);
                (String::new(), vec![line])
            }
            Body::Rows {
                rows,
                search: SearchLine::Open { .. },
                note,
                ..
            } if rows.is_empty() => {
                let nothing = match note.is_empty() {
                    true => cut("  Nothing matches", columns),
                    false => cut("  Nothing matches so far", columns),
                };
                (String::new(), vec![format!("\x1b[2m{nothing}\x1b[0m")])
            }
            Body::Rows { rows, marked, .. } => {
                let shown = rows.len().min(room);
                let first = marked.saturating_sub(shown / 2).min(rows.len() - shown);
                let position = match shown < rows.len() {
                    true => format!(" · {} of {}", marked + 1, rows.len()),
                    false => String::new(),
                };
                let numbered = rows.iter().enumerate().skip(first).take(shown);
                let lines = numbered.map(|(at, row)| Self::row_line(row, at == *marked, columns));
                (position, lines.collect())
            }
        };

        let mut lines = Vec::new();
        if body.len() < height {
            let first = self.first_line(columns.saturating_sub(position.width()));
            lines.push(format!("{first}\x1b[2m{position}\x1b[0m"));
        }
        lines.extend(body);
        if lines.len() < height {
            lines.push(format!("\x1b[2m{}\x1b[0m", cut(&self.keys(), columns)));
        }
        lines
    }

    // An open search takes the title's place, so that the rows stay where they are.
    fn first_line(&self, columns: usize) -> String {
        match &self.body {
            Body::Rows {
                search: SearchLine::Open { text, hint },
                ..
            } => Self::typed_line(Self::SEARCH_MARK, text, hint, columns),
            Body::Waiting | Body::Rows { .. } | Body::Typed(_) => {
                format!("\x1b[1m{}\x1b[0m", cut(&self.title, columns))
            }
        }
    }

    // The note comes before the keys, so that a narrow window keeps it.
    fn keys(&self) -> String {
        let (note, keys) = match &self.body {
            Body::Waiting => ("", "Esc back · Ctrl-C leave"),
            Body::Typed(_) => ("", "Enter go on · Esc back · Ctrl-C leave"),
            Body::Rows { search, note, .. } => {
                let keys = match search {
                    SearchLine::Absent => "↑↓ move · Enter choose · Esc back · Ctrl-C leave",
                    SearchLine::Offered => {
                        "/ search · ↑↓ move · ←→ open · Enter choose · r reload · Esc back · Ctrl-C leave"
                    }
                    SearchLine::Open { .. } => {
                        "↑↓ move · Enter choose · Esc whole list · Ctrl-C leave"
                    }
                };
                (note.as_str(), keys)
            }
        };

        match note.is_empty() {
            true => keys.to_owned(),
            false => format!("{note} · {keys}"),
        }
    }

    // A long label makes room for the detail, down to a third of the line, and for the aside, down to half of it.
    fn row_line(row: &Row, is_marked: bool, columns: usize) -> String {
        let room = columns.saturating_sub(Self::MARK.width());
        let indent = " ".repeat(row.indent.min(room / 4));
        let room = room - indent.len();

        let detail = match row.detail.is_empty() {
            true => String::new(),
            false => format!("  {}", row.detail),
        };
        let beside_detail = room.saturating_sub(detail.width());
        let aside_room = beside_detail.saturating_sub(row.label.width().min(room / 2));
        let aside = match row.aside.is_empty() || aside_room < Self::LEAST_ASIDE {
            true => String::new(),
            false => cut(&format!(" · {}", row.aside), aside_room),
        };

        let label_room = beside_detail.saturating_sub(aside.width()).max(room / 3);
        let label = cut(&row.label, label_room);
        let detail = cut(&detail, room.saturating_sub(label.width()));
        let beside = format!("{detail}{aside}");

        match is_marked {
            true => format!(
                "\x1b[1;36m{}{indent}{label}\x1b[0;2m{beside}\x1b[0m",
                Self::MARK
            ),
            false => format!("{}{indent}{label}\x1b[2m{beside}\x1b[0m", Self::NO_MARK),
        }
    }

    // The end of a long text is what the person is typing. The hint stands behind the cursor until they do.
    fn typed_line(mark: &str, text: &str, hint: &str, columns: usize) -> String {
        let room = columns.saturating_sub(mark.width() + 1);
        let from_the_end: String = text.chars().rev().collect();
        let end: String = cut(&from_the_end, room).chars().rev().collect();
        let hint = match text.is_empty() {
            true => cut(hint, room),
            false => String::new(),
        };

        format!("\x1b[1;36m{mark}\x1b[0m{end}\x1b[7m \x1b[0;2m{hint}\x1b[0m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A real terminal's view of the pages, drawn one after another under a line that was there before.
    fn view(pages: &[Page], size: Size) -> Vec<String> {
        let mut terminal = vt100::Parser::new(
            size.rows.try_into().unwrap(),
            size.columns.try_into().unwrap(),
            0,
        );
        terminal.process(b"$ windmill-runner\r\n");
        for page in pages {
            terminal.process(&page.draw(size));
        }

        terminal.screen().rows(0, size.columns).collect()
    }

    fn searched_roadmaps(marked: usize, search: SearchLine) -> Page {
        let rows = [
            ("Original roadmap", "4 of 12 done"),
            ("Дорожная карта большой задачи", "0 of 3 done"),
            ("Small roadmap", "1 of 1 done"),
            ("Smaller roadmap", "0 of 2 done"),
            ("Roadmap without a detail", ""),
        ];
        let rows = rows.map(|(label, detail)| Row {
            indent: 0,
            label: label.to_owned(),
            detail: detail.to_owned(),
            aside: String::new(),
        });

        Page::new(
            "Choose a roadmap",
            Body::Rows {
                rows: rows.to_vec(),
                marked,
                search,
                note: String::new(),
            },
        )
    }

    fn roadmaps(marked: usize) -> Page {
        searched_roadmaps(marked, SearchLine::Absent)
    }

    #[test]
    fn a_page_is_drawn_under_what_was_there_and_covers_the_page_before_it() {
        let size = Size {
            rows: 9,
            columns: 60,
        };
        let waiting = Page::new("Reading your roadmaps", Body::Waiting);

        assert_eq!(
            view(&[roadmaps(0), roadmaps(1)], size),
            [
                "$ windmill-runner",
                "Choose a roadmap",
                "  Original roadmap  4 of 12 done",
                "❯ Дорожная карта большой задачи  0 of 3 done",
                "  Small roadmap  1 of 1 done",
                "  Smaller roadmap  0 of 2 done",
                "  Roadmap without a detail",
                "↑↓ move · Enter choose · Esc back · Ctrl-C leave",
                "",
            ]
        );
        assert_eq!(
            view(&[roadmaps(0), waiting], size)[..4],
            [
                "$ windmill-runner",
                "Reading your roadmaps",
                "Esc back · Ctrl-C leave",
                "",
            ]
        );
    }

    #[test]
    fn a_small_window_scrolls_to_the_marked_row_and_cuts_long_titles() {
        let size = Size {
            rows: 5,
            columns: 28,
        };

        assert_eq!(
            view(&[roadmaps(0), roadmaps(1)], size),
            [
                "Choose a roadmap · 2 of 5",
                "  Original ro…  4 of 12 done",
                "❯ Дорожная кар…  0 of 3 done",
                "  Small roadmap  1 of 1 done",
                "↑↓ move · Enter choose · Es…",
            ]
        );
        assert_eq!(
            view(&[roadmaps(1), roadmaps(4)], size),
            [
                "Choose a roadmap · 5 of 5",
                "  Small roadmap  1 of 1 done",
                "  Smaller road…  0 of 2 done",
                "❯ Roadmap without a detail",
                "↑↓ move · Enter choose · Es…",
            ]
        );
    }

    #[test]
    fn the_lowest_window_shows_the_marked_row_alone() {
        let size = Size {
            rows: 1,
            columns: 40,
        };

        assert_eq!(
            view(&[roadmaps(0), roadmaps(2)], size),
            ["❯ Small roadmap  1 of 1 done"]
        );
    }

    #[test]
    fn an_open_search_takes_the_titles_place_and_shows_the_end_that_is_being_typed() {
        let size = Size {
            rows: 5,
            columns: 28,
        };
        let searched = |text: &str| {
            let search = SearchLine::Open {
                text: text.to_owned(),
                hint: "part of a title or an address",
            };
            searched_roadmaps(1, search)
        };

        assert_eq!(
            view(&[roadmaps(1), searched("")], size),
            [
                "/ part of a title … · 2 of 5",
                "  Original ro…  4 of 12 done",
                "❯ Дорожная кар…  0 of 3 done",
                "  Small roadmap  1 of 1 done",
                "↑↓ move · Enter choose · Es…",
            ]
        );
        assert_eq!(
            view(&[searched(""), searched("a big task of mine")], size)[0],
            "/…big task of mine  · 2 of 5"
        );
    }

    #[test]
    fn a_long_command_shows_the_end_that_is_being_typed() {
        let size = Size {
            rows: 4,
            columns: 20,
        };
        let typed = Body::Typed("claude --model opus".to_owned());

        assert_eq!(
            view(&[Page::new("Type a command", typed)], size),
            [
                "$ windmill-runner",
                "Type a command",
                "❯ …ude --model opus ",
                "Enter go on · Esc b…",
            ]
        );
    }
}
