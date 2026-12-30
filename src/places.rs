use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::domain::roadmap::{KindLabel, TreeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub tree: TreeId,
    pub title: String,
    pub kind: KindLabel,
    // The command that started the last agent.
    pub agent: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct PlaceFile {
    tree: String,
    title: String,
    kind: String,
    #[serde(default)]
    agent: Option<String>,
}

// What was chosen last in each folder, so that it is one Enter away the next time.
pub struct Places {
    path: PathBuf,
}

impl Places {
    pub fn new(path: &Path) -> Places {
        Places {
            path: path.to_owned(),
        }
    }

    // A file that cannot be read costs one question.
    pub fn find(&self, folder: &Path) -> Option<Place> {
        let file = self.read().remove(folder)?;

        Some(Place {
            tree: TreeId::new(&file.tree).ok()?,
            title: file.title,
            kind: KindLabel::new(&file.kind)?,
            agent: file.agent,
        })
    }

    pub fn save(&self, folder: &Path, place: &Place) -> io::Result<()> {
        let mut all = self.read();
        let file = PlaceFile {
            tree: place.tree.as_str().to_owned(),
            title: place.title.clone(),
            kind: place.kind.as_str().to_owned(),
            agent: place.agent.clone(),
        };
        all.insert(folder.to_owned(), file);

        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&self.path, serde_json::to_vec_pretty(&all)?)
    }

    fn read(&self) -> BTreeMap<PathBuf, PlaceFile> {
        let bytes = fs::read(&self.path).unwrap_or_default();

        serde_json::from_slice(&bytes).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_folder_keeps_its_own_choice() {
        let folder = tempfile::tempdir().unwrap();
        let places = Places::new(&folder.path().join("own/places.json"));
        let place = |tree: &str, kind: &str| Place {
            tree: TreeId::new(tree).unwrap(),
            title: "Synthetic roadmap".to_owned(),
            kind: KindLabel::new(kind).unwrap(),
            agent: Some("claude --model opus".to_owned()),
        };

        places.save(Path::new("/one"), &place("t_1", "Developer")).unwrap();
        places.save(Path::new("/two"), &place("t_2", "Designer")).unwrap();

        assert_eq!(
            places.find(Path::new("/one")),
            Some(place("t_1", "Developer"))
        );
        assert_eq!(
            places.find(Path::new("/two")),
            Some(place("t_2", "Designer"))
        );
        assert_eq!(places.find(Path::new("/three")), None);
    }

    #[test]
    fn a_choice_from_before_agents_were_remembered_still_counts() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("places.json");
        let kept = r#"{"/one": {"tree": "t_1", "title": "Original roadmap", "kind": "developer"}}"#;
        fs::write(&path, kept).unwrap();

        let place = Places::new(&path).find(Path::new("/one"));

        assert_eq!(
            place,
            Some(Place {
                tree: TreeId::new("t_1").unwrap(),
                title: "Original roadmap".to_owned(),
                kind: KindLabel::new("Developer").unwrap(),
                agent: None,
            })
        );
    }
}
