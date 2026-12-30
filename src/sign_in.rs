use std::time::SystemTime;

use thiserror::Error;

use crate::credentials::{CredentialStore, CredentialsError, Token};
use crate::oauth::{OAuthError, OAuthServer};

#[derive(Debug, Error)]
pub enum SignInError {
    #[error("this Mac is not signed in to Windmill")]
    SignedOut,
    #[error(transparent)]
    OAuth(OAuthError),
    #[error(transparent)]
    Credentials(#[from] CredentialsError),
}

// The token the runner calls Windmill with, renewed when it runs out.
#[derive(Clone)]
pub struct SignIn {
    http: reqwest::Client,
    endpoint: String,
    store: CredentialStore,
}

impl SignIn {
    pub fn new(http: reqwest::Client, endpoint: &str, store: CredentialStore) -> SignIn {
        SignIn {
            http,
            endpoint: endpoint.to_owned(),
            store,
        }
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
    pub async fn renew(&self, spent: &Token) -> Result<Token, SignInError> {
        let lock = self.store.lock().await?;
        let Some(credentials) = self.store.find(&self.endpoint)? else {
            return Err(SignInError::SignedOut);
        };
        if credentials.access != *spent {
            return Ok(credentials.access);
        }

        let renewed = match OAuthServer::renew(&self.http, &self.endpoint, &credentials).await {
            Ok(renewed) => renewed,
            Err(OAuthError::Ended) => return Err(SignInError::SignedOut),
            Err(error) => return Err(SignInError::OAuth(error)),
        };
        self.store.save(&lock, &self.endpoint, &renewed)?;

        Ok(renewed.access)
    }
}
