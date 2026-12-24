//! Epic: login e biblioteca pelo Legendary, instalados pelo Epic Games Launcher.

use std::path::Path;

use serde::Deserialize;
use tauri::{AppHandle, Url};

use super::{Identity, LIST_TIMEOUT, LOGIN_TIMEOUT, parse};
use crate::error::{Error, Result};
use crate::library::{Imported, Installed, InstalledMap, Store};
use crate::login::{self, Finish, Login};
use crate::session;
use crate::tools::Tool;

/// O mesmo endereço e a mesma identificação que o Heroic e o Playnite usam. Sem ela,
/// a verificação anti-robô da Epic falha mesmo com uma pessoa respondendo.
const LOGIN_URL: &str = "https://www.epicgames.com/id/login?responseType=code";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) EpicGamesLauncher";

/// Login no navegador, com o id público do Epic Games Launcher que o Legendary usa.
pub const BROWSER_LOGIN_URL: &str = "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect%3FclientId%3D34a02cf8f4414e29b15921876da36f9a%26responseType%3Dcode";

const WIDE: &[&str] = &["DieselGameBox", "OfferImageWide", "DieselStoreFrontWide"];

#[derive(Deserialize)]
struct User {
    account_id: String,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct Game {
    app_name: String,
    app_title: String,
    #[serde(default)]
    dlcs: Vec<Dlc>,
    #[serde(default)]
    metadata: Metadata,
}

#[derive(Deserialize)]
struct Dlc {
    app_name: String,
    app_title: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Metadata {
    key_images: Vec<KeyImage>,
}

#[derive(Deserialize)]
struct KeyImage {
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

/// O site termina numa página com um JSON. Aceita o texto inteiro ou só o código.
fn parse_code(text: &str) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Redirect {
        /// `null` quando a pessoa não está logada.
        authorization_code: Option<String>,
    }
    let text = text.trim().trim_matches('"');
    let code = match (text.find('{'), text.rfind('}')) {
        (Some(start), Some(end)) => {
            serde_json::from_str::<Redirect>(text.get(start..=end)?)
                .ok()?
                .authorization_code?
        }
        _ => text.to_owned(),
    };
    (code.len() == 32 && code.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(code)
}

fn code_from_url(url: &Url) -> Option<String> {
    (url.host_str() == Some("localhost") && url.path() == "/launcher/authorized")
        .then(|| login::query(url, "code"))
        .flatten()
        .and_then(|code| parse_code(&code))
}

pub async fn log_in(app: &AppHandle) -> Result<Option<Identity>> {
    let login = Login {
        store: Store::Epic,
        url: Url::parse(LOGIN_URL).expect("endereço fixo"),
        finish: Finish::Url(code_from_url),
        user_agent: Some(USER_AGENT),
        // Um computador desconhecido a cada login parece invasão.
        remember: true,
    };
    match login::ask(app, login).await? {
        Some(code) => authenticate(app, &code).await.map(Some),
        None => Ok(None),
    }
}

pub async fn log_out(app: &AppHandle) -> Result<()> {
    session::clear(app, Tool::Legendary).await?;
    login::forget(app, Store::Epic).await
}

/// Alternativa à janela: a pessoa entra pelo navegador e cola o que ele mostra.
pub async fn connect(app: &AppHandle, text: &str) -> Result<Identity> {
    authenticate(app, &parse_code(text).ok_or(Error::EpicCode)?).await
}

async fn authenticate(app: &AppHandle, code: &str) -> Result<Identity> {
    session::clear(app, Tool::Legendary).await?;
    Tool::Legendary
        .run_logged_in(app, &["auth", &format!("--code={code}")], LOGIN_TIMEOUT)
        .await?;
    // O Legendary sai com 0 mesmo se a Epic recusar; vale o que ele gravou.
    let user = session::read(Tool::Legendary, session::LEGENDARY_USER)?
        .and_then(|json| serde_json::from_slice::<User>(&json).ok())
        .ok_or(Error::LoginRefused(Store::Epic))?;
    Ok(Identity {
        id: user.account_id,
        name: user.display_name,
    })
}

pub async fn games(app: &AppHandle) -> Result<Vec<Imported>> {
    // `--third-party` traz os jogos da conta que abrem pela EA ou Ubisoft.
    let output = Tool::Legendary
        .run_logged_in(app, &["list", "--third-party", "--json"], LIST_TIMEOUT)
        .await?;
    if !output.success {
        let detail = output.stderr.lines().last().unwrap_or("").trim();
        return Err(
            if output.stderr.contains("Login failed")
                || output.stderr.contains("No saved credentials")
            {
                Error::Session(Store::Epic)
            } else {
                Tool::Legendary.fail(detail)
            },
        );
    }
    let games: Vec<Game> = parse(Store::Epic, output.stdout.trim().as_bytes())?;
    Ok(games.into_iter().map(to_imported).collect())
}

fn to_imported(game: Game) -> Imported {
    let image = |kinds: &[&str]| {
        kinds.iter().find_map(|kind| {
            let images = &game.metadata.key_images;
            images
                .iter()
                .find(|i| i.kind == *kind)
                .map(|i| i.url.clone())
        })
    };
    Imported {
        cover_url: image(&[
            "DieselGameBoxTall",
            "OfferImageTall",
            "DieselStoreFrontTall",
        ]),
        banner_url: image(WIDE),
        hero_url: image(WIDE),
        store_game_id: game.app_name,
        title: game.app_title.trim().to_owned(),
        dlcs: game
            .dlcs
            .into_iter()
            .map(|dlc| (dlc.app_name, dlc.app_title.trim().to_owned()))
            .collect(),
        ..Imported::default()
    }
}

pub fn installed() -> Result<InstalledMap> {
    let Some(data) = super::env_dir("ProgramData") else {
        return Ok(InstalledMap::new());
    };
    Ok(read_manifests(
        &data.join("Epic/EpicGamesLauncher/Data/Manifests"),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Manifest {
    app_name: String,
    install_location: String,
    app_version_string: Option<String>,
    install_size: Option<i64>,
}

fn read_manifests(dir: &Path) -> InstalledMap {
    let mut games = InstalledMap::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.path().extension().is_none_or(|ext| ext != "item") {
            continue;
        }
        let Ok(json) = std::fs::read(entry.path()) else {
            continue;
        };
        if let Ok(game) = serde_json::from_slice::<Manifest>(&json)
            && Path::new(&game.install_location).is_dir()
        {
            games.insert(
                game.app_name,
                Installed {
                    path: game.install_location,
                    version: game.app_version_string,
                    size_bytes: game.install_size,
                },
            );
        }
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_pasted_code() {
        let code = "0123456789abcdef0123456789abcdef";
        let json = format!(
            r#"{{"redirectUrl":"https://localhost","authorizationCode":"{code}","sid":null}}"#
        );
        for text in [
            code.into(),
            format!("\"{code}\"\n"),
            json.clone(),
            format!("Formatar {json} "),
        ] {
            assert_eq!(parse_code(&text).as_deref(), Some(code), "{text}");
        }
        for text in [
            "",
            "abc",
            "} erro {",
            r#"{"authorizationCode":null}"#,
            "--delete",
        ] {
            assert_eq!(parse_code(text), None, "{text}");
        }
    }

    #[test]
    fn reads_the_code_from_the_redirect() {
        let code = "0123456789abcdef0123456789abcdef";
        let read = |url: &str| code_from_url(&Url::parse(url).unwrap());
        assert_eq!(
            read(&format!(
                "https://localhost/launcher/authorized?code={code}"
            ))
            .as_deref(),
            Some(code)
        );
        for url in [
            LOGIN_URL,
            "https://localhost/launcher/authorized?code=abc",
            &format!("https://www.epicgames.com/launcher/authorized?code={code}"),
        ] {
            assert_eq!(read(url), None, "{url}");
        }
    }

    #[test]
    fn converts_legendary_games() {
        let json = br#"[{"app_name":"Tunic","app_title":"TUNIC ","asset_infos":{},"dlcs":[],"metadata":{"keyImages":[
              {"type":"DieselGameBox","url":"largo","width":2560},{"type":"DieselGameBoxTall","url":"alto"}]}},
            {"app_name":"X","app_title":"Sem dados","metadata":{"title":"Unknown"}}]"#;
        let games: Vec<Game> = parse(Store::Epic, json).unwrap();
        let games: Vec<_> = games.into_iter().map(to_imported).collect();
        assert_eq!(games[0].title, "TUNIC");
        assert_eq!(games[0].cover_url.as_deref(), Some("alto"));
        assert_eq!(games[0].hero_url.as_deref(), Some("largo"));
        assert_eq!(games[1].cover_url, None);
    }

    #[test]
    fn reads_launcher_manifests() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, app: &str, location: &Path| {
            let json = serde_json::json!({ "AppName": app, "InstallLocation": location, "InstallSize": 7 });
            std::fs::write(dir.path().join(name), json.to_string()).unwrap();
        };
        write("a.item", "Tunic", dir.path());
        write("b.item", "Apagado", &dir.path().join("sumiu"));
        write("c.txt", "Outro", dir.path());
        std::fs::write(dir.path().join("d.item"), "lixo").unwrap();
        let games = read_manifests(dir.path());
        assert_eq!(games.len(), 1);
        assert_eq!(games["Tunic"].size_bytes, Some(7));
        assert!(read_manifests(&dir.path().join("nada")).is_empty());
    }
}
