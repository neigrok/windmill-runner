use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use thiserror::Error;
use tokio::process::Command;
use tokio::time::timeout;
use uuid::Uuid;

use crate::domain::roadmap::{NodeId, TreeId};

#[derive(Debug, Error)]
pub enum WorktreesError {
    #[error("git could not be run: {0}")]
    NotRun(io::Error),
    #[error("{}: {error}", folder.display())]
    Folder { folder: PathBuf, error: io::Error },
    #[error("git {command} failed: {reason}")]
    Failed { command: String, reason: String },
    #[error("git {command} took longer than five minutes")]
    TooSlow { command: String },
    #[error("its commits are on no branch")]
    Detached,
}

// A node's folder, and whether its branch already held work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub folder: PathBuf,
    pub is_new: bool,
}

// What git knows of a node's folder. A broken worktree lost its folder, or its checkout was cut short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Checkout {
    Unknown,
    Broken,
    Whole,
}

// A git worktree and a branch of its own for every node.
pub struct Worktrees {
    repository: PathBuf,
    folder: PathBuf,
    tree: TreeId,
}

impl Worktrees {
    const REMOTE: &'static str = "origin";
    const BASE: &'static str = "main";
    const PATIENCE: Duration = Duration::from_secs(300);

    pub async fn new(
        repository: &Path,
        folder: &Path,
        tree: TreeId,
    ) -> Result<Worktrees, WorktreesError> {
        let in_folder = |error: io::Error| WorktreesError::Folder {
            folder: folder.to_owned(),
            error,
        };
        fs::create_dir_all(folder).map_err(in_folder)?;

        // Git lists a worktree by its real path, which is how it is found again.
        let worktrees = Worktrees {
            repository: repository.to_owned(),
            folder: fs::canonicalize(folder).map_err(in_folder)?,
            tree,
        };
        worktrees.git(&["rev-parse", "--git-dir"]).await?;

        Ok(worktrees)
    }

    // The node's worktree as it was left, or a new one from a fresh origin/main.
    pub async fn open(&self, node: &NodeId) -> Result<Worktree, WorktreesError> {
        let path = self.path(node);
        let shown_path = path.to_string_lossy();
        match self.checkout(&path).await? {
            Checkout::Whole => {
                return Ok(Worktree {
                    folder: path,
                    is_new: false,
                });
            }
            Checkout::Broken => {
                self.git(&["worktree", "remove", "--force", "--force", &shown_path]).await?;
            }
            Checkout::Unknown if path.exists() => {
                // It may hold work, so it is moved aside and never deleted.
                let aside = path.with_extension(format!("aside-{}", Uuid::new_v4()));
                fs::rename(&path, &aside).map_err(|error| WorktreesError::Folder {
                    folder: path.clone(),
                    error,
                })?;
                eprintln!(
                    "{}: git did not know the folder in its place. It is now {}",
                    node.as_str(),
                    aside.display()
                );
            }
            Checkout::Unknown => {}
        }

        let branch = format!("agent/{}/{}", self.tree.as_str(), node.as_str());
        let existing_branch = self.git(&["branch", "--list", &branch]).await?;
        if !existing_branch.trim().is_empty() {
            self.git(&["worktree", "add", &shown_path, &branch]).await?;
            return Ok(Worktree {
                folder: path,
                is_new: false,
            });
        }

        self.git(&["fetch", Self::REMOTE, Self::BASE]).await?;
        let base = format!("{}/{}", Self::REMOTE, Self::BASE);
        let new_branch = [
            "worktree",
            "add",
            "--no-track",
            "-b",
            &branch,
            &shown_path,
            &base,
        ];
        self.git(&new_branch).await?;

        Ok(Worktree {
            folder: path,
            is_new: true,
        })
    }

    // Removes the worktree and its ignored files, and keeps its branch. Git refuses while other work is uncommitted.
    pub async fn close(&self, node: &NodeId) -> Result<(), WorktreesError> {
        let path = self.path(node);
        match self.checkout(&path).await? {
            Checkout::Unknown => {}
            Checkout::Broken => {
                self.git(&[
                    "worktree",
                    "remove",
                    "--force",
                    "--force",
                    &path.to_string_lossy(),
                ])
                .await?;
            }
            Checkout::Whole => {
                let shown_path = path.to_string_lossy();
                let head = self.git(&["-C", &shown_path, "branch", "--show-current"]).await?;
                if head.trim().is_empty() {
                    return Err(WorktreesError::Detached);
                }
                self.git(&["worktree", "remove", &shown_path]).await?;
            }
        }

        Ok(())
    }

    pub fn path(&self, node: &NodeId) -> PathBuf {
        self.folder.join(node.as_str())
    }

    async fn checkout(&self, path: &Path) -> Result<Checkout, WorktreesError> {
        let listed = self.git(&["worktree", "list", "--porcelain"]).await?;
        let first_line = format!("worktree {}", path.display());
        let mut records = listed.split("\n\n");
        let Some(record) = records.find(|record| record.lines().next() == Some(&first_line)) else {
            return Ok(Checkout::Unknown);
        };

        // Git holds a worktree under this lock while it makes it. A person's own lock says something else.
        let was_cut_short = record.lines().any(|line| line == "locked initializing");
        if was_cut_short || !path.exists() {
            return Ok(Checkout::Broken);
        }

        Ok(Checkout::Whole)
    }

    // In a process group of its own, so that stopping the runner does not cut git short halfway.
    async fn git(&self, arguments: &[&str]) -> Result<String, WorktreesError> {
        let git = Command::new("git")
            .arg("-C")
            .arg(&self.repository)
            .args(arguments)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .process_group(0)
            .output();
        let Ok(output) = timeout(Self::PATIENCE, git).await else {
            return Err(WorktreesError::TooSlow {
                command: arguments.join(" "),
            });
        };

        let output = output.map_err(WorktreesError::NotRun)?;
        if !output.status.success() {
            return Err(WorktreesError::Failed {
                command: arguments.join(" "),
                reason: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }

        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    struct Repository {
        folder: TempDir,
        worktrees: Worktrees,
    }

    impl Repository {
        async fn new() -> Repository {
            let folder = tempfile::tempdir().unwrap();
            let clone = folder.path().join("clone");
            let repository = Repository {
                worktrees: Worktrees {
                    repository: clone.clone(),
                    folder: fs::canonicalize(folder.path()).unwrap().join("worktrees"),
                    tree: TreeId::new("t_0000000000000001").unwrap(),
                },
                folder,
            };

            let origin = repository.folder.path().join("origin");
            fs::create_dir_all(&origin).unwrap();
            repository.run(&origin, &["init", "--quiet", "--initial-branch", "main"]);
            fs::write(origin.join("notes.txt"), "Original notes").unwrap();
            repository.run(&origin, &["add", "notes.txt"]);
            repository.run(
                &origin,
                &["commit", "--quiet", "--message", "Original notes"],
            );
            repository.run(
                &origin,
                &["clone", "--quiet", ".", &clone.to_string_lossy()],
            );

            repository
        }

        fn run(&self, folder: &Path, arguments: &[&str]) {
            let status = std::process::Command::new("git")
                .args([
                    "-c",
                    "user.name=John Doe",
                    "-c",
                    "user.email=john@example.com",
                ])
                .args(["-c", "commit.gpgsign=false"])
                .args(arguments)
                .current_dir(folder)
                .status()
                .unwrap();
            assert!(status.success());
        }
    }

    #[tokio::test]
    async fn a_new_worktree_starts_from_a_fresh_main_and_leaves_its_branch_behind() {
        let repository = Repository::new().await;
        let node = NodeId::new("big-task").unwrap();
        let origin = repository.folder.path().join("origin");
        fs::write(origin.join("notes.txt"), "Newer notes").unwrap();
        repository.run(
            &origin,
            &["commit", "--quiet", "--all", "--message", "Newer notes"],
        );

        let path = repository.worktrees.open(&node).await.unwrap().folder;
        assert_eq!(
            fs::read_to_string(path.join("notes.txt")).unwrap(),
            "Newer notes"
        );

        repository.worktrees.close(&node).await.unwrap();
        repository.worktrees.close(&node).await.unwrap();
        let branches = repository.worktrees.git(&["branch", "--list", "agent/*"]).await.unwrap();
        assert!(!path.exists());
        assert_eq!(branches.trim(), "agent/t_0000000000000001/big-task");
    }

    #[tokio::test]
    async fn a_deleted_and_a_half_made_worktree_are_made_again_with_their_commits() {
        let repository = Repository::new().await;
        let node = NodeId::new("big-task").unwrap();
        let path = repository.worktrees.open(&node).await.unwrap().folder;
        fs::write(path.join("notes.txt"), "Committed notes").unwrap();
        repository.run(
            &path,
            &["commit", "--quiet", "--all", "--message", "Committed notes"],
        );

        fs::remove_dir_all(&path).unwrap();
        repository.worktrees.open(&node).await.unwrap();
        assert_eq!(
            fs::read_to_string(path.join("notes.txt")).unwrap(),
            "Committed notes"
        );

        fs::remove_file(path.join("notes.txt")).unwrap();
        let lock = repository.folder.path().join("clone/.git/worktrees/big-task/locked");
        fs::write(lock, "initializing").unwrap();
        repository.worktrees.open(&node).await.unwrap();
        assert_eq!(
            fs::read_to_string(path.join("notes.txt")).unwrap(),
            "Committed notes"
        );
    }

    #[tokio::test]
    async fn uncommitted_work_stays_and_is_there_when_the_node_is_opened_again() {
        let repository = Repository::new().await;
        let node = NodeId::new("big-task").unwrap();
        let path = repository.worktrees.open(&node).await.unwrap().folder;
        fs::write(path.join("notes.txt"), "Uncommitted notes").unwrap();

        repository.worktrees.close(&node).await.unwrap_err();
        let reopened = repository.worktrees.open(&node).await.unwrap();

        assert_eq!(
            reopened,
            Worktree {
                folder: path.clone(),
                is_new: false
            }
        );
        assert_eq!(
            fs::read_to_string(path.join("notes.txt")).unwrap(),
            "Uncommitted notes"
        );
    }

    #[tokio::test]
    async fn commits_on_no_branch_keep_their_worktree() {
        let repository = Repository::new().await;
        let node = NodeId::new("big-task").unwrap();
        let path = repository.worktrees.open(&node).await.unwrap().folder;
        repository.run(&path, &["switch", "--quiet", "--detach"]);
        repository.run(
            &path,
            &[
                "commit",
                "--quiet",
                "--allow-empty",
                "--message",
                "Stray notes",
            ],
        );

        let refused = repository.worktrees.close(&node).await.unwrap_err();

        assert_eq!(refused.to_string(), "its commits are on no branch");
        assert!(path.join("notes.txt").exists());
    }

    #[tokio::test]
    async fn a_folder_git_does_not_know_is_moved_aside_whole() {
        let repository = Repository::new().await;
        let node = NodeId::new("big-task").unwrap();
        let path = repository.worktrees.path(&node);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("draft.txt"), "Somebody's draft").unwrap();

        repository.worktrees.open(&node).await.unwrap();

        let folders = fs::read_dir(&repository.worktrees.folder).unwrap();
        let drafts: Vec<String> = folders
            .filter_map(|folder| fs::read_to_string(folder.unwrap().path().join("draft.txt")).ok())
            .collect();
        assert_eq!(drafts, ["Somebody's draft"]);
        assert!(path.join("notes.txt").exists());
        assert!(!path.join("draft.txt").exists());
    }
}
