use crate::menu::page::Page;
use crate::terminal::keys::Key;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<T> {
    Given(T),
    Back,
    Leave,
}

// Something the menu asks. It shows itself as a page, and each key either changes it or answers it.
pub trait Question {
    type Given;

    fn page(&self) -> Page;

    fn press(&mut self, key: Key) -> Option<Answer<Self::Given>>;
}
