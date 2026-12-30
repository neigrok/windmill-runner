use std::time::{Duration, SystemTime};

use thiserror::Error;
use tokio::task::JoinError;
use tokio::time::timeout;

use crate::credentials::{CredentialStore, CredentialsError, Token};
use crate::login::{Login, LoginError};
use crate::oauth::{OAuthError, OAuthServer};

#[derive(Debug, Error)]
pub enum SignInError {
    #[error("this Mac is not signed in to Windmill")]
    SignedOut,
    #[error(transparent)]
    OAuth(OAuthError),
    #[error(transparent)]
    Credentials(#[from] CredentialsError),
    #[error("the sign-in's renewal was broken off: {0}")]
    BrokenOff(#[from] JoinError),
}

// The person's sign-in: made in the browser, then the token that Windmill is called with, renewed when it runs out.
#[derive(Clone)]
pub struct SignIn {
    http: reqwest::Client,
    endpoint: String,
    store: CredentialStore,
}

impl SignIn {
    const LAST_CALL: Duration = Duration::from_secs(10);

    pub fn new(http: reqwest::Client, endpoint: &str, store: CredentialStore) -> SignIn {
        SignIn {
            http,
            endpoint: endpoint.to_owned(),
            store,
        }
    }

    // Whether there is one. Only Windmill knows whether it still holds.
    pub fn is_there(&self) -> bool {
        matches!(self.store.find(&self.endpoint), Ok(Some(_)))
    }

    pub async fn begin(&self) -> Result<Login, LoginError> {
        Login::new(self.http.clone(), &self.endpoint).await
    }

    pub async fn finish(&self, login: Login) -> Result<(), LoginError> {
        let credentials = login.finish().await?;
        let lock = self.store.lock().await?;

        Ok(self.store.save(&lock, &self.endpoint, &credentials)?)
    }

    pub async fn token(&self) -> Result<Token, SignInError> {
        let Some(credentials) = self.store.find(&self.endpoint)? else {
            return Err(SignInError::SignedOut);
        };
        if credentials.is_fresh(SystemTime::now()) {
            return Ok(credentials.access);
        }

        self.renew(&credentials.access).await
    }

    // Once for every runner: a refresh token brought twice would end the sign-in for all of them.
    // It goes on when nobody waits for it any more, because what it brings has to reach the disk.
    pub async fn renew(&self, spent: &Token) -> Result<Token, SignInError> {
        let sign_in = self.clone();
        let spent = spent.clone();

        let renewal = tokio::spawn(async move {
            let lock = sign_in.store.lock().await?;
            let Some(credentials) = sign_in.store.find(&sign_in.endpoint)? else {
                return Err(SignInError::SignedOut);
            };
            if credentials.access != spent {
                return Ok(credentials.access);
            }

            let renewal = OAuthServer::renew(&sign_in.http, &sign_in.endpoint, &credentials);
            let renewed = match renewal.await {
                Ok(renewed) => renewed,
                Err(OAuthError::Ended) => return Err(SignInError::SignedOut),
                Err(error) => return Err(SignInError::OAuth(error)),
            };
            sign_in.store.save(&lock, &sign_in.endpoint, &renewed)?;

            Ok(renewed.access)
        });
        renewal.await?
    }

    // Until no renewal is under way: whoever renews holds the lock.
    pub async fn settle(&self) {
        let _ = timeout(Self::LAST_CALL, self.store.lock()).await;
    }
}
