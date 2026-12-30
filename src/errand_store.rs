use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::domain::errand::{Errand, SessionId};
use crate::domain::roadmap::NodeId;

#[derive(Debug, Error)]
pub enum ErrandStoreError {
    #[error("another runner is at work in {}", folder.display())]
    InUse { folder: PathBuf },
    #[error("{}: {error}", path.display())]
    Disk { path: PathBuf, error: io::Error },
    #[error("{} is no errand: {reason}", path.display())]
    Unreadable { path: PathBuf, reason: String },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ErrandFile {
    node: String,
    session: Uuid,
    taken_at_millis: u64,
}

// The errands on disk, a file each. It holds its folder's lock, so a second runner is refused.
pub struct ErrandStore {
    folder: PathBuf,
    lock: File,
}

impl ErrandStore {
    pub fn new(folder: &Path) -> Result<ErrandStore, ErrandStoreError> {
        let lock_path = folder.join("lock");
        let disk = |error: io::Error| ErrandStoreError::Disk {
            path: lock_path.clone(),
            error,
        };

        fs::create_dir_all(folder).map_err(disk)?;
        let lock = File::create(&lock_path).map_err(disk)?;
        match lock.try_lock() {
            Ok(()) => Ok(ErrandStore {
                folder: folder.to_owned(),
                lock,
            }),
            Err(TryLockError::WouldBlock) => Err(ErrandStoreError::InUse {
                folder: folder.to_owned(),
            }),
            Err(TryLockError::Error(error)) => Err(disk(error)),
        }
    }

    // In the order they were taken.
    pub fn find_all(&self) -> Result<Vec<Errand>, ErrandStoreError> {
        let mut errands = Vec::new();
        let entries = fs::read_dir(&self.folder).map_err(|error| self.disk(error))?;

        for entry in entries {
            let path = entry.map_err(|error| self.disk(error))?.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }

            let unreadable = |reason: String| ErrandStoreError::Unreadable {
                path: path.clone(),
                reason,
            };
            let bytes = fs::read(&path).map_err(|error| unreadable(error.to_string()))?;
            let file: ErrandFile =
                serde_json::from_slice(&bytes).map_err(|error| unreadable(error.to_string()))?;
            let node = NodeId::new(&file.node).map_err(|error| unreadable(error.to_string()))?;
            let taken_at = UNIX_EPOCH + Duration::from_millis(file.taken_at_millis);

            errands.push(Errand::new(node, SessionId::new(file.session), taken_at));
        }

        errands.sort_by(|one, other| {
            one.taken_at().cmp(&other.taken_at()).then_with(|| one.node().cmp(other.node()))
        });
        Ok(errands)
    }

    // Written beside its place and renamed into it, so a crash leaves the old file or the new one.
    pub fn save(&self, errand: &Errand) -> Result<(), ErrandStoreError> {
        let since_epoch = errand.taken_at().duration_since(UNIX_EPOCH).unwrap_or_default();
        let file = ErrandFile {
            node: errand.node().as_str().to_owned(),
            session: errand.session().as_uuid(),
            taken_at_millis: u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX),
        };
        let bytes =
            serde_json::to_vec_pretty(&file).map_err(|error| self.disk(io::Error::other(error)))?;

        let path = self.path(errand.node());
        let written_path = path.with_extension("written");
        let mut written = File::create(&written_path).map_err(|error| self.disk(error))?;
        written.write_all(&bytes).map_err(|error| self.disk(error))?;
        written.sync_all().map_err(|error| self.disk(error))?;

        fs::rename(&written_path, &path).map_err(|error| self.disk(error))
    }

    pub fn remove(&self, node: &NodeId) -> Result<(), ErrandStoreError> {
        match fs::remove_file(self.path(node)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(self.disk(error)),
            Ok(()) | Err(_) => Ok(()),
        }
    }

    fn path(&self, node: &NodeId) -> PathBuf {
        self.folder.join(node.as_str()).with_extension("json")
    }

    fn disk(&self, error: io::Error) -> ErrandStoreError {
        ErrandStoreError::Disk {
            path: self.folder.clone(),
            error,
        }
    }
}

// A program that is just being started can share the file for a moment, so closing it is not enough.
impl Drop for ErrandStore {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errands_come_back_in_the_order_they_were_taken_until_they_are_removed() {
        let folder = tempfile::tempdir().unwrap();
        let store = ErrandStore::new(folder.path()).unwrap();

        let errand = |node: &str, seconds: u64| {
            let taken_at = UNIX_EPOCH + Duration::from_secs(seconds);
            Errand::new(NodeId::new(node).unwrap(), SessionId::random(), taken_at)
        };
        let taken_first = errand("small-task", 100);
        let taken_second = errand("big-task", 200);
        store.save(&taken_second).unwrap();
        store.save(&taken_first).unwrap();
        assert_eq!(
            store.find_all().unwrap(),
            [taken_first.clone(), taken_second.clone()]
        );

        let moved = taken_second.with_session(SessionId::random());
        store.save(&moved).unwrap();
        store.remove(taken_first.node()).unwrap();
        store.remove(taken_first.node()).unwrap();
        assert_eq!(store.find_all().unwrap(), [moved]);
    }

    #[test]
    fn a_second_runner_is_refused_until_the_first_is_gone() {
        let folder = tempfile::tempdir().unwrap();

        let first = ErrandStore::new(folder.path()).unwrap();
        let refused = ErrandStore::new(folder.path()).map(|_| ()).unwrap_err();
        assert_eq!(
            refused.to_string(),
            format!("another runner is at work in {}", folder.path().display())
        );

        drop(first);
        ErrandStore::new(folder.path()).unwrap();
    }
}
