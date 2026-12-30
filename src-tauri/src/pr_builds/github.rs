//! O que passa pela rede: o transporte, trocável nos testes, e as respostas do GitHub.

use std::sync::LazyLock;
use std::time::Duration;

use reqwest::{Client, Method, redirect};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::OWNER_ID;

pub enum Body {
    Empty,
    Form(Vec<(&'static str, String)>),
    Json(Value),
}

pub struct Request {
    pub method: Method,
    pub url: String,
    pub token: Option<String>,
    pub body: Body,
    /// Tamanho máximo da resposta.
    pub limit: usize,
    pub timeout: Duration,
}

pub struct Response {
    pub status: u16,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json<T: for<'de> Deserialize<'de>>(&self) -> Option<T> {
        serde_json::from_slice(&self.body).ok()
    }
}

pub enum Failure {
    Network,
    TooBig,
}

pub trait Transport {
    async fn send(&self, request: Request) -> std::result::Result<Response, Failure>;
    async fn wait(&self, time: Duration);
}

/// Sem seguir redirecionamentos: o download é refeito sem o token.
static CLIENT: LazyLock<Option<Client>> = LazyLock::new(|| {
    Client::builder()
        .user_agent(concat!("Arcadia/", env!("CARGO_PKG_VERSION")))
        .redirect(redirect::Policy::none())
        .build()
        .ok()
});

pub struct Web;

impl Transport for Web {
    async fn send(&self, request: Request) -> std::result::Result<Response, Failure> {
        let client = CLIENT.as_ref().ok_or(Failure::Network)?;
        let api = request.url.starts_with(super::API);
        let mut builder = client
            .request(request.method, &request.url)
            .timeout(request.timeout);
        if api {
            builder = builder
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2026-03-10");
        } else {
            builder = builder.header("Accept", "application/json");
        }
        if let Some(token) = &request.token {
            builder = builder.bearer_auth(token);
        }
        builder = match request.body {
            Body::Empty => builder,
            Body::Form(fields) => builder.form(&fields),
            Body::Json(value) => builder.json(&value),
        };
        let mut response = builder.send().await.map_err(|_| Failure::Network)?;
        let status = response.status().as_u16();
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Network)? {
            if body.len() + chunk.len() > request.limit {
                return Err(Failure::TooBig);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Response {
            status,
            location,
            body,
        })
    }

    async fn wait(&self, time: Duration) {
        tokio::time::sleep(time).await;
    }
}

#[derive(Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// Segundos desde 1970; ausente se o token não vence.
    #[serde(default)]
    pub expires_at: Option<u64>,
}

pub enum Grant {
    Pending,
    SlowDown,
    Expired,
    Denied,
    Refused,
    Granted(Tokens),
}

/// A resposta de `login/oauth/access_token`. `None` se não der para entender.
pub fn grant(body: &[u8], now: u64) -> Option<Grant> {
    let value: Value = serde_json::from_slice(body).ok()?;
    if let Some(error) = value["error"].as_str() {
        return Some(match error {
            "authorization_pending" => Grant::Pending,
            "slow_down" => Grant::SlowDown,
            "expired_token" => Grant::Expired,
            "access_denied" => Grant::Denied,
            _ => Grant::Refused,
        });
    }
    Some(Grant::Granted(Tokens {
        access_token: value["access_token"].as_str()?.to_owned(),
        refresh_token: value["refresh_token"].as_str().map(str::to_owned),
        expires_at: value["expires_in"].as_u64().map(|secs| now + secs),
    }))
}

#[derive(Deserialize)]
pub struct User {
    pub id: u64,
}

#[derive(Deserialize)]
pub struct Repo {
    pub id: Option<u64>,
}

#[derive(Deserialize)]
pub struct Branch {
    #[serde(rename = "ref")]
    pub name: Option<String>,
    pub sha: Option<String>,
    pub repo: Option<Repo>,
}

#[derive(Deserialize)]
pub struct Pull {
    pub number: u32,
    pub state: Option<String>,
    pub title: Option<String>,
    pub draft: Option<bool>,
    pub updated_at: Option<String>,
    pub mergeable: Option<bool>,
    pub user: Option<User>,
    pub head: Option<Branch>,
    pub base: Option<Branch>,
}

impl Pull {
    /// Do dono e com a branch no próprio repositório. Campo faltando não vale.
    pub fn owned(&self) -> bool {
        let repo = |branch: &Option<Branch>| branch.as_ref()?.repo.as_ref()?.id;
        self.user.as_ref().is_some_and(|user| user.id == OWNER_ID)
            && repo(&self.head).is_some_and(|head| Some(head) == repo(&self.base))
    }
}

#[derive(Deserialize)]
pub struct Run {
    pub status: String,
    pub conclusion: Option<String>,
}

#[derive(Deserialize)]
pub struct Artifacts {
    pub artifacts: Vec<Artifact>,
}

#[derive(Deserialize)]
pub struct Artifact {
    pub id: u64,
    pub name: String,
    pub size_in_bytes: u64,
}

impl Artifact {
    /// O commit compilado, se o nome for `arcadia-teste-<40 hex>`.
    pub fn commit(&self) -> Option<&str> {
        self.name.strip_prefix("arcadia-teste-").filter(|sha| {
            sha.len() == 40 && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
    }
}
