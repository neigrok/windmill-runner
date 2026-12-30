use std::collections::BTreeSet;

use crate::domain::catalogue::{
    Branch, BranchId, Catalogue, Content, Position, Reading, RoadmapEntry,
};
use crate::domain::roadmap::TreeId;
use crate::menu::list::{Choice, List};
use crate::menu::page::{Page, SearchLine};
use crate::menu::question::{Answer, Question};
use crate::terminal::keys::Key;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    Roadmap(TreeId),
    // The list is to be read again.
    Reload,
}

// Asks for a roadmap in a tree of folders, roadmaps, and the roadmaps inside their nodes. `/` searches all of them,
// and takes the id or the address of one that is not there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoadmapTree {
    catalogue: Catalogue,
    open: BTreeSet<BranchId>,
    marked: Option<BranchId>,
    // The tree opens at this one wherever it is found, until the person moves.
    sought: Option<BranchId>,
    search: Option<Search>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Search {
    text: String,
    marked_before: Option<BranchId>,
}

impl Search {
    fn type_in(&mut self, key: Key) {
        match key {
            Key::Letter(letter) => self.text.push(letter),
            Key::Erase => {
                self.text.pop();
            }
            Key::EraseLine => self.text.clear(),
            Key::Up
            | Key::Down
            | Key::Left
            | Key::Right
            | Key::Enter
            | Key::Escape
            | Key::Interrupt
            | Key::Control
            | Key::Other => {}
        }
    }
}

impl RoadmapTree {
    const SEARCH: Key = Key::Letter('/');
    const RELOAD: Key = Key::Letter('r');
    const HINT: &'static str = "part of a title, an id or an address";

    pub fn new(chosen_before: Option<TreeId>) -> RoadmapTree {
        RoadmapTree {
            catalogue: Catalogue::default(),
            open: BTreeSet::new(),
            marked: None,
            sought: chosen_before.map(BranchId::Roadmap),
            search: None,
        }
    }

    pub fn list(&mut self, roadmaps: Vec<RoadmapEntry>) {
        self.sought = self.sought.take().or_else(|| self.marked.clone());
        self.catalogue.list(roadmaps);
        self.settle();
    }

    pub fn claim(&mut self) -> Option<TreeId> {
        self.catalogue.claim()
    }

    pub fn fill(&mut self, tree: &TreeId, inside: Result<Vec<RoadmapEntry>, String>) {
        self.catalogue.fill(tree, inside);
        self.settle();
    }

    // The mark stays on its roadmap while others come in around it, so that Enter takes the one the person saw.
    fn settle(&mut self) {
        let positions = self.catalogue.walk();
        let sought = self.sought.as_ref().filter(|_| self.search.is_none());
        let found = positions.iter().find(|position| Some(position.branch.id()) == sought);
        if let Some(position) = found {
            self.open.extend(position.above.iter().map(|branch| branch.id().clone()));
            self.marked = sought.cloned();

            // Where it was at the last read, it may be no more.
            if position.above.iter().all(|branch| *branch.reading() == Reading::Done) {
                self.sought = None;
            }
        }

        self.marked = self.rows().marked().cloned();
    }

    fn rows(&self) -> List<BranchId> {
        let positions = self.catalogue.walk();
        let title = match positions.is_empty() {
            true => "You have no roadmaps yet",
            false => "Choose a roadmap",
        };

        let list = List::new(title, self.choices(&positions));
        match &self.marked {
            Some(marked) => list.marking(marked),
            None => list,
        }
    }

    fn choices(&self, positions: &[Position]) -> Vec<Choice<BranchId>> {
        let text = self.search.as_ref().map_or("", |search| search.text.trim());
        if text.is_empty() {
            let is_shown = |position: &&Position| {
                position.above.iter().all(|branch| self.open.contains(branch.id()))
            };
            let shown = positions.iter().filter(is_shown);
            return shown.map(|position| self.tree_row(position)).collect();
        }

        if let Some(tree) = TreeId::find_in(text) {
            let unlisted = format!("Open {}", tree.as_str());
            let named = BranchId::Roadmap(tree);
            let listed = positions.iter().find(|position| *position.branch.id() == named);
            return match listed {
                Some(position) => vec![Self::found_row(position)],
                None => vec![Choice::new(&unlisted, named)],
            };
        }

        let wanted = text.to_lowercase();
        let is_found =
            |position: &&Position| position.branch.title().to_lowercase().contains(&wanted);
        positions.iter().filter(is_found).map(Self::found_row).collect()
    }

    fn tree_row(&self, position: &Position) -> Choice<BranchId> {
        let branch = position.branch;
        let sign = match (branch.inside().is_empty(), branch.reading()) {
            (false, _) if self.open.contains(branch.id()) => '▾',
            (false, _) => '▸',
            (true, Reading::Waiting | Reading::UnderWay) => '…',
            (true, Reading::Failed { .. }) => '✗',
            (true, Reading::Done) => ' ',
        };
        let aside = match branch.reading() {
            Reading::Failed { reason } => format!("not read: {reason}"),
            Reading::Waiting | Reading::UnderWay | Reading::Done => String::new(),
        };

        Choice::new(&format!("{sign} {}", branch.title()), branch.id().clone())
            .with_indent(position.above.len() * 2)
            .with_detail(&Self::detail(branch))
            .with_aside(&aside)
    }

    fn found_row(position: &Position) -> Choice<BranchId> {
        let nearest_first = position.above.iter().rev();
        let place: Vec<String> =
            nearest_first.map(|branch| format!("in {}", branch.title())).collect();

        Choice::new(position.branch.title(), position.branch.id().clone())
            .with_detail(&Self::detail(position.branch))
            .with_aside(&place.join(", "))
    }

    fn detail(branch: &Branch) -> String {
        match branch.content() {
            Content::Folder => format!("folder of {}", branch.inside().len()),
            Content::Roadmap { total: 0, .. } => String::new(),
            Content::Roadmap { done, total } => format!("{done} of {total} done"),
        }
    }

    // What the rows may still lack.
    fn note(&self) -> String {
        let mut coming = 0;
        let mut failed = 0;
        for position in self.catalogue.walk() {
            match position.branch.reading() {
                Reading::Waiting | Reading::UnderWay => coming += 1,
                Reading::Failed { .. } => failed += 1,
                Reading::Done => {}
            }
        }

        match (coming, failed) {
            (0, 0) => String::new(),
            (0, _) => format!("✗ {failed} not read"),
            (_, 0) => format!("{coming} still to read"),
            (_, _) => format!("{coming} still to read · ✗ {failed} not read"),
        }
    }

    fn choose(&mut self) -> Option<Answer<Picked>> {
        let marked = self.marked.clone()?;
        let was_searching = self.search.take().is_some();

        match marked {
            BranchId::Roadmap(tree) => {
                self.sought = self.marked.clone();
                Some(Answer::Given(Picked::Roadmap(tree)))
            }
            BranchId::Folder(_) => {
                self.sought = None;
                if was_searching || !self.open.remove(&marked) {
                    self.open.insert(marked);
                }
                None
            }
        }
    }
}

impl Question for RoadmapTree {
    type Given = Picked;

    fn page(&self) -> Page {
        let search = match &self.search {
            Some(search) => SearchLine::Open {
                text: search.text.clone(),
                hint: Self::HINT,
            },
            None => SearchLine::Offered,
        };

        self.rows().page_with(search, &self.note())
    }

    fn press(&mut self, key: Key) -> Option<Answer<Picked>> {
        match (key, &mut self.search) {
            (Key::Interrupt, _) => return Some(Answer::Leave),
            (Key::Escape, None) => return Some(Answer::Back),
            (Key::Escape, Some(search)) => {
                self.marked = search.marked_before.take();
                self.search = None;
            }
            (Key::Enter, _) => return self.choose(),
            (Key::Up | Key::Down, _) => {
                let mut rows = self.rows();
                rows.press(key);
                self.marked = rows.marked().cloned();
                self.sought = None;
            }

            (Key::Right, None) => {
                self.open.extend(self.marked.clone());
                self.sought = None;
            }
            (Key::Left, None) => {
                self.sought = None;
                let marked = self.marked.clone()?;
                let positions = self.catalogue.walk();
                let position = positions.iter().find(|position| *position.branch.id() == marked)?;
                let is_open = self.open.remove(&marked) && !position.branch.inside().is_empty();
                if !is_open && let Some(above) = position.above.last() {
                    self.marked = Some(above.id().clone());
                }
            }
            (Self::SEARCH, None) => {
                self.search = Some(Search {
                    text: String::new(),
                    marked_before: self.marked.clone(),
                });
            }
            (Self::RELOAD, None) => return Some(Answer::Given(Picked::Reload)),
            (Key::Letter(_) | Key::Erase | Key::EraseLine, None) => {}

            (Key::Left | Key::Right, Some(_)) | (Key::Control | Key::Other, _) => {}
            (Key::Letter(_) | Key::Erase | Key::EraseLine, Some(search)) => {
                search.type_in(key);
                self.marked = match search.text.trim().is_empty() {
                    true => search.marked_before.clone(),
                    false => None,
                };
            }
        }

        self.settle();
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalogue::{Folder, FolderId};
    use crate::terminal::keys::KeyReader;
    use crate::terminal::screen::Size;

    fn id(number: u8) -> TreeId {
        TreeId::new(&format!("t_00000000000000{number:02}")).unwrap()
    }

    fn entry(number: u8, title: &str) -> RoadmapEntry {
        RoadmapEntry {
            id: id(number),
            title: title.to_owned(),
            done: 1,
            total: 10,
            folder: None,
        }
    }

    fn in_work(roadmap: RoadmapEntry) -> RoadmapEntry {
        let folder = Folder {
            id: FolderId::new("folder-1"),
            name: "Work".to_owned(),
        };

        RoadmapEntry {
            folder: Some(folder),
            ..roadmap
        }
    }

    fn top() -> Vec<RoadmapEntry> {
        vec![
            in_work(entry(1, "Original roadmap")),
            entry(2, "Дорожная карта БОЛЬШОЙ задачи"),
            in_work(entry(3, "Small roadmap")),
        ]
    }

    fn read_all(roadmaps: &mut RoadmapTree) {
        while let Some(tree) = roadmaps.claim() {
            let inside = match tree {
                _ if tree == id(1) => vec![entry(4, "Big task"), entry(5, "Side task")],
                _ if tree == id(4) => vec![entry(6, "Road to the big task")],
                _ => vec![],
            };
            roadmaps.fill(&tree, Ok(inside));
        }
    }

    fn roadmaps(chosen_before: Option<TreeId>) -> RoadmapTree {
        let mut roadmaps = RoadmapTree::new(chosen_before);
        roadmaps.list(top());
        read_all(&mut roadmaps);

        roadmaps
    }

    fn press(roadmaps: &mut RoadmapTree, keys: &str) -> Vec<Answer<Picked>> {
        let keys = KeyReader::default().read(keys.as_bytes());

        keys.into_iter().filter_map(|key| roadmaps.press(key)).collect()
    }

    fn view_in(roadmaps: &RoadmapTree, size: Size) -> Vec<String> {
        let mut terminal = vt100::Parser::new(
            size.rows.try_into().unwrap(),
            size.columns.try_into().unwrap(),
            0,
        );
        terminal.process(&roadmaps.page().draw(size));

        let contents = terminal.screen().contents();
        contents.lines().map(|line| line.trim_end().to_owned()).collect()
    }

    fn view(roadmaps: &RoadmapTree) -> Vec<String> {
        let size = Size {
            rows: 10,
            columns: 90,
        };

        view_in(roadmaps, size)
    }

    fn given(number: u8) -> Vec<Answer<Picked>> {
        vec![Answer::Given(Picked::Roadmap(id(number)))]
    }

    #[test]
    fn arrows_open_and_close_the_branches() {
        let mut roadmaps = roadmaps(None);
        let closed = view(&roadmaps);
        assert_eq!(
            closed,
            [
                "Choose a roadmap",
                "❯ ▸ Work  folder of 2",
                "    Дорожная карта БОЛЬШОЙ задачи  1 of 10 done",
                "/ search · ↑↓ move · ←→ open · Enter choose · r reload · Esc back · Ctrl-C leave",
            ]
        );

        assert_eq!(press(&mut roadmaps, "\x1b[C\x1b[B\x1b[C\x1b[B"), []);
        assert_eq!(
            view(&roadmaps),
            [
                "Choose a roadmap",
                "  ▾ Work  folder of 2",
                "    ▾ Original roadmap  1 of 10 done",
                "❯     ▸ Big task  1 of 10 done",
                "        Side task  1 of 10 done",
                "      Small roadmap  1 of 10 done",
                "    Дорожная карта БОЛЬШОЙ задачи  1 of 10 done",
                "/ search · ↑↓ move · ←→ open · Enter choose · r reload · Esc back · Ctrl-C leave",
            ]
        );

        // Up to the roadmap, which closes, then up to its folder, which closes too.
        assert_eq!(press(&mut roadmaps, "\x1b[D\x1b[D\x1b[D\x1b[D"), []);
        assert_eq!(view(&roadmaps), closed);
    }

    #[test]
    fn enter_opens_a_folder_and_chooses_a_roadmap() {
        let mut roadmaps = roadmaps(None);
        let closed = view(&roadmaps);

        assert_eq!(press(&mut roadmaps, "\r"), []);
        assert_eq!(view(&roadmaps)[1], "❯ ▾ Work  folder of 2");
        assert_eq!(press(&mut roadmaps, "\r"), []);
        assert_eq!(view(&roadmaps), closed);

        assert_eq!(press(&mut roadmaps, "\r\x1b[B\r"), given(1));
        assert_eq!(press(&mut roadmaps, "\x1b[A\x1b[A\r"), given(2));
        assert_eq!(press(&mut roadmaps, "r"), [Answer::Given(Picked::Reload)]);
    }

    #[test]
    fn a_search_finds_a_roadmap_in_closed_branches_and_shows_where_it_sits() {
        let mut roadmaps = roadmaps(None);
        let closed = view(&roadmaps);

        press(&mut roadmaps, "/ROAD");
        assert_eq!(
            view(&roadmaps),
            [
                "/ROAD",
                "❯ Original roadmap  1 of 10 done · in Work",
                "  Road to the big task  1 of 10 done · in Big task, in Original roadmap, in Work",
                "  Small roadmap  1 of 10 done · in Work",
                "↑↓ move · Enter choose · Esc whole list · Ctrl-C leave",
            ]
        );

        press(&mut roadmaps, "\x1b[27u");
        assert_eq!(view(&roadmaps), closed);

        assert_eq!(press(&mut roadmaps, "/roadx\x7f to\r"), given(6));
        assert_eq!(press(&mut roadmaps, "/большой\r"), given(2));
    }

    #[test]
    fn a_folder_that_is_found_is_opened_in_the_tree() {
        let mut roadmaps = roadmaps(None);

        assert_eq!(press(&mut roadmaps, "\x1b[B/work\r"), []);
        assert_eq!(
            view(&roadmaps)[..3],
            [
                "Choose a roadmap",
                "❯ ▾ Work  folder of 2",
                "    ▸ Original roadmap  1 of 10 done",
            ]
        );
    }

    #[test]
    fn a_roadmap_is_named_by_its_id_or_address_also_when_the_tree_lacks_it() {
        let mut roadmaps = roadmaps(None);

        press(
            &mut roadmaps,
            "/https://example.com/#/app/t_0000000000000006",
        );
        assert_eq!(
            view(&roadmaps)[1],
            "❯ Road to the big task  1 of 10 done · in Big task, in Original roadmap, in Work"
        );
        assert_eq!(press(&mut roadmaps, "\r"), given(6));

        press(&mut roadmaps, "/t_0000000000000099");
        assert_eq!(view(&roadmaps)[1], "❯ Open t_0000000000000099");
        assert_eq!(press(&mut roadmaps, "\r"), given(99));

        let mut none = RoadmapTree::new(None);
        none.list(vec![]);
        assert_eq!(view(&none)[0], "You have no roadmaps yet");
        assert_eq!(press(&mut none, "\r/t_0000000000000099\r"), given(99));
    }

    #[test]
    fn the_tree_opens_at_the_roadmap_chosen_before_once_it_is_found() {
        let opened = [
            "Choose a roadmap",
            "  ▾ Work  folder of 2",
            "    ▾ Original roadmap  1 of 10 done",
            "      ▾ Big task  1 of 10 done",
            "❯         Road to the big task  1 of 10 done",
        ];
        assert_eq!(view(&roadmaps(Some(id(6))))[..5], opened);

        let mut moved_before = RoadmapTree::new(Some(id(6)));
        moved_before.list(top());
        press(&mut moved_before, "\x1b[B");
        read_all(&mut moved_before);
        assert_eq!(
            view(&moved_before)[1..3],
            [
                "  ▸ Work  folder of 2",
                "❯   Дорожная карта БОЛЬШОЙ задачи  1 of 10 done",
            ]
        );
    }

    #[test]
    fn the_roadmap_chosen_before_is_still_found_after_a_failed_read_and_a_search() {
        let mut roadmaps = RoadmapTree::new(Some(id(4)));
        roadmaps.list(top());
        roadmaps.claim();
        roadmaps.fill(&id(1), Err("Windmill is busy".to_owned()));

        press(&mut roadmaps, "/small\x1b[27u");
        assert_eq!(press(&mut roadmaps, "r"), [Answer::Given(Picked::Reload)]);
        roadmaps.list(top());
        read_all(&mut roadmaps);

        assert_eq!(view(&roadmaps)[3], "❯     ▸ Big task  1 of 10 done");
    }

    #[test]
    fn the_mark_follows_a_roadmap_that_was_moved() {
        let listed = || vec![entry(1, "Original roadmap"), entry(2, "Small roadmap")];
        let mut roadmaps = RoadmapTree::new(Some(id(3)));
        roadmaps.list(listed());
        roadmaps.fill(&id(1), Ok(vec![entry(3, "Big task")]));
        roadmaps.fill(&id(2), Ok(vec![]));

        roadmaps.list(listed());
        roadmaps.fill(&id(1), Ok(vec![]));
        roadmaps.fill(&id(2), Ok(vec![entry(3, "Big task")]));
        roadmaps.fill(&id(3), Ok(vec![]));

        assert_eq!(
            view(&roadmaps)[1..4],
            [
                "    Original roadmap  1 of 10 done",
                "  ▾ Small roadmap  1 of 10 done",
                "❯     Big task  1 of 10 done",
            ]
        );
    }

    #[test]
    fn a_tree_that_is_read_again_stays_open_where_it_was() {
        let mut roadmaps = roadmaps(None);
        press(&mut roadmaps, "\x1b[C\x1b[B\x1b[C\x1b[B");
        let before = view(&roadmaps);

        roadmaps.list(top());
        let mut while_reading = view(&roadmaps);
        assert_eq!(
            while_reading.pop().unwrap(),
            "6 still to read · / search · ↑↓ move · ←→ open · Enter choose · r reload · Esc back · Ctr…"
        );
        assert_eq!(while_reading[3], before[3]);

        read_all(&mut roadmaps);
        assert_eq!(view(&roadmaps), before);
    }

    #[test]
    fn a_search_says_what_it_may_still_miss_and_keeps_its_mark_when_more_is_found() {
        let mut roadmaps = RoadmapTree::new(None);
        roadmaps.list(top());

        press(&mut roadmaps, "/task");
        assert_eq!(
            view(&roadmaps),
            [
                "/task",
                "  Nothing matches so far",
                "3 still to read · ↑↓ move · Enter choose · Esc whole list · Ctrl-C leave",
            ]
        );

        roadmaps.claim();
        roadmaps.fill(
            &id(1),
            Ok(vec![entry(4, "Big task"), entry(5, "Side task")]),
        );
        press(&mut roadmaps, "\x1b[B");
        roadmaps.fill(&id(4), Ok(vec![entry(6, "Road to the big task")]));
        assert_eq!(
            view(&roadmaps)[1..4],
            [
                "  Big task  1 of 10 done · in Original roadmap, in Work",
                "  Road to the big task  1 of 10 done · in Big task, in Original roadmap, in Work",
                "❯ Side task  1 of 10 done · in Original roadmap, in Work",
            ]
        );
        assert_eq!(press(&mut roadmaps, "\r"), given(5));
    }

    #[test]
    fn a_branch_that_cannot_be_read_says_why_and_hides_no_other() {
        let mut roadmaps = RoadmapTree::new(None);
        roadmaps.list(vec![
            entry(1, "Original roadmap"),
            entry(2, "Small roadmap"),
        ]);
        roadmaps.claim();
        roadmaps.claim();
        roadmaps.fill(&id(1), Err("Windmill is busy".to_owned()));
        roadmaps.fill(&id(2), Ok(vec![entry(3, "Big task")]));
        read_all(&mut roadmaps);

        assert_eq!(
            view(&roadmaps),
            [
                "Choose a roadmap",
                "❯ ✗ Original roadmap  1 of 10 done · not read: Windmill is busy",
                "  ▸ Small roadmap  1 of 10 done",
                "✗ 1 not read · / search · ↑↓ move · ←→ open · Enter choose · r reload · Esc back · Ctrl-C…",
            ]
        );
        assert_eq!(press(&mut roadmaps, "\r"), given(1));
    }

    #[test]
    fn a_long_title_leaves_room_for_the_place_of_what_was_found() {
        let mut roadmaps = RoadmapTree::new(None);
        let long = "Original roadmap with a title that is longer than most others";
        roadmaps.list(vec![in_work(entry(1, long))]);
        roadmaps.claim();
        roadmaps.fill(
            &id(1),
            Ok(vec![entry(
                2,
                "Big task with a title that is longer than most others",
            )]),
        );
        roadmaps.fill(&id(2), Ok(vec![]));

        press(&mut roadmaps, "/big");
        assert_eq!(
            view(&roadmaps)[1],
            "❯ Big task with a title that is longer than m…  1 of 10 done · in Original roadmap with a…"
        );
    }

    #[test]
    fn a_small_window_shows_the_marked_row_its_title_and_what_is_missing() {
        let size = Size {
            rows: 5,
            columns: 30,
        };
        let mut roadmaps = roadmaps(Some(id(6)));
        assert_eq!(
            view_in(&roadmaps, size),
            [
                "Choose a roadmap · 4 of 7",
                "      ▾ Big task  1 of 10 done",
                "❯         Road …  1 of 10 done",
                "        Side ta…  1 of 10 done",
                "/ search · ↑↓ move · ←→ open …",
            ]
        );

        roadmaps.list(top());
        press(&mut roadmaps, "/road");
        press(&mut roadmaps, "\x1b[B");
        assert_eq!(
            view_in(&roadmaps, size),
            [
                "/road",
                "  Original road…  1 of 10 done",
                "❯ Road to the b…  1 of 10 done",
                "  Small roadmap  1 of 10 done",
                "6 still to read · ↑↓ move · E…",
            ]
        );
    }
}
