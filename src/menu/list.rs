use crate::menu::page::{Body, Page, Row, SearchLine};
use crate::menu::question::{Answer, Question};
use crate::terminal::keys::Key;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice<T> {
    value: T,
    row: Row,
}

impl<T> Choice<T> {
    pub fn new(label: &str, value: T) -> Choice<T> {
        Choice {
            value,
            row: Row {
                indent: 0,
                label: label.to_owned(),
                detail: String::new(),
                aside: String::new(),
            },
        }
    }

    pub fn with_indent(mut self, columns: usize) -> Choice<T> {
        self.row.indent = columns;
        self
    }

    pub fn with_detail(mut self, detail: &str) -> Choice<T> {
        detail.clone_into(&mut self.row.detail);
        self
    }

    pub fn with_aside(mut self, aside: &str) -> Choice<T> {
        aside.clone_into(&mut self.row.aside);
        self
    }
}

// What can be chosen, and the choice that Enter would take now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List<T> {
    title: String,
    choices: Vec<Choice<T>>,
    marked: usize,
}

impl<T: Clone + PartialEq> List<T> {
    pub fn new(title: &str, choices: Vec<Choice<T>>) -> List<T> {
        List {
            title: title.to_owned(),
            choices,
            marked: 0,
        }
    }

    // Starts at what was chosen before, as long as it is still there.
    pub fn marking(mut self, value: &T) -> List<T> {
        let position = self.choices.iter().position(|choice| choice.value == *value);
        self.marked = position.unwrap_or(self.marked);
        self
    }

    pub fn marked(&self) -> Option<&T> {
        self.choices.get(self.marked).map(|choice| &choice.value)
    }

    pub fn page_with(&self, search: SearchLine, note: &str) -> Page {
        let rows = self.choices.iter().map(|choice| choice.row.clone()).collect();

        Page::new(
            &self.title,
            Body::Rows {
                rows,
                marked: self.marked,
                search,
                note: note.to_owned(),
            },
        )
    }
}

impl<T: Clone + PartialEq> Question for List<T> {
    type Given = T;

    fn page(&self) -> Page {
        self.page_with(SearchLine::Absent, "")
    }

    // Past either end it goes on from the other one.
    fn press(&mut self, key: Key) -> Option<Answer<T>> {
        let last = self.choices.len().saturating_sub(1);

        match key {
            Key::Interrupt => return Some(Answer::Leave),
            Key::Escape => return Some(Answer::Back),
            Key::Enter => return self.marked().cloned().map(Answer::Given),
            Key::Up => self.marked = self.marked.checked_sub(1).unwrap_or(last),
            Key::Down if self.marked == last => self.marked = 0,
            Key::Down => self.marked += 1,
            Key::Left
            | Key::Right
            | Key::Erase
            | Key::EraseLine
            | Key::Letter(_)
            | Key::Control
            | Key::Other => {}
        }

        None
    }
}
