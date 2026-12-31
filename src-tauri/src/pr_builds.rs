//! "Testar um PR", só da Arcádia Teste: o mantenedor entra com o GitHub, pede ao
//! workflow a build de um PR dele, e ela é baixada, decifrada e instalada.
//!
//! A build de um PR roda com a conta do Windows dele, sem isolamento. Nela
//! só dá para pedir de novo o mesmo PR ou voltar: outro PR se escolhe na develop.

mod crypto;
pub mod database;
mod files;
mod github;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::Method;
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

use crate::credentials::{self, SystemVault, Vault};
use crate::db::Database;
use crate::error::{Error, Result};
use crate::{local_build, update};
use files::Pending;
use github::{Body, Failure, Grant, Pull, Request, Response, Tokens, Transport, Web};

/// Identifica o GitHub App no login por código. É público, não é segredo: aparece na
/// página do cadastro do App, nas configurações de desenvolvedor do mantenedor.
const GITHUB_CLIENT_ID: &str = "Iv23li1apJK0Z924RPmq";
/// A conta `Collombaro`, a única que usa isto.
const OWNER_ID: u64 = 169511979;
const REPOSITORY: &str = "Collombaro/arcadia";
const WORKFLOW: &str = "test-build.yml";
const API: &str = "https://api.github.com";
const DEVICE_PAGE: &str = "https://github.com/login/device";

const TOKENS: &str = "github";
const BUILD_KEY: &str = "pr-build-key";
const POLL: Duration = Duration::from_secs(15);
const BUILD_LIMIT: u64 = 3 * 60 * 60;
const RENEW_BEFORE: u64 = 5 * 60;
const MAX_BUILD: usize = 100 * 1024 * 1024;
const MAX_JSON: usize = 20 * 1024 * 1024;
const REQUEST_TIME: Duration = Duration::from_secs(30);
const DOWNLOAD_TIME: Duration = Duration::from_secs(600);

const ONLY_TEST: &str = "Esta função só existe na Arcádia Teste.";
const NOT_REGISTERED: &str = "Falta cadastrar a Arcádia Teste no GitHub.";
const LOG_IN_AGAIN: &str = "Entre com o GitHub de novo.";
const NOT_OWNER: &str = "Esta conta do GitHub não pode usar esta função.";
const CODE_EXPIRED: &str = "O código do GitHub venceu. Peça outro.";
const LOGIN_DENIED: &str = "O login no GitHub foi recusado. Tente de novo.";
const NO_ANSWER: &str = "O GitHub não respondeu. Confira a internet e tente de novo.";
const BACK_FIRST: &str = "Volte para a develop antes de testar outro PR.";
const BUSY: &str = "Já existe uma build sendo preparada.";
const CHANGED: &str = "Este PR mudou. Atualize a lista e escolha de novo.";
const CLOSED: &str = "Este PR foi fechado. Atualize a lista.";
const CLOSED_HERE: &str = "Este PR foi fechado. Volte para a develop.";
const CHANGED_HERE: &str = "Este PR mudou. Tente de novo e, se continuar, volte para a develop.";
const CONFLICT: &str = "Este PR tem conflito com a develop. Resolva o conflito antes de testar.";
const CHECKING: &str = "O GitHub ainda está conferindo este PR. Tente de novo em um minuto.";
const NO_RETURN: &str =
    "Falta a build para voltar. Instale antes a develop mais nova, no começo da lista.";
const BUILD_FAILED: &str = "A compilação falhou no GitHub.";
const BROKEN: &str = "A build baixada está incompleta ou estragada. Tente de novo.";
const RETURN_GONE: &str = "A build para voltar não está mais neste PC. Copie uma build da develop para a pasta Arcadia-Teste-builds.";
const REFUSED: &str =
    "O GitHub recusou o pedido. Confira se a Arcádia Teste está instalada no repositório.";
const NOT_YOURS: &str = "Só dá para testar PRs seus, com a branch no próprio repositório.";

fn action(message: &str) -> Error {
    Error::Action(message.into())
}

fn parse_pr(value: Option<&str>) -> Option<u32> {
    value?.parse().ok().filter(|number| *number > 0)
}

/// O PR desta build; `None` na develop e fora da Arcádia Teste.
pub fn running() -> Option<u32> {
    if cfg!(feature = "clean") {
        parse_pr(option_env!("ARCADIA_TEST_PR"))
    } else {
        None
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Login {
    Out,
    Waiting,
    In,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Building,
    Downloading,
    Ready,
    Failed,
}

#[derive(Serialize)]
pub struct BuildView {
    number: u32,
    title: String,
    phase: Phase,
    error: Option<String>,
    auto: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrState {
    available: bool,
    configured: bool,
    running: Option<u32>,
    recreated: bool,
    login: Login,
    login_code: Option<String>,
    error: Option<String>,
    build: Option<BuildView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    number: u32,
    title: String,
    draft: bool,
    head_sha: String,
    updated_at: String,
}

/// Uma espera pelo login, a rodar em segundo plano.
pub struct LoginWait {
    generation: u64,
    device_code: String,
    interval: u64,
    expires_in: u64,
}

struct Failed {
    number: u32,
    title: String,
    run_id: u64,
    error: &'static str,
    auto: bool,
}

/// O que não vai para o disco. O mesmo cadeado protege o `estado.json`.
#[derive(Default)]
struct Memory {
    /// Muda a cada login ou saída: uma espera antiga não grava mais nada.
    generation: u64,
    code: Option<String>,
    login_error: Option<&'static str>,
    failed: Option<Failed>,
    downloading: Option<u64>,
    /// Por que a build pronta ainda não foi instalada.
    blocked: Option<String>,
    /// O app está disparando um pedido por conta própria.
    asking: bool,
    /// A execução que o app mandou acompanhar nesta abertura.
    following: Option<u64>,
}

/// Desmarca `asking` em qualquer saída.
struct Asking<'a>(&'a Mutex<Memory>);

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).asking = false;
    }
}

pub struct Service<T, V> {
    net: T,
    vault: V,
    /// `<dados>/pr-teste`.
    root: PathBuf,
    /// A pasta de builds, na Área de Trabalho.
    folder: PathBuf,
    test_app: bool,
    running: Option<u32>,
    recreated: bool,
    commit: &'static str,
    client_id: &'static str,
    memory: Mutex<Memory>,
    /// Uma leitura ou renovação do login de cada vez.
    auth: tokio::sync::Mutex<()>,
    requesting: tokio::sync::Mutex<()>,
}

pub type PrBuilds = Service<Web, SystemVault>;
pub type Shared = Arc<PrBuilds>;

pub fn new(data: &Path, folder: PathBuf, recreated: bool) -> Shared {
    Arc::new(Service::with(
        Web,
        SystemVault,
        data.join("pr-teste"),
        folder,
        cfg!(feature = "clean"),
        running(),
        recreated,
        env!("ARCADIA_COMMIT"),
        GITHUB_CLIENT_ID,
    ))
}

impl<T: Transport, V: Vault> Service<T, V> {
    #[allow(clippy::too_many_arguments)]
    fn with(
        net: T,
        vault: V,
        root: PathBuf,
        folder: PathBuf,
        test_app: bool,
        running: Option<u32>,
        recreated: bool,
        commit: &'static str,
        client_id: &'static str,
    ) -> Self {
        Self {
            net,
            vault,
            root,
            folder,
            test_app,
            running,
            recreated,
            commit,
            client_id,
            memory: Mutex::default(),
            auth: tokio::sync::Mutex::default(),
            requesting: tokio::sync::Mutex::default(),
        }
    }

    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn require_test_app(&self) -> Result<()> {
        if self.test_app {
            Ok(())
        } else {
            Err(action(ONLY_TEST))
        }
    }

    fn require_develop(&self) -> Result<()> {
        self.require_test_app()?;
        match self.running {
            Some(_) => Err(action(BACK_FIRST)),
            None => Ok(()),
        }
    }

    fn require_github(&self) -> Result<()> {
        self.require_test_app()?;
        if self.client_id.is_empty() {
            return Err(action(NOT_REGISTERED));
        }
        Ok(())
    }

    pub fn state(&self) -> Result<PrState> {
        let mut state = PrState {
            available: self.test_app,
            configured: false,
            running: None,
            recreated: false,
            login: Login::Out,
            login_code: None,
            error: None,
            build: None,
        };
        if !self.test_app {
            return Ok(state);
        }
        state.configured = !self.client_id.is_empty();
        state.running = self.running;
        state.recreated = self.recreated;
        let memory = self.memory();
        let logged_in = match self.vault.get(TOKENS) {
            Ok(token) => state.configured && token.is_some(),
            // O botão de voltar não pode depender do cofre.
            Err(_) if self.running.is_some() => false,
            Err(e) => return Err(e),
        };
        state.login_code = memory.code.clone();
        state.login = if memory.code.is_some() {
            Login::Waiting
        } else if logged_in {
            Login::In
        } else {
            Login::Out
        };
        state.error = memory.login_error.map(str::to_owned);
        state.build = match (files::load(&self.root).pending, &memory.failed) {
            (Some(pending), _) => {
                let (phase, error) = if pending.ready {
                    (Phase::Ready, memory.blocked.clone())
                } else if memory.downloading == Some(pending.run_id) {
                    (Phase::Downloading, None)
                } else {
                    (Phase::Building, None)
                };
                Some(BuildView {
                    number: pending.number,
                    title: pending.title,
                    phase,
                    error,
                    auto: pending.auto,
                })
            }
            (None, Some(failed)) => Some(BuildView {
                number: failed.number,
                title: failed.title.clone(),
                phase: Phase::Failed,
                error: Some(failed.error.into()),
                auto: failed.auto,
            }),
            (None, None) => None,
        };
        Ok(state)
    }

    pub fn folder_build(&self) -> Option<String> {
        if !self.test_app {
            return None;
        }
        files::load(&self.root).folder_build
    }

    // Login

    async fn post_login(&self, url: &str, body: Vec<(&'static str, String)>) -> Result<Response> {
        let request = Request {
            method: Method::POST,
            url: url.into(),
            token: None,
            body: Body::Form(body),
            limit: MAX_JSON,
            timeout: REQUEST_TIME,
        };
        match self.net.send(request).await {
            Ok(response) if response.status < 500 => Ok(response),
            _ => Err(action(NO_ANSWER)),
        }
    }

    /// Pede o código. A espera pela autorização fica com quem chamou.
    pub async fn login(&self) -> Result<Option<LoginWait>> {
        self.require_github()?;
        let generation = {
            let mut memory = self.memory();
            if memory.code.is_some() {
                return Ok(None);
            }
            memory.generation += 1;
            memory.login_error = None;
            memory.generation
        };
        let response = self
            .post_login(
                "https://github.com/login/device/code",
                vec![("client_id", self.client_id.into())],
            )
            .await?;
        let device: github::DeviceCode = response.json().ok_or_else(|| action(LOGIN_DENIED))?;
        let mut memory = self.memory();
        if memory.generation != generation {
            return Ok(None);
        }
        memory.code = Some(device.user_code);
        Ok(Some(LoginWait {
            generation,
            device_code: device.device_code,
            interval: device.interval,
            expires_in: device.expires_in,
        }))
    }

    pub async fn wait_login(&self, wait: LoginWait) {
        let error = self.authorize(&wait).await.err();
        let mut memory = self.memory();
        if memory.generation == wait.generation {
            memory.code = None;
            memory.login_error = error;
        }
    }

    async fn authorize(&self, wait: &LoginWait) -> std::result::Result<(), &'static str> {
        let mut interval = wait.interval.max(1);
        let mut waited = 0;
        let tokens = loop {
            self.net.wait(Duration::from_secs(interval)).await;
            waited += interval;
            if self.memory().generation != wait.generation {
                return Ok(());
            }
            let body = vec![
                ("client_id", self.client_id.into()),
                ("device_code", wait.device_code.clone()),
                (
                    "grant_type",
                    "urn:ietf:params:oauth:grant-type:device_code".into(),
                ),
            ];
            let url = "https://github.com/login/oauth/access_token";
            // Sem internet por um instante, tenta de novo até o código vencer.
            let answer = self.post_login(url, body).await.ok();
            match answer.and_then(|response| github::grant(&response.body, now())) {
                None | Some(Grant::Pending) => {}
                Some(Grant::SlowDown) => interval += 5,
                Some(Grant::Expired) => return Err(CODE_EXPIRED),
                Some(Grant::Denied | Grant::Refused) => return Err(LOGIN_DENIED),
                Some(Grant::Granted(tokens)) => break tokens,
            }
            if waited >= wait.expires_in {
                return Err(CODE_EXPIRED);
            }
        };
        let request = api_request(Method::GET, "/user", &tokens.access_token, Body::Empty);
        let user: github::User = match self.net.send(request).await {
            Ok(response) if response.ok() => response.json().ok_or(NO_ANSWER)?,
            _ => return Err(NO_ANSWER),
        };
        if user.id != OWNER_ID {
            return Err(NOT_OWNER);
        }
        let _auth = self.auth.lock().await;
        if self.memory().generation == wait.generation {
            self.store(&tokens).map_err(|_| LOGIN_DENIED)?;
        }
        Ok(())
    }

    fn store(&self, tokens: &Tokens) -> Result<()> {
        let text = serde_json::to_string(tokens).map_err(std::io::Error::from)?;
        credentials::save(&self.vault, TOKENS, &text)
    }

    fn stored(&self) -> Result<Option<Tokens>> {
        match credentials::load(&self.vault, TOKENS) {
            Ok(text) => Ok(text.and_then(|text| serde_json::from_str(&text).ok())),
            Err(Error::CorruptCredential) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn forget(&self) -> Result<Error> {
        credentials::delete(&self.vault, TOKENS)?;
        Ok(action(LOG_IN_AGAIN))
    }

    pub async fn logout(&self) -> Result<()> {
        self.require_test_app()?;
        {
            let mut memory = self.memory();
            memory.generation += 1;
            memory.code = None;
            memory.login_error = None;
        }
        let _auth = self.auth.lock().await;
        credentials::delete(&self.vault, TOKENS)
    }

    /// O token de acesso, renovado se estiver para vencer.
    async fn token(&self) -> Result<String> {
        let _auth = self.auth.lock().await;
        let Some(tokens) = self.stored()? else {
            return Err(self.forget()?);
        };
        if tokens
            .expires_at
            .is_none_or(|at| at >= now() + RENEW_BEFORE)
        {
            return Ok(tokens.access_token);
        }
        let Some(refresh) = tokens.refresh_token else {
            return Err(self.forget()?);
        };
        let body = vec![
            ("client_id", self.client_id.into()),
            ("grant_type", "refresh_token".into()),
            ("refresh_token", refresh),
        ];
        let url = "https://github.com/login/oauth/access_token";
        let response = self.post_login(url, body).await?;
        match github::grant(&response.body, now()) {
            Some(Grant::Granted(new)) => {
                self.store(&new)?;
                Ok(new.access_token)
            }
            Some(_) => Err(self.forget()?),
            None if matches!(response.status, 400 | 401) => Err(self.forget()?),
            None => Err(action(NO_ANSWER)),
        }
    }

    // API

    /// Uma chamada autenticada. O status, fora o 401, fica com quem chamou.
    async fn call(&self, method: Method, path: &str, body: Body) -> Result<Response> {
        let token = self.token().await?;
        let response = self
            .net
            .send(api_request(method, path, &token, body))
            .await
            .map_err(|_| action(NO_ANSWER))?;
        if response.status == 401 {
            let _auth = self.auth.lock().await;
            // Se outro já renovou, o login novo fica.
            if self.stored()?.is_some_and(|t| t.access_token == token) {
                return Err(self.forget()?);
            }
            return Err(action(LOG_IN_AGAIN));
        }
        Ok(response)
    }

    async fn get<D: for<'de> serde::Deserialize<'de>>(&self, path: &str) -> Result<D> {
        let response = self.call(Method::GET, path, Body::Empty).await?;
        check(&response)?;
        response.json().ok_or_else(|| action(NO_ANSWER))
    }

    async fn pull(&self, number: u32) -> Result<Pull> {
        self.get(&format!("/repos/{REPOSITORY}/pulls/{number}"))
            .await
    }

    pub async fn list(&self) -> Result<Vec<PullRequest>> {
        self.require_develop()?;
        self.require_github()?;
        let path = format!("/repos/{REPOSITORY}/pulls?state=open&base=develop&per_page=100");
        let pulls: Vec<Pull> = self.get(&path).await?;
        let list: Vec<PullRequest> = pulls
            .into_iter()
            .filter(Pull::owned)
            .filter_map(|pull| {
                Some(PullRequest {
                    number: pull.number,
                    title: pull.title.unwrap_or_default(),
                    draft: pull.draft.unwrap_or(false),
                    head_sha: pull.head?.sha?,
                    updated_at: pull.updated_at.unwrap_or_default(),
                })
            })
            .collect();
        let listed: Vec<u32> = list.iter().map(|pull| pull.number).collect();
        self.clean_databases(&listed).await;
        Ok(list)
    }

    /// Apaga o banco dos PRs fechados ou juntados. Na dúvida, fica.
    async fn clean_databases(&self, listed: &[u32]) {
        let dir = self.root.join("bancos");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !name.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Ok(number) = name.parse::<u32>() else {
                continue;
            };
            if listed.contains(&number) {
                continue;
            }
            if let Ok(pull) = self.pull(number).await
                && pull.state.as_deref() == Some("closed")
                && let Err(e) = std::fs::remove_dir_all(entry.path())
            {
                crate::logs::error("limpeza do banco de um PR", &e.to_string());
            }
        }
    }

    // Pedido

    /// Na build de um PR, só ele mesmo.
    fn require_allowed(&self, number: u32) -> Result<()> {
        match self.running {
            Some(running) if running != number => Err(action(BACK_FIRST)),
            _ => Ok(()),
        }
    }

    /// Garante como voltar para a develop. Na build de um PR vale o instalador que já
    /// existe: a build que roda nunca toma o lugar dele.
    fn require_way_back(&self) -> Result<()> {
        if self.running.is_none() {
            return if files::ensure_return(&self.root, &self.folder, self.commit)? {
                Ok(())
            } else {
                Err(action(NO_RETURN))
            };
        }
        match files::load(&self.root).back {
            Some(back) if files::intact(&self.folder, &back) => Ok(()),
            _ => Err(action(RETURN_GONE)),
        }
    }

    /// Confere o PR e devolve o título e o commit a compilar: o que foi visto na tela
    /// ou, sem ele, o mais novo.
    async fn check_pull(&self, number: u32, seen: Option<&str>) -> Result<(String, String)> {
        let mut expected = seen.map(str::to_owned);
        for attempt in 1..=5 {
            let pull = self.pull(number).await?;
            if !pull.owned() {
                return Err(action(NOT_YOURS));
            }
            if pull.state.as_deref() != Some("open") {
                return Err(action(if self.running.is_some() {
                    CLOSED_HERE
                } else {
                    CLOSED
                }));
            }
            let base = pull.base.as_ref().and_then(|b| b.name.as_deref());
            let head = pull.head.as_ref().and_then(|b| b.sha.clone());
            let expected = expected.get_or_insert_with(|| head.clone().unwrap_or_default());
            if base != Some("develop") || head.as_ref() != Some(expected) {
                return Err(action(if self.running.is_some() {
                    CHANGED_HERE
                } else {
                    CHANGED
                }));
            }
            match pull.mergeable {
                Some(true) => return Ok((pull.title.unwrap_or_default(), expected.clone())),
                Some(false) => return Err(action(CONFLICT)),
                None if attempt < 5 => self.net.wait(Duration::from_secs(2)).await,
                None => {}
            }
        }
        Err(action(CHECKING))
    }

    /// Dispara o workflow e devolve a execução a acompanhar. Sem `head_sha`, vale o
    /// commit mais novo do PR.
    pub async fn request(&self, number: u32, head_sha: Option<&str>) -> Result<u64> {
        self.wait_app_request().await;
        self.ask(number, head_sha, false).await
    }

    /// Se o app está disparando um pedido, espera terminar: o usuário não vê `BUSY`
    /// por causa dele.
    pub async fn wait_app_request(&self) {
        let asking = self.memory().asking;
        if asking {
            drop(self.requesting.lock().await);
        }
    }

    /// Um pedido do app dá lugar ao novo; o do usuário, não.
    async fn ask(&self, number: u32, head_sha: Option<&str>, auto: bool) -> Result<u64> {
        self.require_github()?;
        self.require_allowed(number)?;
        let (_asking, _requesting) = {
            // Juntos, para quem espera nunca ver o cadeado preso sem a marca.
            let mut memory = self.memory();
            let requesting = self.requesting.try_lock().map_err(|_| action(BUSY))?;
            memory.asking = auto;
            (auto.then(|| Asking(&self.memory)), requesting)
        };
        {
            let mut memory = self.memory();
            let pending = files::load(&self.root).pending;
            if pending.as_ref().is_some_and(|p| !p.auto) {
                return Err(action(BUSY));
            }
            memory.failed = None;
            if pending.is_none() {
                memory.blocked = None;
                memory.downloading = None;
            }
        }
        let user: github::User = self.get("/user").await?;
        if user.id != OWNER_ID {
            return Err(action(NOT_OWNER));
        }
        let (title, head_sha) = if number == 0 {
            (String::new(), "0".repeat(40))
        } else {
            {
                let _memory = self.memory();
                self.require_way_back()?;
            }
            self.check_pull(number, head_sha).await?
        };
        let replaced = {
            let mut memory = self.memory();
            let mut saved = files::load(&self.root);
            match &saved.pending {
                // O usuário pode tê-lo assumido durante as conferências.
                Some(pending) if !pending.auto => return Err(action(BUSY)),
                Some(_) => {
                    memory.blocked = None;
                    memory.downloading = None;
                    self.discard(&mut saved)?
                }
                None => None,
            }
        };
        if let Some(old) = replaced.filter(|pending| !pending.ready) {
            self.cancel_run(old.run_id).await;
        }
        let (private, public) = crypto::new_keys().ok_or_else(|| action(NO_ANSWER))?;
        credentials::save(&self.vault, BUILD_KEY, &STANDARD.encode(private))?;
        let started = self
            .dispatch(number, &head_sha, &STANDARD.encode(public))
            .await
            .and_then(|run_id| {
                let mut memory = self.memory();
                let mut saved = files::load(&self.root);
                saved.pending = Some(Pending {
                    number,
                    title,
                    run_id,
                    requested_at: now(),
                    ready: false,
                    commit: None,
                    auto,
                });
                files::save(&self.root, &saved)?;
                if auto {
                    memory.following = Some(run_id);
                }
                Ok(run_id)
            });
        if started.is_err() {
            credentials::delete(&self.vault, BUILD_KEY)?;
        }
        started
    }

    async fn dispatch(&self, number: u32, head_sha: &str, public_key: &str) -> Result<u64> {
        let path = format!("/repos/{REPOSITORY}/actions/workflows/{WORKFLOW}/dispatches");
        let body = json!({
            "ref": "main",
            "inputs": { "pr": number.to_string(), "head_sha": head_sha, "public_key": public_key },
        });
        let response = self.call(Method::POST, &path, Body::Json(body)).await?;
        check(&response)?;
        response
            .json::<serde_json::Value>()
            .and_then(|value| value["workflow_run_id"].as_u64())
            .ok_or_else(|| action(REFUSED))
    }

    // Develop nova

    /// `Some(true)` se a develop tem commits que `base` não tem; `None` se não deu
    /// para saber.
    async fn develop_ahead_of(&self, base: &str) -> Option<bool> {
        if base.is_empty() || !base.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        // Sem token: o repositório é público e o do App não lê o conteúdo.
        let request = Request {
            method: Method::GET,
            url: format!("{API}/repos/{REPOSITORY}/compare/{base}...develop?per_page=1"),
            token: None,
            body: Body::Empty,
            limit: MAX_JSON,
            timeout: REQUEST_TIME,
        };
        let response = self.net.send(request).await.ok()?;
        if response.status == 404 {
            return Some(false);
        }
        if !response.ok() {
            return None;
        }
        match response.json::<serde_json::Value>()?["status"].as_str()? {
            "ahead" => Some(true),
            "identical" | "behind" | "diverged" => Some(false),
            _ => None,
        }
    }

    /// Pede a build da develop se ela andou. Devolve a execução a acompanhar.
    async fn prepare_develop(&self) -> Result<Option<u64>> {
        if !self.test_app || self.running.is_some() || self.client_id.is_empty() {
            return Ok(None);
        }
        {
            let _auth = self.auth.lock().await;
            if self.stored()?.is_none() {
                return Ok(None);
            }
        }
        let pending = {
            let _memory = self.memory();
            files::load(&self.root).pending
        };
        if pending.as_ref().is_some_and(|p| !p.auto) {
            return Ok(None);
        }
        match self.develop_ahead_of(self.commit).await {
            Some(true) => {}
            Some(false) => {
                if let Some(pending) = pending
                    && let Some(old) = self.discard_auto(pending.run_id)?
                    && !old.ready
                {
                    self.cancel_run(old.run_id).await;
                }
                return Ok(None);
            }
            None => return Ok(None),
        }
        if let Some(pending) = pending {
            if pending.ready {
                let built = pending.commit.unwrap_or_default();
                if self.develop_ahead_of(&built).await != Some(true) {
                    return Ok(None);
                }
            } else if now().saturating_sub(pending.requested_at) < BUILD_LIMIT {
                return Ok(self.follow_auto(pending.run_id));
            }
        }
        self.ask(0, None, true).await.map(Some)
    }

    /// Marca o pedido do app como acompanhado, se ainda for o mesmo.
    fn follow_auto(&self, run_id: u64) -> Option<u64> {
        let mut memory = self.memory();
        let same = files::load(&self.root)
            .pending
            .is_some_and(|p| p.run_id == run_id && p.auto);
        if same {
            memory.following = Some(run_id);
        }
        same.then_some(run_id)
    }

    /// Descarta o pedido do app, se ainda for o mesmo.
    fn discard_auto(&self, run_id: u64) -> Result<Option<Pending>> {
        let mut memory = self.memory();
        let mut saved = files::load(&self.root);
        if saved
            .pending
            .as_ref()
            .is_none_or(|p| p.run_id != run_id || !p.auto)
        {
            return Ok(None);
        }
        memory.blocked = None;
        self.discard(&mut saved)
    }

    /// "Develop mais nova" com um pedido do app: `None` se não há um, `true` se ele
    /// está pronto e `false` se passou a se instalar ao terminar. Um que ninguém
    /// acompanha não serve: `None`, e o novo pedido o substitui.
    pub fn adopt_develop(&self) -> Result<Option<bool>> {
        self.require_test_app()?;
        if self.running.is_some() {
            return Ok(None);
        }
        let memory = self.memory();
        let mut saved = files::load(&self.root);
        let Some(pending) = saved.pending.as_mut().filter(|p| p.auto && p.number == 0) else {
            return Ok(None);
        };
        if pending.ready {
            return Ok(Some(true));
        }
        if memory.following != Some(pending.run_id) {
            return Ok(None);
        }
        pending.auto = false;
        files::save(&self.root, &saved)?;
        Ok(Some(false))
    }

    // Acompanhamento

    /// O pedido desta execução, se ainda vale e não está pronto.
    fn waiting_for(&self, run_id: u64) -> Option<Pending> {
        let _memory = self.memory();
        files::load(&self.root)
            .pending
            .filter(|pending| pending.run_id == run_id && !pending.ready)
    }

    /// Espera a execução, baixa a build e, se o usuário a pediu, tenta instalar uma vez.
    pub async fn follow(&self, run_id: u64, install: impl FnOnce() -> Result<()>) {
        loop {
            let Some(pending) = self.waiting_for(run_id) else {
                return;
            };
            match self.step(&pending).await {
                Ok(true) => break,
                Ok(false) => {
                    if now().saturating_sub(pending.requested_at) >= BUILD_LIMIT {
                        return self.fail(run_id, BUILD_FAILED, false);
                    }
                }
                // `BUILD_FAILED` aqui é a execução que terminou sem sucesso no GitHub.
                Err(message) => return self.fail(run_id, message, message == BUILD_FAILED),
            }
            self.net.wait(POLL).await;
        }
        let asked = {
            let _memory = self.memory();
            files::load(&self.root)
                .pending
                .is_some_and(|p| p.run_id == run_id && !p.auto)
        };
        if asked && let Err(e) = install() {
            self.memory().blocked = Some(e.to_string());
        }
    }

    /// `true` quando a build está pronta, `false` para tentar mais tarde e erro
    /// quando não adianta.
    async fn step(&self, pending: &Pending) -> std::result::Result<bool, &'static str> {
        let base = format!("/repos/{REPOSITORY}/actions");
        let path = format!("{base}/runs/{}", pending.run_id);
        let Ok(run) = self.get::<github::Run>(&path).await else {
            return Ok(false);
        };
        if run.status != "completed" {
            return Ok(false);
        }
        if run.conclusion.as_deref() != Some("success") {
            return Err(BUILD_FAILED);
        }
        self.memory().downloading = Some(pending.run_id);
        let Ok(found) = self
            .get::<github::Artifacts>(&format!("{path}/artifacts"))
            .await
        else {
            return Ok(false);
        };
        let mut builds = found
            .artifacts
            .iter()
            .filter_map(|artifact| Some((artifact, artifact.commit()?)));
        let (Some((artifact, commit)), None) = (builds.next(), builds.next()) else {
            return Err(BROKEN);
        };
        if artifact.size_in_bytes > MAX_BUILD as u64 {
            return Err(BROKEN);
        }
        let Some(zip) = self.download(&base, artifact.id).await? else {
            return Ok(false);
        };
        let private: [u8; 32] = credentials::load(&self.vault, BUILD_KEY)
            .ok()
            .flatten()
            .and_then(|text| STANDARD.decode(text).ok())
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(BROKEN)?;
        let installer = crypto::unzip(&zip, MAX_BUILD)
            .and_then(|data| crypto::decrypt(&data, private, pending.number, commit))
            .ok_or(BROKEN)?;
        self.keep(pending.run_id, commit, &installer)
            .map_err(|_| BROKEN)
    }

    /// `None` se a internet falhou. O endereço assinado é pedido sem o token.
    async fn download(
        &self,
        base: &str,
        artifact: u64,
    ) -> std::result::Result<Option<Vec<u8>>, &'static str> {
        let path = format!("{base}/artifacts/{artifact}/zip");
        let Ok(redirect) = self.call(Method::GET, &path, Body::Empty).await else {
            return Ok(None);
        };
        if redirect.status >= 500 {
            return Ok(None);
        }
        let url = redirect
            .location
            .filter(|url| url.starts_with("https://"))
            .ok_or(BROKEN)?;
        let request = Request {
            method: Method::GET,
            url,
            token: None,
            body: Body::Empty,
            limit: MAX_BUILD,
            timeout: DOWNLOAD_TIME,
        };
        match self.net.send(request).await {
            Ok(response) if response.ok() => Ok(Some(response.body)),
            Ok(response) if response.status >= 500 => Ok(None),
            Ok(_) | Err(Failure::TooBig) => Err(BROKEN),
            Err(Failure::Network) => Ok(None),
        }
    }

    /// Grava o instalador e apaga a chave. `false` se o pedido foi cancelado.
    fn keep(&self, run_id: u64, commit: &str, installer: &[u8]) -> Result<bool> {
        let mut memory = self.memory();
        let mut saved = files::load(&self.root);
        let Some(pending) = saved.pending.as_mut().filter(|p| p.run_id == run_id) else {
            return Ok(false);
        };
        files::write(&self.root.join(files::INSTALLER), installer)?;
        pending.ready = true;
        pending.commit = Some(commit.to_owned());
        // A chave sai antes de qualquer instalação.
        credentials::delete(&self.vault, BUILD_KEY)?;
        files::save(&self.root, &saved)?;
        memory.downloading = None;
        Ok(true)
    }

    /// Esquece o pedido, a chave e o instalador.
    fn discard(&self, saved: &mut files::Saved) -> Result<Option<Pending>> {
        let pending = saved.pending.take();
        files::save(&self.root, saved)?;
        credentials::delete(&self.vault, BUILD_KEY)?;
        let _ = std::fs::remove_file(self.root.join(files::INSTALLER));
        Ok(pending)
    }

    /// Do que o app pediu sozinho, só a falha da compilação no GitHub aparece.
    fn fail(&self, run_id: u64, error: &'static str, on_github: bool) {
        let mut memory = self.memory();
        let mut saved = files::load(&self.root);
        if saved.pending.as_ref().is_none_or(|p| p.run_id != run_id) {
            return;
        }
        memory.downloading = None;
        let pending = saved.pending.clone().unwrap_or_default();
        if let Err(e) = self.discard(&mut saved) {
            crate::logs::error("build de um PR", &e.to_string());
        }
        if pending.auto && !on_github {
            crate::logs::error("build da develop", error);
            return;
        }
        memory.failed = Some(Failed {
            number: pending.number,
            title: pending.title,
            run_id,
            error,
            auto: pending.auto,
        });
    }

    pub async fn cancel(&self) -> Result<()> {
        self.require_test_app()?;
        let pending = {
            let mut memory = self.memory();
            memory.failed = None;
            // Um pedido sendo disparado já pôs a chave no cofre: o que se fecha aqui
            // é uma falha antiga, e o novo fica como está.
            let Ok(_idle) = self.requesting.try_lock() else {
                return Ok(());
            };
            memory.blocked = None;
            memory.downloading = None;
            self.discard(&mut files::load(&self.root))?
        };
        if let Some(pending) = pending {
            self.cancel_run(pending.run_id).await;
        }
        Ok(())
    }

    /// Sem resposta do GitHub, o cancelamento no PC vale mesmo assim.
    async fn cancel_run(&self, run_id: u64) {
        let path = format!("/repos/{REPOSITORY}/actions/runs/{run_id}/cancel");
        let _ = self.call(Method::POST, &path, Body::Empty).await;
    }

    /// A execução do pedido guardado, para saber se ele mudou.
    fn pending_run(&self) -> Option<u64> {
        let _memory = self.memory();
        files::load(&self.root).pending.map(|p| p.run_id)
    }

    // Instalação

    pub fn ready(&self) -> Result<bool> {
        self.require_test_app()?;
        let _memory = self.memory();
        Ok(files::load(&self.root).pending.is_some_and(|p| p.ready))
    }

    /// Abre o instalador pronto. O pedido só é esquecido se ele abriu.
    fn open_pending(&self, open: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let _memory = self.memory();
        let mut saved = files::load(&self.root);
        let Some(pending) = saved.pending.clone().filter(|p| p.ready) else {
            return Err(action(BROKEN));
        };
        self.require_allowed(pending.number)?;
        // Desde o pedido a develop pode ter mudado: a volta é para a que roda agora.
        if pending.number != 0 {
            self.require_way_back()?;
            saved = files::load(&self.root);
        }
        let installer = self.root.join(files::INSTALLER);
        let Ok(bytes) = std::fs::read(&installer) else {
            self.discard(&mut saved)?;
            return Err(action(BROKEN));
        };
        // A develop mais nova passa a ser para onde se volta.
        if pending.number == 0 {
            files::write(&self.folder.join(files::RETURN_FILE), &bytes)?;
            saved.back = Some(files::Return {
                commit: pending.commit.unwrap_or_default(),
                sha256: local_build::sha256_hex(&bytes),
            });
            files::save(&self.root, &saved)?;
        }
        open(&installer)?;
        saved.pending = None;
        files::save(&self.root, &saved)
    }

    /// Abre um instalador da develop. Na build de um PR, o pedido em andamento sai
    /// junto: senão a develop o retomaria e instalaria o PR de novo sozinha. O que o
    /// app pediu sozinho sai sempre: ficou para trás.
    pub fn open_develop(&self, open: impl FnOnce() -> Result<()>) -> Result<()> {
        // Um pedido no meio do caminho seria gravado depois de esquecido.
        let _idle = self.requesting.try_lock().map_err(|_| action(BUSY))?;
        let _memory = self.memory();
        open()?;
        let mut saved = files::load(&self.root);
        if saved
            .pending
            .as_ref()
            .is_some_and(|p| self.running.is_some() || p.auto)
            && let Err(e) = self.discard(&mut saved)
        {
            crate::logs::error("build de um PR", &e.to_string());
        }
        Ok(())
    }

    fn open_return(&self, open: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        self.open_develop(|| {
            if !files::load(&self.root)
                .back
                .is_some_and(|back| files::intact(&self.folder, &back))
            {
                return Err(action(RETURN_GONE));
            }
            open(&self.folder.join(files::RETURN_FILE))
        })
    }

    // Abertura e endereços

    /// Arruma o que sobrou e devolve a execução a retomar.
    fn resume(&self) -> Option<u64> {
        if !self.test_app {
            return None;
        }
        let _memory = self.memory();
        let mut saved = files::load(&self.root);
        if let Some(build) = local_build::manifest(&self.folder)
            .filter(|build| files::same_commit(&build.build, self.commit))
        {
            saved.folder_build = Some(build.build);
            if let Err(e) = files::save(&self.root, &saved) {
                crate::logs::error("build de um PR", &e.to_string());
            }
        }
        if saved.pending.is_none() {
            let _ = std::fs::remove_file(self.root.join(files::INSTALLER));
        }
        saved
            .pending
            // O do app, quem decide é `prepare_develop`.
            .filter(|p| !p.ready && !p.auto && self.require_allowed(p.number).is_ok())
            .map(|p| p.run_id)
    }

    /// Os três endereços que a tela abre, montados aqui.
    pub fn page(&self, page: &str, number: u32) -> Result<Option<String>> {
        self.require_test_app()?;
        let repository = format!("https://github.com/{REPOSITORY}");
        Ok(match page {
            "login" => Some(DEVICE_PAGE.into()),
            "pr" => Some(format!("{repository}/pull/{number}")),
            "run" => {
                let memory = self.memory();
                files::load(&self.root)
                    .pending
                    .map(|p| p.run_id)
                    .or_else(|| memory.failed.as_ref().map(|f| f.run_id))
                    .map(|id| format!("{repository}/actions/runs/{id}"))
            }
            _ => None,
        })
    }
}

fn api_request(method: Method, path: &str, token: &str, body: Body) -> Request {
    Request {
        method,
        url: format!("{API}{path}"),
        token: Some(token.to_owned()),
        body,
        limit: MAX_JSON,
        timeout: REQUEST_TIME,
    }
}

fn check(response: &Response) -> Result<()> {
    if response.ok() {
        Ok(())
    } else if matches!(response.status, 403 | 404) {
        Err(action(REFUSED))
    } else {
        Err(action(NO_ANSWER))
    }
}

/// Abre o instalador pronto e fecha o app, se nada impedir.
pub fn install_ready(app: &AppHandle) -> Result<()> {
    let service = app.state::<Shared>();
    let result = update::install_with(app, || service.open_pending(local_build::run));
    if let Err(e) = &result {
        service.memory().blocked = Some(e.to_string());
    }
    result
}

pub fn return_to_develop(app: &AppHandle) -> Result<()> {
    let service = app.state::<Shared>();
    service.require_test_app()?;
    update::install_with(app, || service.open_return(local_build::run))
}

pub fn follow_in_background(app: AppHandle, run_id: u64) {
    tauri::async_runtime::spawn(async move {
        let service = app.state::<Shared>().inner().clone();
        service.follow(run_id, || install_ready(&app)).await;
        changed(&app);
    });
}

/// Avisa a interface para reler o estado.
fn changed(app: &AppHandle) {
    let _ = app.emit("pr-changed", ());
}

/// Na abertura do app.
pub fn start(app: &AppHandle) {
    if let Some(run_id) = app.state::<Shared>().resume() {
        follow_in_background(app.clone(), run_id);
    }
    let wanted = crate::settings::load(&app.state::<Database>().lock())
        .is_ok_and(|settings| !settings.no_update_check);
    if !wanted {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let service = app.state::<Shared>().inner().clone();
        let before = service.pending_run();
        let result = service.prepare_develop().await;
        // Mesmo com falha, um pedido antigo pode ter sido descartado.
        if matches!(result, Ok(Some(_))) || service.pending_run() != before {
            changed(&app);
        }
        match result {
            Ok(Some(run_id)) => follow_in_background(app, run_id),
            Ok(None) => {}
            Err(e) => crate::logs::error("build da develop", &e.to_string()),
        }
    });
}

#[cfg(test)]
mod tests;
