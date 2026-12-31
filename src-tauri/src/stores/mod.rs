//! O que cada loja sabe fazer: entrar, listar os jogos da conta e achar os
//! instalados neste computador.

pub mod amazon;
pub mod epic;
pub mod gog;
pub mod itch;
pub mod steam;
pub(crate) mod vdf;

use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Duration;

use reqwest::{Client, RequestBuilder};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tauri::AppHandle;

use crate::error::{Error, Result};
use crate::library::{Imported, InstalledMap, Store};
use crate::session;
use crate::tools::Tool;

/// Os .exe se descompactam a cada chamada e o antivírus confere cada um.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(120);
/// A primeira lista da Epic busca os dados de cada jogo.
const LIST_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Quem entrou.
#[derive(Debug, PartialEq)]
pub struct Identity {
    pub id: String,
    pub name: Option<String>,
}

/// `None` se a pessoa fechar a janela de login.
pub async fn log_in(app: &AppHandle, store: Store) -> Result<Option<Identity>> {
    match store {
        Store::Steam => steam::log_in(app).await,
        Store::Epic => epic::log_in(app).await,
        Store::Gog => gog::log_in(app).await,
        Store::Amazon => amazon::log_in(app).await,
        Store::Itch => itch::log_in(app).await,
        Store::Manual => Ok(None),
    }
}

pub async fn log_out(app: &AppHandle, store: Store) -> Result<()> {
    match store {
        Store::Steam => steam::forget(),
        Store::Gog => session::clear(app, Tool::Gogdl).await,
        Store::Epic => epic::log_out(app).await,
        Store::Amazon => amazon::log_out(app).await,
        Store::Itch => itch::forget(),
        Store::Manual => Ok(()),
    }
}

pub async fn games(
    app: &AppHandle,
    store: Store,
    user_id: &str,
    with_cover: &HashSet<String>,
    family_before: Vec<Imported>,
) -> Result<Vec<Imported>> {
    match store {
        Store::Steam => steam::games(user_id, family_before).await,
        Store::Gog => gog::games(app, with_cover).await,
        Store::Epic => epic::games(app).await,
        Store::Amazon => amazon::games(app).await,
        Store::Itch => itch::games().await,
        // Ninguém lista esses jogos: a sincronização não passa por aqui.
        Store::Manual => Ok(Vec::new()),
    }
}

/// Como foi a leitura da lista de instalados de uma loja. O texto é o motivo, para o
/// registro de erros: nunca leva caminho nem nome de pessoa.
#[derive(Debug, Clone, PartialEq)]
pub enum ListState {
    /// Lida, mesmo sem nenhum jogo.
    Ok,
    /// Banco em uso: passageiro, nada muda.
    Busy,
    /// A lista existe, mas nada nela pôde ser entendido.
    Broken(&'static str),
    /// O programa da loja está no PC, mas a lista não está onde se espera.
    Missing(&'static str),
}

#[derive(Debug)]
pub struct Reading {
    pub games: InstalledMap,
    pub state: ListState,
}

impl Reading {
    fn new(games: InstalledMap, state: ListState) -> Self {
        Self { games, state }
    }

    fn empty(state: ListState) -> Self {
        Self::new(InstalledMap::new(), state)
    }
}

/// A leitura de um banco SQLite de loja.
fn from_database(read: Result<InstalledMap>) -> Reading {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
    match read {
        Ok(games) => Reading::new(games, ListState::Ok),
        Err(Error::Database(e))
            if matches!(e.sqlite_error_code(), Some(DatabaseBusy | DatabaseLocked)) =>
        {
            Reading::empty(ListState::Busy)
        }
        Err(_) => Reading::empty(ListState::Broken("erro ao abrir ou consultar o banco")),
    }
}

pub fn read(store: Store) -> Reading {
    match store {
        Store::Steam => steam::read(steam::root().as_deref()),
        Store::Gog => gog::read(),
        Store::Epic => epic::read(opens("com.epicgames.launcher")),
        Store::Amazon => amazon::read(opens("amazon-games")),
        Store::Itch => itch::read(opens("itch")),
        Store::Manual => Reading::empty(ListState::Ok),
    }
}

/// Só os jogos, para quem conta ou diagnostica.
pub fn installed(store: Store) -> Result<InstalledMap> {
    let reading = read(store);
    match reading.state {
        ListState::Broken(reason) => Err(Error::Response {
            store,
            reason: reason.into(),
        }),
        _ => Ok(reading.games),
    }
}

/// Uma loja que a pessoa já usa neste computador.
#[derive(Debug, Serialize)]
pub struct Found {
    store: Store,
    /// Jogos dela instalados aqui.
    installed: usize,
}

/// Para a primeira abertura: o programa da loja está no PC, ou há jogos dela.
pub fn detect() -> Vec<Found> {
    Store::ALL
        .into_iter()
        .filter(|store| *store != Store::Manual)
        .filter_map(|store| {
            let installed = installed(store).map_or(0, |games| games.len());
            let program = match store {
                Store::Steam => steam::root().is_some(),
                Store::Epic => opens("com.epicgames.launcher"),
                Store::Gog => opens("goggalaxy"),
                Store::Amazon => opens("amazon-games"),
                Store::Itch => opens("itch"),
                Store::Manual => false,
            };
            (program || installed > 0).then_some(Found { store, installed })
        })
        .collect()
}

/// Há um programa neste PC que abre endereços desse tipo?
#[cfg(windows)]
fn opens(scheme: &str) -> bool {
    use winreg::{RegKey, enums::HKEY_CLASSES_ROOT};
    RegKey::predef(HKEY_CLASSES_ROOT)
        .open_subkey(format!("{scheme}\\shell\\open\\command"))
        .and_then(|key| key.get_value::<String, _>(""))
        // O registro pode sobrar depois de desinstalar.
        .is_ok_and(|command| program(&command).is_some_and(|path| path.is_file()))
}

#[cfg(not(windows))]
fn opens(_scheme: &str) -> bool {
    false
}

/// O programa de um comando do registro: `"C:\\Loja\\loja.exe" "%1"`.
#[cfg(any(windows, test))]
fn program(command: &str) -> Option<std::path::PathBuf> {
    let command = command.trim();
    let path = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => {
            let end = command.to_ascii_lowercase().find(".exe")? + 4;
            &command[..end]
        }
    };
    Some(path.into())
}

pub(crate) static HTTP: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .user_agent(concat!("Arcadia/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(30))
        .build()
        .expect("cliente HTTP")
});

async fn get_json<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    Ok(request.send().await?.error_for_status()?.json().await?)
}

fn parse<T: DeserializeOwned>(store: Store, json: &[u8]) -> Result<T> {
    serde_json::from_slice(json).map_err(|e| Error::Response {
        store,
        reason: e.to_string(),
    })
}

/// Pasta do sistema apontada por uma variável, como `ProgramData`.
fn env_dir(name: &str) -> Option<std::path::PathBuf> {
    std::env::var_os(name).map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_program_from_a_registry_command() {
        for command in [
            r#""C:\Loja Nova\loja.exe" --url "%1""#,
            r"C:\Loja Nova\loja.exe %1",
        ] {
            assert_eq!(
                program(command).unwrap().to_str(),
                Some(r"C:\Loja Nova\loja.exe")
            );
        }
        assert!(program("").is_none());
    }
}
