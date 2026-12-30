use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CredentialsError {
    #[error("{}: {error}", path.display())]
    Disk { path: PathBuf, error: io::Error },
    #[error("{} cannot be read: {reason}", path.display())]
    Unreadable { path: PathBuf, reason: String },
}

// It has no `Debug` and no `Display`, so no error and no log line can carry it.
#[derive(Clone, Deserialize, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Token(String);

impl Token {
    pub fn new(token: &str) -> Token {
        Token(token.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// What Windmill gave the runner when a person let it in.
#[derive(Clone, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Credentials {
    pub client: String,
    pub token_endpoint: String,
    pub access: Token,
    pub refresh: Token,
    pub expires_at_millis: u64,
}

impl Credentials {
    const MARGIN: Duration = Duration::from_secs(60);

    pub fn is_fresh(&self, now: SystemTime) -> bool {
        now + Self::MARGIN < UNIX_EPOCH + Duration::from_millis(self.expires_at_millis)
    }
}

// Whoever holds it is the only one to renew or write.
pub struct CredentialsLock(File);

// A program that is just being started can share the file for a moment, so closing it is not enough.
impl Drop for CredentialsLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

// The runner's sign-ins in one file, by the endpoint each is for. Every runner of the user's shares it.
#[derive(Clone)]
pub struct CredentialStore {
    path: PathBuf,
}

impl CredentialStore {
    const RETRY: Duration = Duration::from_millis(100);

    pub fn new(path: &Path) -> CredentialStore {
        CredentialStore {
            path: path.to_owned(),
        }
    }

    pub fn find(&self, endpoint: &str) -> Result<Option<Credentials>, CredentialsError> {
        Ok(self.read()?.remove(endpoint))
    }

    pub async fn lock(&self) -> Result<CredentialsLock, CredentialsError> {
        if let Some(folder) = self.path.parent() {
            let mut builder = DirBuilder::new();
            builder.recursive(true).mode(0o700);
            builder.create(folder).map_err(|error| self.disk(error))?;
        }

        let lock =
            File::create(self.path.with_extension("lock")).map_err(|error| self.disk(error))?;
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(CredentialsLock(lock)),
                Err(TryLockError::WouldBlock) => tokio::time::sleep(Self::RETRY).await,
                Err(TryLockError::Error(error)) => return Err(self.disk(error)),
            }
        }
    }

    // Written beside its place and renamed into it, so a crash leaves the old file or the new one.
    pub fn save(
        &self,
        _lock: &CredentialsLock,
        endpoint: &str,
        credentials: &Credentials,
    ) -> Result<(), CredentialsError> {
        let mut all = self.read()?;
        all.insert(endpoint.to_owned(), credentials.clone());
        let bytes =
            serde_json::to_vec_pretty(&all).map_err(|error| self.disk(io::Error::other(error)))?;

        let written_path = self.path.with_extension("written");
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true).mode(0o600);
        let mut written = options.open(&written_path).map_err(|error| self.disk(error))?;
        written.write_all(&bytes).map_err(|error| self.disk(error))?;
        written.sync_all().map_err(|error| self.disk(error))?;

        fs::rename(&written_path, &self.path).map_err(|error| self.disk(error))
    }

    fn read(&self) -> Result<BTreeMap<String, Credentials>, CredentialsError> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(error) => return Err(self.disk(error)),
        };

        // Only where it breaks off: serde's own words can quote what the file holds.
        serde_json::from_slice(&bytes).map_err(|error| CredentialsError::Unreadable {
            path: self.path.clone(),
            reason: format!("line {}, column {}", error.line(), error.column()),
        })
    }

    fn disk(&self, error: io::Error) -> CredentialsError {
        CredentialsError::Disk {
            path: self.path.clone(),
            error,
        }
    }
}
