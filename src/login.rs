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

use crate::credentials::{Credentials, CredentialsError};
use crate::oauth::{OAuthError, OAuthServer};

#[derive(Debug, Error)]
pub enum LoginError {
    #[error(transparent)]
    OAuth(#[from] OAuthError),
    #[error("the browser's answer could not be received: {0}")]
    Listening(#[from] io::Error),
    #[error("you were not signed in: {0}")]
    Declined(String),
    #[error("the sign-in could not be kept: {0}")]
    Unkept(#[from] CredentialsError),
}

// One sign-in: a person says yes in the browser, and the browser brings the answer back to this Mac.
pub struct Login {
    server: OAuthServer,
    listener: TcpListener,
    client: String,
    redirect: String,
    verifier: String,
    state: String,
    url: Url,
}

impl Login {
    const BACK: &'static str = "/callback";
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

    pub async fn finish(self) -> Result<Credentials, LoginError> {
        loop {
            let (stream, _) = self.listener.accept().await?;
            let mut stream = BufReader::new(stream);

            // A browser also opens connections that it never uses.
            let mut line = String::new();
            let Ok(Ok(_)) = timeout(Self::PATIENCE, stream.read_line(&mut line)).await else {
                continue;
            };
            let asked = line.split(' ').nth(1).and_then(|target| self.url_of(target));
            let Some(asked) = asked.filter(|asked| asked.path() == Self::BACK) else {
                Self::answer(stream, "404 Not Found", "There is nothing here.").await;
                continue;
            };
            let sent = |name: &str| {
                asked
                    .query_pairs()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value.into_owned())
            };

            // Any page can send a browser here. Only this sign-in knows its state.
            if sent("state").as_ref() != Some(&self.state) {
                Self::answer(
                    stream,
                    "400 Bad Request",
                    "This is not the sign-in's answer.",
                )
                .await;
                continue;
            }
            let Some(code) = sent("code") else {
                let reason = sent("error").unwrap_or_else(|| "no code came back".to_owned());
                Self::answer(stream, "200 OK", "Not signed in. You can close this page.").await;
                return Err(LoginError::Declined(reason));
            };

            let exchanged =
                self.server.exchange(&self.client, &self.redirect, &code, &self.verifier).await;
            let words = match exchanged {
                Ok(_) => "windmill-runner is signed in. You can close this page.",
                Err(_) => "That did not work. The terminal says why.",
            };
            Self::answer(stream, "200 OK", words).await;
            return Ok(exchanged?);
        }
    }

    fn url_of(&self, target: &str) -> Option<Url> {
        Url::parse(&self.redirect).ok()?.join(target).ok()
    }

    // A browser that has gone away misses only these words.
    async fn answer(mut stream: BufReader<TcpStream>, status: &str, words: &str) {
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{words}",
            words.len()
        );
        // Reading the rest of the request first keeps the browser from seeing a reset.
        let mut rest = String::new();
        while let Ok(Ok(read)) = timeout(Self::PATIENCE, stream.read_line(&mut rest)).await {
            if read <= 2 {
                break;
            }
            rest.clear();
        }
        let _ = stream.write_all(reply.as_bytes()).await;
        let _ = stream.shutdown().await;
    }
}
