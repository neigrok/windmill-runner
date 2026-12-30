use crate::menu::page::{Body, Page, Row};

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

impl<T: PartialEq> List<T> {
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

    // Past either end it goes on from the other one.
    pub fn move_up(&mut self) {
        let last = self.choices.len().saturating_sub(1);
        self.marked = self.marked.checked_sub(1).unwrap_or(last);
    }

    pub fn move_down(&mut self) {
        let is_last = self.marked + 1 >= self.choices.len();
        self.marked = if is_last { 0 } else { self.marked + 1 };
    }

    pub fn page(&self) -> Page {
        let rows = self.choices.iter().map(|choice| choice.row.clone()).collect();

        Page::new(
            &self.title,
            Body::Rows {
                rows,
                marked: self.marked,
            },
        )
    }
}
