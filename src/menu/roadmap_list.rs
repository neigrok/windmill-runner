use crate::domain::roadmap::TreeId;
use crate::menu::list::{Choice, List};
use crate::menu::page::{Page, SearchLine};
use crate::menu::question::{Answer, Question};
use crate::roadmaps::RoadmapEntry;
use crate::terminal::keys::Key;

// Asks for a roadmap. `/` searches the titles, and finds one that the list leaves out by its id or address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoadmapList {
    all: List<TreeId>,
    search: Option<Search>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Search {
    text: String,
    found: List<TreeId>,
}

impl Search {
    const HINT: &'static str = "part of a title, an id or an address";

    fn new(text: String, all: &List<TreeId>) -> Search {
        let Some(tree) = TreeId::find_in(&text) else {
            let found = all.narrowed(&text);
            return Search { text, found };
        };

        let unlisted = Choice::new(&format!("Open {}", tree.as_str()), tree.clone());
        let named = all.find(&tree).cloned().unwrap_or(unlisted);
        let found = all.narrowed_to(named);
        Search { text, found }
    }
}

impl RoadmapList {
    const SEARCH: Key = Key::Letter('/');

    pub fn new(roadmaps: Vec<RoadmapEntry>, chosen_before: Option<&TreeId>) -> RoadmapList {
        let title = match roadmaps.is_empty() {
            true => "You have no roadmaps yet",
            false => "Choose a roadmap",
        };
        let choices = roadmaps.into_iter().map(|roadmap| {
            let detail = format!("{} of {} done", roadmap.done, roadmap.total);
            Choice::new(&roadmap.title, roadmap.id).with_detail(&detail)
        });

        let mut all = List::new(title, choices.collect());
        if let Some(tree) = chosen_before {
            all = all.marking(tree);
        }
        RoadmapList { all, search: None }
    }
}

impl Question for RoadmapList {
    type Given = TreeId;

    fn page(&self) -> Page {
        match &self.search {
            Some(search) => search.found.page_with(SearchLine::Open {
                text: search.text.clone(),
                hint: Search::HINT,
            }),
            None => self.all.page_with(SearchLine::Offered),
        }
    }

    fn press(&mut self, key: Key) -> Option<Answer<TreeId>> {
        let Some(search) = &mut self.search else {
            if key != Self::SEARCH {
                return self.all.press(key);
            }
            self.search = Some(Search::new(String::new(), &self.all));
            return None;
        };

        let mut text = search.text.clone();
        match key {
            Key::Interrupt | Key::Enter | Key::Up | Key::Down => return search.found.press(key),
            Key::Escape => {
                self.search = None;
                return None;
            }
            Key::Letter(letter) => text.push(letter),
            Key::Erase => {
                text.pop();
            }
            Key::EraseLine => text.clear(),
        }

        self.search = Some(Search::new(text, &self.all));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::keys::KeyReader;
    use crate::terminal::screen::Size;

    fn roadmaps() -> RoadmapList {
        let entries = [
            ("t_0000000000000001", "Original roadmap"),
            ("t_0000000000000002", "Дорожная карта БОЛЬШОЙ задачи"),
            ("t_0000000000000003", "Small roadmap"),
            ("t_0000000000000004", "Road to the big task"),
        ];
        let entries = entries.map(|(id, title)| RoadmapEntry {
            id: TreeId::new(id).unwrap(),
            title: title.to_owned(),
            done: 1,
            total: 10,
        });

        let chosen_before = TreeId::new("t_0000000000000003").unwrap();
        RoadmapList::new(entries.to_vec(), Some(&chosen_before))
    }

    fn press(roadmaps: &mut RoadmapList, keys: &str) -> Vec<Answer<TreeId>> {
        let keys = KeyReader::default().read(keys.as_bytes());

        keys.into_iter().filter_map(|key| roadmaps.press(key)).collect()
    }

    fn view(roadmaps: &RoadmapList) -> Vec<String> {
        let size = Size {
            rows: 8,
            columns: 60,
        };
        let mut terminal = vt100::Parser::new(8.try_into().unwrap(), 60.try_into().unwrap(), 0);
        terminal.process(&roadmaps.page().draw(size));

        let contents = terminal.screen().contents();
        contents.lines().map(|line| line.trim_end().to_owned()).collect()
    }

    fn given(id: &str) -> Vec<Answer<TreeId>> {
        vec![Answer::Given(TreeId::new(id).unwrap())]
    }

    #[test]
    fn a_search_narrows_with_each_letter_and_escape_shows_the_whole_list_again() {
        let mut roadmaps = roadmaps();
        let whole_list = view(&roadmaps);
        assert_eq!(
            whole_list,
            [
                "Choose a roadmap",
                "  Original roadmap  1 of 10 done",
                "  Дорожная карта БОЛЬШОЙ задачи  1 of 10 done",
                "❯ Small roadmap  1 of 10 done",
                "  Road to the big task  1 of 10 done",
                "/ search · ↑↓ move · Enter choose · Esc back · Ctrl-C leave",
            ]
        );

        press(&mut roadmaps, "/");
        assert_eq!(
            view(&roadmaps),
            [
                "/ part of a title, an id or an address",
                "  Original roadmap  1 of 10 done",
                "  Дорожная карта БОЛЬШОЙ задачи  1 of 10 done",
                "❯ Small roadmap  1 of 10 done",
                "  Road to the big task  1 of 10 done",
                "↑↓ move · Enter choose · Esc whole list · Ctrl-C leave",
            ]
        );

        press(&mut roadmaps, "ROAD");
        assert_eq!(
            view(&roadmaps)[..4],
            [
                "/ROAD",
                "❯ Original roadmap  1 of 10 done",
                "  Small roadmap  1 of 10 done",
                "  Road to the big task  1 of 10 done",
            ]
        );

        press(&mut roadmaps, "m");
        assert_eq!(
            view(&roadmaps)[..3],
            [
                "/ROADm",
                "❯ Original roadmap  1 of 10 done",
                "  Small roadmap  1 of 10 done",
            ]
        );

        press(&mut roadmaps, "\x1b[27u");
        assert_eq!(view(&roadmaps), whole_list);
    }

    #[test]
    fn the_arrows_move_among_what_is_left_and_enter_chooses_it() {
        assert_eq!(
            press(&mut roadmaps(), "/road\x1b[B\r"),
            given("t_0000000000000003")
        );
        assert_eq!(
            press(&mut roadmaps(), "/road\x1b[A\r"),
            given("t_0000000000000004")
        );
        assert_eq!(
            press(&mut roadmaps(), "/roadx\x7f to\r"),
            given("t_0000000000000004")
        );
    }

    #[test]
    fn a_cyrillic_title_is_found_by_lower_case_letters() {
        let mut roadmaps = roadmaps();
        press(&mut roadmaps, "/большой");

        assert_eq!(
            view(&roadmaps),
            [
                "/большой",
                "❯ Дорожная карта БОЛЬШОЙ задачи  1 of 10 done",
                "↑↓ move · Enter choose · Esc whole list · Ctrl-C leave",
            ]
        );
        assert_eq!(press(&mut roadmaps, "\r"), given("t_0000000000000002"));
    }

    #[test]
    fn a_search_that_finds_nothing_says_so_and_goes_on() {
        let mut roadmaps = roadmaps();

        assert_eq!(press(&mut roadmaps, "/big trip\r\x1b[B\r"), []);
        assert_eq!(
            view(&roadmaps),
            [
                "/big trip",
                "  Nothing matches",
                "↑↓ move · Enter choose · Esc whole list · Ctrl-C leave",
            ]
        );
        assert_eq!(
            press(&mut roadmaps, "\x15big\r"),
            given("t_0000000000000004")
        );
    }

    #[test]
    fn a_roadmap_is_named_by_its_id_or_address_also_when_the_list_leaves_it_out() {
        let mut inside_a_node = roadmaps();
        press(&mut inside_a_node, "/t_00000000000000aa");
        assert_eq!(
            view(&inside_a_node)[..2],
            ["/t_00000000000000aa", "❯ Open t_00000000000000aa"]
        );
        assert_eq!(press(&mut inside_a_node, "\r"), given("t_00000000000000aa"));

        let mut listed = roadmaps();
        press(&mut listed, "/https://example.com/#/app/t_0000000000000001");
        assert_eq!(
            view(&listed)[..2],
            [
                "/https://example.com/#/app/t_0000000000000001",
                "❯ Original roadmap  1 of 10 done",
            ]
        );
        assert_eq!(press(&mut listed, "\r"), given("t_0000000000000001"));
    }

    #[test]
    fn a_person_without_roadmaps_can_still_name_one() {
        let mut none = RoadmapList::new(vec![], None);

        assert_eq!(
            view(&none),
            [
                "You have no roadmaps yet",
                "/ search · ↑↓ move · Enter choose · Esc back · Ctrl-C leave",
            ]
        );
        assert_eq!(
            press(&mut none, "\r/t_00000000000000aa\r"),
            given("t_00000000000000aa")
        );
    }
}
