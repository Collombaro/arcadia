//! Epic: login e biblioteca pelo Legendary, instalados pelo Epic Games Launcher.

use std::collections::HashMap;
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

/// O launcher novo guarda as instalações em outro lugar e apaga a lista do antigo.
/// Durante a troca pode haver as duas, e aí vale a do novo.
pub fn installed() -> Result<InstalledMap> {
    Ok(found()
        .into_iter()
        .map(|(id, game)| (id, game.installed))
        .collect())
}

/// O endereço que faz o launcher da Epic abrir o jogo.
pub fn launch_url(id: &str) -> String {
    let app = found()
        .get(id)
        .and_then(|game| full_name(game, id))
        // Sem os outros códigos, o nome sozinho é o que resta.
        .unwrap_or_else(|| id.to_owned());
    format!("com.epicgames.launcher://apps/{app}?action=launch&silent=true")
}

/// `namespace:item:jogo`, como nos atalhos que o próprio launcher cria. Os códigos vêm
/// de um arquivo: um que mudaria o endereço não serve.
fn full_name(game: &Found, id: &str) -> Option<String> {
    let parts = [game.namespace.as_deref()?, game.item.as_deref()?, id];
    let plain = |part: &&str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    parts.iter().all(plain).then(|| parts.join("%3A"))
}

/// Um jogo na lista de um dos launchers.
struct Found {
    installed: Installed,
    namespace: Option<String>,
    item: Option<String>,
}

fn found() -> HashMap<String, Found> {
    let mut games = HashMap::new();
    if let Some(data) = super::env_dir("ProgramData") {
        games = read_manifests(&data.join("Epic/EpicGamesLauncher/Data/Manifests"));
    }
    if let Some(data) = super::env_dir("LOCALAPPDATA") {
        games.extend(read_installations(
            &data.join("com.epicgames.eglv2/installations.jsonl"),
        ));
    }
    games
}

/// Uma linha do `installations.jsonl`, do launcher novo.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Installation {
    installation_id: String,
    /// O mesmo nome que o Legendary chama de `app_name`.
    artifact_id: Option<String>,
    namespace: Option<String>,
    item_id: Option<String>,
    dir: Option<String>,
    version: Option<String>,
    #[serde(default)]
    complete: bool,
    #[serde(default)]
    deleted: bool,
    /// Só nos conteúdos adicionais: a instalação do jogo.
    parent_installation_id: Option<String>,
}

/// O arquivo só cresce: vale a última linha de cada instalação. O cabeçalho e as
/// linhas estragadas ficam de fora, sem perder as outras. Durante uma atualização o
/// launcher marca o jogo como incompleto, mas ele continua instalado.
fn read_installations(file: &Path) -> HashMap<String, Found> {
    let text = std::fs::read(file).unwrap_or_default();
    let mut latest: HashMap<String, Installation> = HashMap::new();
    for line in text.split(|byte| *byte == b'\n') {
        if let Ok(mut entry) = serde_json::from_slice::<Installation>(line) {
            entry.complete |= latest
                .get(&entry.installation_id)
                .is_some_and(|before| before.complete && !before.deleted);
            latest.insert(entry.installation_id.clone(), entry);
        }
    }
    latest
        .into_values()
        .filter(|entry| entry.complete && !entry.deleted && entry.parent_installation_id.is_none())
        .filter_map(|entry| {
            let path = entry.dir.filter(|dir| Path::new(dir).is_dir())?;
            Some((
                entry.artifact_id?,
                Found {
                    installed: Installed {
                        path,
                        version: entry.version,
                        size_bytes: None,
                    },
                    namespace: entry.namespace,
                    item: entry.item_id,
                },
            ))
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Manifest {
    app_name: String,
    install_location: String,
    app_version_string: Option<String>,
    install_size: Option<i64>,
    catalog_namespace: Option<String>,
    catalog_item_id: Option<String>,
}

fn read_manifests(dir: &Path) -> HashMap<String, Found> {
    let mut games = HashMap::new();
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
                Found {
                    installed: Installed {
                        path: game.install_location,
                        version: game.app_version_string,
                        size_bytes: game.install_size,
                    },
                    namespace: game.catalog_namespace,
                    item: game.catalog_item_id,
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
        assert_eq!(games["Tunic"].installed.size_bytes, Some(7));
        assert!(read_manifests(&dir.path().join("nada")).is_empty());
    }

    #[test]
    fn refuses_codes_that_would_change_the_address() {
        let game = |namespace: Option<&str>, item: Option<&str>| Found {
            installed: Installed::default(),
            namespace: namespace.map(str::to_owned),
            item: item.map(str::to_owned),
        };
        assert!(full_name(&game(Some("ns"), Some("item")), "App").is_some());
        for (namespace, item) in [
            (None, Some("item")),
            (Some("ns"), None),
            (Some(""), Some("item")),
            (Some("ns"), Some("x?action=uninstall")),
        ] {
            assert_eq!(full_name(&game(namespace, item), "App"), None);
        }
        assert_eq!(
            launch_url("Nenhum"),
            "com.epicgames.launcher://apps/Nenhum?action=launch&silent=true"
        );
    }

    #[test]
    fn reads_the_new_launcher_installations() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("installations.jsonl");
        let line = |id: &str, app: &str, location: &Path, extra: serde_json::Value| {
            let mut entry = serde_json::json!({ "installationId": id, "complete": true,
                "dir": location, "platform": "Windows", "artifactId": app, "version": "1.0",
                "namespace": "cd14", "itemId": "9a5e" });
            entry
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            entry.to_string()
        };
        let here = dir.path();
        let none = || serde_json::json!({});
        let lines = [
            r#"{"version":1,"writtenAt":"2026-12-30T00:00:00Z","entries":5}"#.to_owned(),
            line(
                "A",
                "Kinglet",
                here,
                serde_json::json!({ "complete": false }),
            ),
            line("A", "Kinglet", here, none()),
            line("F", "Atualizando", here, none()),
            line(
                "F",
                "Atualizando",
                here,
                serde_json::json!({ "complete": false }),
            ),
            line(
                "B",
                "Extra",
                here,
                serde_json::json!({ "parentInstallationId": "A" }),
            ),
            "{ estragada".to_owned(),
            line("C", "Removido", here, none()),
            r#"{"installationId":"C","deleted":true}"#.to_owned(),
            line(
                "D",
                "Baixando",
                here,
                serde_json::json!({ "complete": false }),
            ),
            line("E", "Apagado", &here.join("sumiu"), none()),
        ];
        std::fs::write(&file, lines.join("\r\n")).unwrap();
        let games = read_installations(&file);
        let mut found: Vec<_> = games.keys().map(String::as_str).collect();
        found.sort_unstable();
        assert_eq!(found, ["Atualizando", "Kinglet"]);
        assert_eq!(games["Kinglet"].installed.version.as_deref(), Some("1.0"));
        assert_eq!(Path::new(&games["Kinglet"].installed.path), here);
        assert_eq!(
            full_name(&games["Kinglet"], "Kinglet").as_deref(),
            Some("cd14%3A9a5e%3AKinglet")
        );
        assert!(read_installations(&here.join("nada")).is_empty());
    }
}
