use std::convert::Infallible;

use crate::menu::page::{Body, Page};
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

// Asks for nothing while work is under way. The person can only turn away from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patience {
    title: String,
}

impl Patience {
    pub fn new(title: &str) -> Patience {
        Patience {
            title: title.to_owned(),
        }
    }
}

impl Question for Patience {
    type Given = Infallible;

    fn page(&self) -> Page {
        Page::new(&self.title, Body::Waiting)
    }

    fn press(&mut self, key: Key) -> Option<Answer<Infallible>> {
        match key {
            Key::Interrupt => Some(Answer::Leave),
            Key::Escape => Some(Answer::Back),
            Key::Up
            | Key::Down
            | Key::Left
            | Key::Right
            | Key::Enter
            | Key::Erase
            | Key::EraseLine
            | Key::Letter(_)
            | Key::Control
            | Key::Other => None,
        }
    }
}
