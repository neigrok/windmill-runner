use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::RequestBuilder;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use thiserror::Error;
use url::Url;

use crate::credentials::{Credentials, Token};

#[derive(Debug, Error)]
pub enum OAuthError {
    #[error("Windmill's sign-in did not answer: {0}")]
    Unanswered(String),
    #[error("Windmill's sign-in refused: {0}")]
    Refused(String),
    #[error("the sign-in has ended")]
    Ended,
}

#[derive(Deserialize)]
struct ResourceIn {
    authorization_servers: Vec<Url>,
}

#[derive(Deserialize)]
struct ServerIn {
    authorization_endpoint: Url,
    token_endpoint: Url,
    registration_endpoint: Url,
}

#[derive(Deserialize)]
struct ClientIn {
    client_id: String,
}

#[derive(Deserialize)]
struct TokensIn {
    access_token: Token,
    refresh_token: Token,
    expires_in: u64,
}

#[derive(Default, Deserialize)]
struct RefusalIn {
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

// The doors through which a person lets the runner in, as the endpoint itself names them.
pub struct OAuthServer {
    http: reqwest::Client,
    endpoint: String,
    doors: ServerIn,
}

impl OAuthServer {
    // The runner only reads. What its agent may change is between the agent and Windmill.
    const SCOPE: &'static str = "roadmap:read";

    pub async fn discover(
        http: reqwest::Client,
        endpoint: &str,
    ) -> Result<OAuthServer, OAuthError> {
        let well_known = |url: &Url, name: &str| {
            let mut found = url.clone();
            found.set_path(&format!(
                "/.well-known/{name}{}",
                url.path().trim_end_matches('/')
            ));
            found
        };
        let url = Url::parse(endpoint).map_err(|error| OAuthError::Refused(error.to_string()))?;

        let resource: ResourceIn =
            Self::ask(http.get(well_known(&url, "oauth-protected-resource"))).await?;
        let Some(issuer) = resource.authorization_servers.first() else {
            return Err(OAuthError::Refused("it names no sign-in".to_owned()));
        };
        let doors = Self::ask(http.get(well_known(issuer, "oauth-authorization-server"))).await?;

        Ok(OAuthServer {
            http,
            endpoint: endpoint.to_owned(),
            doors,
        })
    }

    pub async fn register(&self, redirect: &str) -> Result<String, OAuthError> {
        let request = self.http.post(self.doors.registration_endpoint.clone()).json(&json!({
            "client_name": "windmill-runner",
            "redirect_uris": [redirect],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        }));
        let client: ClientIn = Self::ask(request).await?;

        Ok(client.client_id)
    }

    pub fn authorize_url(&self, client: &str, redirect: &str, challenge: &str, state: &str) -> Url {
        let mut url = self.doors.authorization_endpoint.clone();
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", client)
            .append_pair("redirect_uri", redirect)
            .append_pair("scope", Self::SCOPE)
            .append_pair("resource", &self.endpoint)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", state);

        url
    }

    pub async fn exchange(
        &self,
        client: &str,
        redirect: &str,
        code: &str,
        verifier: &str,
    ) -> Result<Credentials, OAuthError> {
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("redirect_uri", redirect),
            ("code", code),
            ("code_verifier", verifier),
            ("resource", &self.endpoint),
        ];
        let door = self.doors.token_endpoint.as_str();
        let tokens: TokensIn = Self::ask(self.http.post(door).form(&form)).await?;

        Ok(Self::credentials(client, door, tokens))
    }

    // A refresh token works once: what this answers has to be on disk before anything else.
    pub async fn renew(
        http: &reqwest::Client,
        endpoint: &str,
        spent: &Credentials,
    ) -> Result<Credentials, OAuthError> {
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", &spent.client),
            ("refresh_token", spent.refresh.as_str()),
            ("resource", endpoint),
        ];
        let door = &spent.token_endpoint;
        let tokens: TokensIn = Self::ask(http.post(door).form(&form)).await?;

        Ok(Self::credentials(&spent.client, door, tokens))
    }

    fn credentials(client: &str, token_endpoint: &str, tokens: TokensIn) -> Credentials {
        let expires_at = SystemTime::now() + Duration::from_secs(tokens.expires_in);
        let since_epoch = expires_at.duration_since(UNIX_EPOCH).unwrap_or_default();

        Credentials {
            client: client.to_owned(),
            token_endpoint: token_endpoint.to_owned(),
            access: tokens.access_token,
            refresh: tokens.refresh_token,
            expires_at_millis: u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX),
        }
    }

    async fn ask<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, OAuthError> {
        let unanswered = |error: reqwest::Error| OAuthError::Unanswered(error.to_string());

        let response = request.send().await.map_err(unanswered)?;
        let status = response.status();
        if status.is_client_error() {
            let refusal: RefusalIn = response.json().await.unwrap_or_default();
            if refusal.error == "invalid_grant" {
                return Err(OAuthError::Ended);
            }
            return Err(OAuthError::Refused(format!(
                "{status} {} {}",
                refusal.error, refusal.error_description
            )));
        }
        if !status.is_success() {
            return Err(OAuthError::Unanswered(format!("it said {status}")));
        }

        response.json().await.map_err(unanswered)
    }
}
