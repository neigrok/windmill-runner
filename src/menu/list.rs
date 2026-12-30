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
                label: label.to_owned(),
                detail: String::new(),
            },
        }
    }

    pub fn with_detail(mut self, detail: &str) -> Choice<T> {
        detail.clone_into(&mut self.row.detail);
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

    pub fn find(&self, value: &T) -> Option<&Choice<T>> {
        self.choices.iter().find(|choice| choice.value == *value)
    }

    // The choices that have the text anywhere in their label, in capitals or not.
    pub fn narrowed(&self, text: &str) -> List<T> {
        let wanted = text.trim().to_lowercase();
        if wanted.is_empty() {
            return self.clone();
        }

        let matching =
            self.choices.iter().filter(|choice| choice.row.label.to_lowercase().contains(&wanted));
        List::new(&self.title, matching.cloned().collect())
    }

    pub fn narrowed_to(&self, choice: Choice<T>) -> List<T> {
        List::new(&self.title, vec![choice])
    }

    pub fn page_with(&self, search: SearchLine) -> Page {
        let rows = self.choices.iter().map(|choice| choice.row.clone()).collect();

        Page::new(
            &self.title,
            Body::Rows {
                rows,
                marked: self.marked,
                search,
            },
        )
    }
}

impl<T: Clone + PartialEq> Question for List<T> {
    type Given = T;

    fn page(&self) -> Page {
        self.page_with(SearchLine::Absent)
    }

    // Past either end it goes on from the other one.
    fn press(&mut self, key: Key) -> Option<Answer<T>> {
        let last = self.choices.len().saturating_sub(1);

        match key {
            Key::Interrupt => return Some(Answer::Leave),
            Key::Escape => return Some(Answer::Back),
            Key::Enter => {
                let marked = self.choices.get(self.marked)?;
                return Some(Answer::Given(marked.value.clone()));
            }
            Key::Up => self.marked = self.marked.checked_sub(1).unwrap_or(last),
            Key::Down if self.marked == last => self.marked = 0,
            Key::Down => self.marked += 1,
            Key::Erase | Key::EraseLine | Key::Letter(_) => {}
        }

        None
    }
}
