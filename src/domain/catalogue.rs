use std::collections::{BTreeMap, BTreeSet};

use crate::domain::roadmap::TreeId;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FolderId(String);

impl FolderId {
    pub fn new(value: &str) -> FolderId {
        FolderId(value.to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: FolderId,
    pub name: String,
}

// One of the person's roadmaps, as the list of them shows it. Only one at the top can be in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoadmapEntry {
    pub id: TreeId,
    pub title: String,
    pub done: u64,
    pub total: u64,
    pub folder: Option<Folder>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BranchId {
    Folder(FolderId),
    Roadmap(TreeId),
}

// How far the reading of what is inside a branch has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    Waiting,
    UnderWay,
    Done,
    Failed { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Folder,
    Roadmap { done: u64, total: u64 },
}

// A folder, or a roadmap with those that its nodes open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    id: BranchId,
    title: String,
    content: Content,
    inside: Vec<BranchId>,
    reading: Reading,
}

impl Branch {
    pub fn id(&self) -> &BranchId {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn content(&self) -> &Content {
        &self.content
    }

    pub fn inside(&self) -> &[BranchId] {
        &self.inside
    }

    pub fn reading(&self) -> &Reading {
        &self.reading
    }
}

// A branch, and those it is inside of, the nearest last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position<'a> {
    pub branch: &'a Branch,
    pub above: Vec<&'a Branch>,
}

// All of the person's roadmaps, as far as they are read. What is inside them comes later, one by one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalogue {
    top: Vec<BranchId>,
    branches: BTreeMap<BranchId, Branch>,
}

impl Catalogue {
    // A new list of the roadmaps at the top. What was inside them stays until it is read again.
    pub fn list(&mut self, roadmaps: Vec<RoadmapEntry>) {
        self.top.clear();
        self.branches.retain(|id, _| matches!(id, BranchId::Roadmap(_)));
        for branch in self.branches.values_mut() {
            branch.reading = Reading::Waiting;
        }

        for mut roadmap in roadmaps {
            let folder = roadmap.folder.take();
            let id = self.add(roadmap);
            let Some(folder) = folder else {
                self.top.push(id);
                continue;
            };

            let folder_id = BranchId::Folder(folder.id);
            if !self.top.contains(&folder_id) {
                self.top.push(folder_id.clone());
            }
            let branch = self.branches.entry(folder_id.clone()).or_insert_with(|| Branch {
                id: folder_id,
                title: folder.name,
                content: Content::Folder,
                inside: vec![],
                reading: Reading::Done,
            });
            branch.inside.push(id);
        }
    }

    // The next roadmap to look inside of. Those higher up come first.
    pub fn claim(&mut self) -> Option<TreeId> {
        let positions = self.walk().into_iter();
        let waiting = positions.filter(|position| position.branch.reading == Reading::Waiting);
        let next = waiting.min_by_key(|position| position.above.len())?.branch.id.clone();

        self.branches.get_mut(&next)?.reading = Reading::UnderWay;
        match next {
            BranchId::Roadmap(tree) => Some(tree),
            BranchId::Folder(_) => unreachable!("a folder comes with what is in it"),
        }
    }

    pub fn fill(&mut self, tree: &TreeId, inside: Result<Vec<RoadmapEntry>, String>) {
        let read = inside.map(|roadmaps| {
            let ids = roadmaps.into_iter().map(|roadmap| self.add(roadmap));
            ids.collect()
        });
        let Some(branch) = self.branches.get_mut(&BranchId::Roadmap(tree.clone())) else {
            return;
        };

        match read {
            Ok(inside) => {
                branch.inside = inside;
                branch.reading = Reading::Done;
            }
            Err(reason) => branch.reading = Reading::Failed { reason },
        }
    }

    // Every branch once, each before what is inside it. While a roadmap that moved is read again, it can be found in
    // two places.
    pub fn walk(&self) -> Vec<Position<'_>> {
        let mut walked = Vec::new();
        let mut seen = BTreeSet::new();
        let mut ahead: Vec<(&BranchId, Vec<&Branch>)> =
            self.top.iter().rev().map(|id| (id, vec![])).collect();

        while let Some((id, above)) = ahead.pop() {
            let Some(branch) = self.branches.get(id) else {
                continue;
            };
            if !seen.insert(id) {
                continue;
            }

            let mut path = above.clone();
            path.push(branch);
            ahead.extend(branch.inside.iter().rev().map(|id| (id, path.clone())));
            walked.push(Position { branch, above });
        }

        walked
    }

    fn add(&mut self, roadmap: RoadmapEntry) -> BranchId {
        let id = BranchId::Roadmap(roadmap.id);
        let (inside, reading) = match self.branches.remove(&id) {
            Some(known) => (known.inside, known.reading),
            None => (vec![], Reading::Waiting),
        };

        let branch = Branch {
            id: id.clone(),
            title: roadmap.title,
            content: Content::Roadmap {
                done: roadmap.done,
                total: roadmap.total,
            },
            inside,
            reading,
        };
        self.branches.insert(id.clone(), branch);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> RoadmapEntry {
        RoadmapEntry {
            id: TreeId::new(id).unwrap(),
            title: id.to_owned(),
            done: 1,
            total: 10,
            folder: None,
        }
    }

    fn walked(catalogue: &Catalogue) -> Vec<(&str, usize)> {
        let positions = catalogue.walk().into_iter();

        positions.map(|position| (position.branch.title(), position.above.len())).collect()
    }

    #[test]
    fn roadmaps_higher_up_are_read_first_and_each_of_them_once() {
        let mut catalogue = Catalogue::default();
        catalogue.list(vec![entry("one"), entry("two")]);
        let mut claimed = Vec::new();

        while let Some(tree) = catalogue.claim() {
            let inside = match tree.as_str() {
                "one" => vec![entry("inside-one")],
                "inside-one" => vec![entry("deep-inside-one")],
                _ => vec![],
            };
            catalogue.fill(&tree, Ok(inside));
            claimed.push(tree.as_str().to_owned());
        }

        assert_eq!(claimed, ["one", "two", "inside-one", "deep-inside-one"]);
        assert_eq!(
            walked(&catalogue),
            [
                ("one", 0),
                ("inside-one", 1),
                ("deep-inside-one", 2),
                ("two", 0),
            ]
        );
    }

    #[test]
    fn two_roadmaps_that_changed_places_between_two_reads_are_walked_once() {
        let mut catalogue = Catalogue::default();
        let one = TreeId::new("one").unwrap();
        let two = TreeId::new("two").unwrap();
        catalogue.list(vec![entry("one")]);
        catalogue.fill(&one, Ok(vec![entry("two")]));

        catalogue.list(vec![entry("two")]);
        catalogue.fill(&two, Ok(vec![entry("one")]));

        assert_eq!(walked(&catalogue), [("two", 0), ("one", 1)]);
    }
}
