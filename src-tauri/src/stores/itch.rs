//! itch.io: a pessoa entra no site, numa janela, pelo mesmo login que o app da
//! itch usa (OAuth com PKCE). A biblioteca são as chaves de download da conta e
//! os instalados vêm do banco do app da itch.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Url};

use super::{HTTP, Identity, ListState, Reading, get_json};
use crate::credentials::{self, SystemVault};
use crate::error::{Error, Result};
use crate::library::{Imported, Installed, InstalledMap, Store};
use crate::login::{self, Finish, Login};

const API: &str = "https://api.itch.io";
const AUTHORIZE: &str = "https://itch.io/user/oauth";
/// Id público do app da itch.io, que aceita o retorno `itch://`.
const CLIENT_ID: &str = "85252daf268d27fbefac93e1ac462bfd";
const REDIRECT: &str = "itch://oauth-callback";
const VAULT_KEY: &str = "itch.token";
const PER_PAGE: usize = 200;

#[derive(Deserialize)]
struct Profile {
    user: User,
}

#[derive(Deserialize)]
struct User {
    id: i64,
    username: Option<String>,
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct KeyPage {
    /// Vem como `{}` numa conta sem jogos.
    #[serde(default)]
    owned_keys: Value,
}

#[derive(Deserialize)]
struct OwnedKey {
    game: Option<Game>,
}

#[derive(Deserialize)]
struct Game {
    id: i64,
    title: String,
    classification: Option<String>,
    cover_url: Option<String>,
    /// Capa parada, quando a principal é um GIF.
    still_cover_url: Option<String>,
    published_at: Option<String>,
}

/// 32 bytes aleatórios em texto seguro para endereço.
fn random_text() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| Error::Action(format!("sem números aleatórios: {e}")))?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

fn challenge(verifier: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn authorize_url(verifier: &str, state: &str) -> Url {
    let challenge = challenge(verifier);
    Url::parse_with_params(
        AUTHORIZE,
        [
            ("client_id", CLIENT_ID),
            ("scope", "itch"),
            ("redirect_uri", REDIRECT),
            ("state", state),
            ("response_type", "code"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .expect("endereço fixo")
}

/// O código e o `state` juntos, para conferir depois.
fn code_from_url(url: &Url) -> Option<String> {
    (url.scheme() == "itch" && url.host_str() == Some("oauth-callback")).then(|| {
        let state = login::query(url, "state")?;
        let code = login::query(url, "code")?;
        Some(format!("{state} {code}"))
    })?
}

/// A troca do código devolve uma chave da API (ou um token, conforme a conta).
fn read_token(response: &Value) -> Option<String> {
    response
        .pointer("/key/key")
        .or_else(|| response.get("access_token"))?
        .as_str()
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

pub async fn log_in(app: &AppHandle) -> Result<Option<Identity>> {
    let (verifier, state) = (random_text()?, random_text()?);
    let login = Login {
        store: Store::Itch,
        url: authorize_url(&verifier, &state),
        finish: Finish::Url(code_from_url),
        user_agent: None,
        remember: false,
    };
    let Some(answer) = login::ask(app, login).await? else {
        return Ok(None);
    };
    let code = answer
        .split_once(' ')
        .filter(|(returned, _)| *returned == state)
        .map(|(_, code)| code)
        .ok_or(Error::LoginRefused(Store::Itch))?;
    let response: Value = get_json(HTTP.post(format!("{API}/oauth/token")).form(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("code_verifier", &verifier),
        ("redirect_uri", REDIRECT),
        ("client_id", CLIENT_ID),
    ]))
    .await?;
    let token = read_token(&response).ok_or(Error::LoginRefused(Store::Itch))?;
    let user = profile(&token).await?;
    credentials::save(&SystemVault, VAULT_KEY, &token)?;
    Ok(Some(Identity {
        id: user.id.to_string(),
        name: user.display_name.or(user.username),
    }))
}

async fn profile(token: &str) -> Result<User> {
    let profile: Profile = get_json(HTTP.get(format!("{API}/profile")).bearer_auth(token)).await?;
    Ok(profile.user)
}

pub fn forget() -> Result<()> {
    credentials::delete(&SystemVault, VAULT_KEY)
}

/// Jogos de uma página de chaves. Trilhas, livros e pacotes de arte ficam de fora.
fn read_keys(keys: Value) -> Vec<Imported> {
    let keys: Vec<OwnedKey> = serde_json::from_value(keys).unwrap_or_default();
    keys.into_iter()
        .filter_map(|key| key.game)
        .filter(|game| {
            game.classification
                .as_deref()
                .is_none_or(|kind| kind == "game" || kind == "tool")
        })
        .map(|game| {
            let cover = game.still_cover_url.or(game.cover_url);
            Imported {
                store_game_id: game.id.to_string(),
                title: game.title.trim().to_owned(),
                release_year: game
                    .published_at
                    .and_then(|date| date.get(..4)?.parse().ok()),
                banner_url: cover.clone(),
                hero_url: cover.clone(),
                cover_url: cover,
                ..Imported::default()
            }
        })
        .collect()
}

pub async fn games() -> Result<Vec<Imported>> {
    let token = credentials::load(&SystemVault, VAULT_KEY)?.ok_or(Error::Session(Store::Itch))?;
    let mut games = Vec::new();
    let mut seen = HashSet::new();
    for page in 1.. {
        let response = HTTP
            .get(format!("{API}/profile/owned-keys"))
            .query(&[
                ("page", page.to_string()),
                ("per_page", PER_PAGE.to_string()),
            ])
            .bearer_auth(&token)
            .send()
            .await?;
        if matches!(response.status().as_u16(), 401 | 403) {
            return Err(Error::Session(Store::Itch));
        }
        let keys = response
            .error_for_status()?
            .json::<KeyPage>()
            .await?
            .owned_keys;
        let count = keys.as_array().map_or(0, Vec::len);
        // Um jogo comprado e também recebido num pacote tem duas chaves.
        games.extend(
            read_keys(keys)
                .into_iter()
                .filter(|game| seen.insert(game.store_game_id.clone())),
        );
        if count < PER_PAGE {
            break;
        }
    }
    Ok(games)
}

pub fn read(program: bool) -> Reading {
    let database = super::env_dir("APPDATA").map(|data| data.join("itch/db/butler.db"));
    read_list(database.as_deref(), program)
}

fn read_list(database: Option<&Path>, program: bool) -> Reading {
    let Some(path) = database else {
        return Reading::empty(ListState::Ok);
    };
    let reading = super::from_database(read_database(path));
    if program {
        reading
    } else {
        Reading::new(reading.games, ListState::Ok)
    }
}

fn read_database(path: &Path) -> Result<InstalledMap> {
    if !path.is_file() {
        return Ok(InstalledMap::new());
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt = conn.prepare(
        "SELECT c.game_id, c.custom_install_folder, l.path, c.install_folder_name,
                c.installed_size
           FROM caves c LEFT JOIN install_locations l ON l.id = c.install_location_id",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<i64>>(4)?,
        ))
    })?;
    let mut games = HashMap::new();
    for row in rows {
        let (id, custom, location, folder, size) = row?;
        let path = custom
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(location?).join(folder?)));
        if let Some(path) = path.filter(|path| path.is_dir()) {
            games.insert(
                id.to_string(),
                Installed {
                    path: path.to_string_lossy().into_owned(),
                    size_bytes: size.filter(|size| *size > 0),
                    ..Installed::default()
                },
            );
        }
    }
    Ok(games)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builds_the_pkce_login_and_reads_its_return() {
        // Vetor de teste da RFC 7636.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let url = authorize_url("v", "s1");
        assert_eq!(login::query(&url, "redirect_uri").unwrap(), REDIRECT);
        assert_eq!(random_text().unwrap().len(), 43);

        let back = Url::parse("itch://oauth-callback?code=abc&state=s1").unwrap();
        assert_eq!(code_from_url(&back).unwrap(), "s1 abc");
        for other in [
            "https://oauth-callback/?code=abc&state=s1",
            "itch://games/1?code=abc&state=s1",
            "itch://oauth-callback?code=abc",
        ] {
            assert!(code_from_url(&Url::parse(other).unwrap()).is_none());
        }
        assert_eq!(read_token(&json!({"key": {"key": "k"}})).unwrap(), "k");
        assert_eq!(read_token(&json!({"access_token": "a"})).unwrap(), "a");
        assert!(read_token(&json!({"errors": ["x"]})).is_none());
    }

    #[test]
    fn keeps_games_and_drops_other_things() {
        let games = read_keys(json!([
            {"game": {"id": 1, "title": "Jogo ", "classification": "game",
                      "cover_url": "a.gif", "still_cover_url": "a.png",
                      "published_at": "2021-03-04T00:00:00Z"}},
            {"game": {"id": 2, "title": "Trilha", "classification": "soundtrack"}},
            {"game": null}]));
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "Jogo");
        assert_eq!(games[0].release_year, Some(2021));
        assert_eq!(games[0].cover_url.as_deref(), Some("a.png"));
        assert!(read_keys(json!({})).is_empty());
    }

    #[test]
    fn reads_the_itch_app_database() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("jogos/um");
        std::fs::create_dir_all(&game).unwrap();
        let file = dir.path().join("butler.db");
        let conn = Connection::open(&file).unwrap();
        conn.execute_batch(
            "CREATE TABLE install_locations (id TEXT, path TEXT);
             CREATE TABLE caves (game_id INTEGER, custom_install_folder TEXT,
                 install_location_id TEXT, install_folder_name TEXT, installed_size INTEGER);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO install_locations VALUES ('a', ?1)",
            [dir.path().join("jogos").to_string_lossy()],
        )
        .unwrap();
        conn.execute_batch(
            "INSERT INTO caves VALUES (7, '', 'a', 'um', 10), (8, NULL, 'a', 'apagado', 5);",
        )
        .unwrap();
        drop(conn);
        let installed = read_database(&file).unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed["7"].size_bytes, Some(10));
        assert!(read_database(&dir.path().join("x.db")).unwrap().is_empty());
    }

    #[test]
    fn tells_when_the_database_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("butler.db");
        let read = |program| read_list(Some(&path), program).state;
        assert_eq!(read(true), ListState::Ok);
        std::fs::write(&path, "isto não é um banco").unwrap();
        assert!(matches!(read(true), ListState::Broken(_)));
        assert_eq!(read(false), ListState::Ok);
    }
}
