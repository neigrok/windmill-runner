use std::io;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use url::Url;
use uuid::Uuid;

use crate::credentials::{CredentialStore, CredentialsError};
use crate::last_page::LastPage;
use crate::oauth::{OAuthError, OAuthServer};

#[derive(Debug, Error)]
pub enum LoginError {
    #[error(transparent)]
    OAuth(#[from] OAuthError),
    #[error("the browser's answer could not be received: {0}")]
    Listening(#[from] io::Error),
    #[error("you said no in the browser, so nothing changed")]
    Declined,
    #[error("Windmill did not sign you in: {0}")]
    Refused(String),
    #[error("the sign-in could not be kept: {0}")]
    Unkept(#[from] CredentialsError),
}

// One sign-in: a person says yes in the browser, and the browser brings the answer back to this Mac.
pub struct Login {
    server: OAuthServer,
    endpoint: String,
    listener: TcpListener,
    client: String,
    redirect: String,
    verifier: String,
    state: String,
    url: Url,
}

impl Login {
    const BACK: &'static str = "/callback";
    // What Windmill sends back when the person says no.
    const DECLINED: &'static str = "access_denied";
    const PATIENCE: Duration = Duration::from_secs(2);

    pub async fn new(http: reqwest::Client, endpoint: &str) -> Result<Login, LoginError> {
        let server = OAuthServer::discover(http, endpoint).await?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let redirect = format!("http://{}{}", listener.local_addr()?, Self::BACK);
        let client = server.register(&redirect).await?;

        let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let state = Uuid::new_v4().simple().to_string();
        let url = server.authorize_url(&client, &redirect, &challenge, &state);

        Ok(Login {
            server,
            endpoint: endpoint.to_owned(),
            listener,
            client,
            redirect,
            verifier,
            state,
            url,
        })
    }

    // Where the person says yes.
    pub fn url(&self) -> &Url {
        &self.url
    }

    // The page comes last, so that it only says what is so.
    pub async fn finish(self, store: &CredentialStore) -> Result<(), LoginError> {
        loop {
            let (stream, _) = self.listener.accept().await?;
            let mut stream = BufReader::new(stream);

            // A browser also opens connections that it never uses.
            let mut line = String::new();
            let Ok(Ok(_)) = timeout(Self::PATIENCE, stream.read_line(&mut line)).await else {
                continue;
            };
            let asked = line.split(' ').nth(1).and_then(|target| self.url_of(target));
            let sent = |name: &str| {
                let asked = asked.as_ref().filter(|asked| asked.path() == Self::BACK)?;
                let (_, value) = asked.query_pairs().find(|(key, _)| key == name)?;
                Some(value.into_owned())
            };

            // Any page can send a browser here. Only this sign-in knows its state.
            if sent("state").as_ref() != Some(&self.state) {
                Self::answer(stream, LastPage::Unknown).await;
                continue;
            }

            let kept = match (sent("code"), sent("error")) {
                (Some(code), _) => self.keep(&code, store).await,
                (None, Some(error)) if error == Self::DECLINED => Err(LoginError::Declined),
                (None, Some(error)) => Err(LoginError::Refused(error)),
                (None, None) => Err(LoginError::Refused("no code came back".to_owned())),
            };
            let page = match &kept {
                Ok(()) => LastPage::SignedIn,
                Err(LoginError::Declined) => LastPage::Declined,
                Err(
                    LoginError::OAuth(_)
                    | LoginError::Listening(_)
                    | LoginError::Refused(_)
                    | LoginError::Unkept(_),
                ) => LastPage::Failed,
            };

            Self::answer(stream, page).await;
            return kept;
        }
    }

    async fn keep(&self, code: &str, store: &CredentialStore) -> Result<(), LoginError> {
        let exchange = self.server.exchange(&self.client, &self.redirect, code, &self.verifier);
        let credentials = exchange.await?;

        let lock = store.lock().await?;
        Ok(store.save(&lock, &self.endpoint, &credentials)?)
    }

    fn url_of(&self, target: &str) -> Option<Url> {
        Url::parse(&self.redirect).ok()?.join(target).ok()
    }

    // A browser that has gone away misses only its page.
    async fn answer(mut stream: BufReader<TcpStream>, page: LastPage) {
        // Reading the rest of the request first keeps the browser from seeing a reset.
        let mut rest = String::new();
        while let Ok(Ok(read)) = timeout(Self::PATIENCE, stream.read_line(&mut rest)).await {
            if read <= 2 {
                break;
            }
            rest.clear();
        }

        let _ = stream.write_all(page.response().as_bytes()).await;
        let _ = stream.shutdown().await;
    }
}
