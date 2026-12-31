//! Amazon: login e biblioteca pelo Nile, instalados pelo banco do Amazon Games.

use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use tauri::{AppHandle, Url};

use super::{Identity, LIST_TIMEOUT, LOGIN_TIMEOUT, ListState, Reading, parse};
use crate::error::{Error, Result};
use crate::library::{Imported, Installed, InstalledMap, Store};
use crate::login::{self, Finish, Login};
use crate::session;
use crate::tools::Tool;

/// Dados que o Nile gera para um login e pede de volta no fim.
#[derive(Deserialize)]
struct Challenge {
    client_id: String,
    code_verifier: String,
    serial: String,
    url: Url,
}

#[derive(Deserialize)]
struct User {
    user_id: String,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Entitlement {
    product: Product,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    id: String,
    title: Option<String>,
    #[serde(default)]
    product_detail: ProductDetail,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ProductDetail {
    icon_url: Option<String>,
    details: Details,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Details {
    background_url1: Option<String>,
    background_url2: Option<String>,
    release_date: Option<String>,
}

fn code_from_url(url: &Url) -> Option<String> {
    matches!(url.host_str(), Some("www.amazon.com" | "amazon.com"))
        .then(|| login::query(url, "openid.oa2.authorization_code"))?
}

pub async fn log_in(app: &AppHandle) -> Result<Option<Identity>> {
    // Sem o login do cofre: o Nile se recusa a começar outro se já houver um.
    let output = Tool::Nile
        .run(
            app,
            &["auth", "--login", "--non-interactive"],
            LOGIN_TIMEOUT,
        )
        .await?;
    let challenge: Challenge = parse(Store::Amazon, output.stdout.trim().as_bytes())?;
    let login = Login {
        store: Store::Amazon,
        url: challenge.url,
        finish: Finish::Url(code_from_url),
        user_agent: None,
        remember: false,
    };
    let Some(code) = login::ask(app, login).await? else {
        return Ok(None);
    };
    session::clear(app, Tool::Nile).await?;
    let args = [
        "register",
        &format!("--code={code}"),
        &format!("--client-id={}", challenge.client_id),
        &format!("--code-verifier={}", challenge.code_verifier),
        &format!("--serial={}", challenge.serial),
    ];
    Tool::Nile.run_logged_in(app, &args, LOGIN_TIMEOUT).await?;
    // Vale o que o Nile gravou: ele também sai com 0 quando a Amazon recusa.
    let user = session::read(Tool::Nile, session::NILE_USER)?
        .and_then(|json| serde_json::from_slice::<User>(&json).ok())
        .ok_or(Error::LoginRefused(Store::Amazon))?;
    Ok(Some(Identity {
        id: user.user_id,
        name: user.name,
    }))
}

pub async fn log_out(app: &AppHandle) -> Result<()> {
    // Tira a Arcádia dos aparelhos da conta. Sem internet, esquece só aqui.
    let _ = Tool::Nile
        .run_logged_in(app, &["auth", "--logout"], LOGIN_TIMEOUT)
        .await;
    session::clear(app, Tool::Nile).await
}

pub async fn games(app: &AppHandle) -> Result<Vec<Imported>> {
    let sync = Tool::Nile
        .run_logged_in(app, &["library", "sync", "--force"], LIST_TIMEOUT)
        .await?;
    // Com o login vencido, o Nile quebra ao ler a resposta.
    if !sync.success {
        return Err(Error::Session(Store::Amazon));
    }
    let list = Tool::Nile
        .run_logged_in(app, &["library", "list", "--json"], LOGIN_TIMEOUT)
        .await?;
    let games: Vec<Entitlement> = parse(Store::Amazon, list.stdout.trim().as_bytes())?;
    Ok(games.into_iter().filter_map(to_imported).collect())
}

fn to_imported(Entitlement { product }: Entitlement) -> Option<Imported> {
    let ProductDetail { icon_url, details } = product.product_detail;
    let filled = |url: Option<String>| url.filter(|url| !url.is_empty());
    let (wide, wider) = (
        filled(details.background_url2),
        filled(details.background_url1),
    );
    Some(Imported {
        store_game_id: product.id,
        title: product.title?,
        release_year: details
            .release_date
            .and_then(|date| date.get(..4)?.parse().ok()),
        cover_url: filled(icon_url),
        banner_url: wide.clone().or(wider.clone()),
        hero_url: wider.or(wide),
        ..Imported::default()
    })
}

pub fn read(program: bool) -> Reading {
    let database = super::env_dir("LOCALAPPDATA")
        .map(|data| data.join("Amazon Games/Data/Games/Sql/GameInstallInfo.sqlite"));
    read_list(database.as_deref(), program)
}

fn read_list(database: Option<&Path>, program: bool) -> Reading {
    if !program {
        // Sem o programa, o que sobrou dele não gera aviso.
        let games = database.and_then(|path| read_database(path).ok());
        return Reading::new(games.unwrap_or_default(), ListState::Ok);
    }
    match database.filter(|path| path.is_file()) {
        Some(path) => super::from_database(read_database(path)),
        None => Reading::empty(ListState::Missing("o banco do Amazon Games não existe")),
    }
}

fn read_database(path: &Path) -> Result<InstalledMap> {
    if !path.is_file() {
        return Ok(InstalledMap::new());
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt =
        conn.prepare("SELECT Id, InstallDirectory FROM DbSet WHERE Installed = 1 AND InstallDirectory IS NOT NULL")?;
    let games = stmt.query_map([], |row| {
        let installed = Installed {
            path: row.get(1)?,
            ..Installed::default()
        };
        Ok((row.get(0)?, installed))
    })?;
    Ok(games.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_login_code_only_from_amazon() {
        let code = |url: &str| code_from_url(&Url::parse(url).unwrap());
        assert_eq!(
            code("https://www.amazon.com/?openid.mode=id_res&openid.oa2.authorization_code=ANx"),
            Some("ANx".into())
        );
        assert_eq!(code("https://www.amazon.com/ap/signin?x=1"), None);
        assert_eq!(
            code("https://exemplo.com/?openid.oa2.authorization_code=ANx"),
            None
        );
    }

    #[test]
    fn converts_entitlements() {
        let json = br#"[{"id":"e","product":{"id":"amzn1.adg.product.1","title":"Fallout","productDetail":{
              "iconUrl":"capa","details":{"backgroundUrl1":"fundo","backgroundUrl2":"","releaseDate":"1997-10-10T00:00:00Z"}}}},
            {"product":{"id":"2","title":null}}, {"product":{"id":"3","title":"So titulo"}}]"#;
        let games: Vec<Entitlement> = parse(Store::Amazon, json).unwrap();
        let games: Vec<_> = games.into_iter().filter_map(to_imported).collect();
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].release_year, Some(1997));
        assert_eq!(games[0].banner_url.as_deref(), Some("fundo"));
    }

    #[test]
    fn reads_the_amazon_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.sqlite");
        assert!(read_database(&path).unwrap().is_empty());
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE DbSet (Id TEXT, InstallDirectory TEXT, Installed INTEGER, ProductTitle TEXT);
                 INSERT INTO DbSet VALUES ('a', 'D:\\A', 1, 'A'), ('b', NULL, 0, 'B');",
            )
            .unwrap();
        let games = read_database(&path).unwrap();
        assert_eq!((games.len(), games["a"].path.as_str()), (1, "D:\\A"));
    }

    #[test]
    fn tells_when_the_database_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.sqlite");
        let read = |program| read_list(Some(&path), program).state;
        assert!(matches!(read(true), ListState::Missing(_)));
        assert_eq!(read(false), ListState::Ok);

        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE DbSet (Id TEXT, InstallDirectory TEXT, Installed INTEGER);",
        )
        .unwrap();
        assert_eq!(read(true), ListState::Ok);

        conn.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert_eq!(read(true), ListState::Busy);
        conn.execute_batch("ROLLBACK; DROP TABLE DbSet;").unwrap();
        assert!(matches!(read(true), ListState::Broken(_)));
        assert_eq!(read(false), ListState::Ok);
    }
}
