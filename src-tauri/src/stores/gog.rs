//! GOG: login pelo gogdl, biblioteca pela API da conta, artes pelo GamesDB.

use std::collections::{HashMap, HashSet};

use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::Value;
use tauri::{AppHandle, Url};

use super::{HTTP, Identity, LOGIN_TIMEOUT, ListState, Reading, get_json, parse};
use crate::error::{Error, Result};
use crate::library::{Imported, Store};
use crate::login::{self, Finish, Login};
use crate::logs;
use crate::session;
use crate::tools::Tool;

/// Id público do GOG Galaxy, o mesmo que o gogdl usa.
const LOGIN_URL: &str = "https://auth.gog.com/auth?client_id=46899977096215655&redirect_uri=https%3A%2F%2Fembed.gog.com%2Fon_login_success%3Forigin%3Dclient&response_type=code&layout=client2";
const ART_REQUESTS: usize = 6;
/// Com mais ids que isto a GOG recusa o pedido.
const PRODUCT_BATCH: usize = 50;

#[derive(Deserialize)]
struct Credentials {
    access_token: String,
    user_id: String,
}

#[derive(Deserialize)]
struct UserData {
    username: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProductPage {
    total_pages: u32,
    products: Vec<Product>,
}

#[derive(Deserialize)]
struct Product {
    id: u64,
    title: String,
}

/// Tudo o que a conta tem, com DLCs e brindes.
#[derive(Deserialize)]
struct Owned {
    owned: Vec<u64>,
}

#[derive(Deserialize)]
struct Details {
    id: u64,
    title: String,
    #[serde(default)]
    dlcs: Value,
    #[serde(default)]
    expanded_dlcs: Vec<Product>,
}

#[derive(Default, Deserialize)]
struct Release {
    first_release_date: Option<String>,
    game: Option<Art>,
}

#[derive(Default, Deserialize)]
struct Art {
    vertical_cover: Option<Image>,
    background: Option<Image>,
}

#[derive(Deserialize)]
struct Image {
    url_format: String,
}

impl Image {
    fn url(self) -> String {
        self.url_format
            .replace("{formatter}", "")
            .replace("{ext}", "jpg")
    }
}

fn code_from_url(url: &Url) -> Option<String> {
    (url.host_str() == Some("embed.gog.com") && url.path() == "/on_login_success")
        .then(|| login::query(url, "code"))?
}

/// O gogdl devolve o token e o renova quando venceu.
async fn auth(app: &AppHandle, code: Option<&str>) -> Result<Option<Credentials>> {
    let file = Tool::Gogdl.config_dir(app)?.join(session::GOGDL_AUTH);
    let file = file.to_string_lossy();
    let code = code.map(|code| format!("--code={code}"));
    let mut args = vec!["--auth-config-path", &file, "auth"];
    args.extend(code.as_deref());
    let output = Tool::Gogdl.run_logged_in(app, &args, LOGIN_TIMEOUT).await?;
    // Em caso de erro ele responde `null` ou `{"error": true}`.
    Ok(serde_json::from_str(output.stdout.trim()).ok())
}

pub async fn log_in(app: &AppHandle) -> Result<Option<Identity>> {
    let login = Login {
        store: Store::Gog,
        url: Url::parse(LOGIN_URL).expect("endereço fixo"),
        finish: Finish::Url(code_from_url),
        user_agent: None,
        remember: false,
    };
    let Some(code) = login::ask(app, login).await? else {
        return Ok(None);
    };
    session::clear(app, Tool::Gogdl).await?;
    let credentials = auth(app, Some(&code))
        .await?
        .ok_or(Error::LoginRefused(Store::Gog))?;
    // Só para mostrar o nome: sem ele a conexão vale do mesmo jeito.
    let user = get_json::<UserData>(
        HTTP.get("https://embed.gog.com/userData.json")
            .bearer_auth(&credentials.access_token),
    )
    .await;
    Ok(Some(Identity {
        id: credentials.user_id,
        name: user.ok().and_then(|user| user.username),
    }))
}

pub async fn games(app: &AppHandle, with_cover: &HashSet<String>) -> Result<Vec<Imported>> {
    let token = auth(app, None)
        .await?
        .ok_or(Error::Session(Store::Gog))?
        .access_token;
    let mut products = Vec::new();
    for page in 1.. {
        let response = HTTP
            .get("https://embed.gog.com/account/getFilteredProducts")
            .query(&[("mediaType", "1"), ("page", &page.to_string())])
            .bearer_auth(&token)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        let page_data: ProductPage = parse(Store::Gog, &response)?;
        products.extend(page_data.products);
        if page >= page_data.total_pages {
            break;
        }
    }
    let mut games: Vec<Imported> = stream::iter(products)
        .map(|product| async {
            let release = if with_cover.contains(&product.id.to_string()) {
                Release::default()
            } else {
                // Sem arte agora, tenta de novo na próxima sincronização.
                release(product.id).await.unwrap_or_default()
            };
            to_imported(product, release)
        })
        .buffered(ART_REQUESTS)
        .collect()
        .await;
    if let Err(e) = add_extras(&mut games, &token).await {
        logs::error("DLCs da GOG", &e.to_string());
    }
    Ok(games)
}

/// As DLCs da conta. A biblioteca só lista os jogos; a lista do que é da pessoa traz
/// tudo, e a loja diz de qual jogo é cada uma.
async fn add_extras(games: &mut [Imported], token: &str) -> Result<()> {
    let library: Owned = get_json(
        HTTP.get("https://embed.gog.com/user/data/games")
            .bearer_auth(token),
    )
    .await?;
    let known: HashSet<&str> = games.iter().map(|g| g.store_game_id.as_str()).collect();
    let owned: HashSet<String> = library
        .owned
        .iter()
        .map(u64::to_string)
        .filter(|id| !known.contains(id.as_str()))
        .collect();
    if owned.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = games.iter().map(|g| g.store_game_id.clone()).collect();
    for batch in ids.chunks(PRODUCT_BATCH) {
        attach_extras(games, products(batch).await?, &owned);
    }
    // Algumas vêm só com o número: o nome é pedido à parte.
    let nameless: Vec<String> = games
        .iter()
        .flat_map(|game| &game.dlcs)
        .filter(|(_, title)| title.is_empty())
        .map(|(id, _)| id.clone())
        .collect();
    let mut names = HashMap::new();
    for batch in nameless.chunks(PRODUCT_BATCH) {
        let found = products(batch).await?;
        names.extend(found.into_iter().map(|p| (p.id.to_string(), p.title)));
    }
    for game in games {
        for (id, title) in &mut game.dlcs {
            if title.is_empty() {
                *title = names.get(id).cloned().unwrap_or_default();
            }
        }
        game.dlcs.retain(|(_, title)| !title.is_empty());
    }
    Ok(())
}

async fn products(ids: &[String]) -> Result<Vec<Details>> {
    get_json(
        HTTP.get("https://api.gog.com/products")
            .query(&[("ids", ids.join(",").as_str()), ("expand", "expanded_dlcs")]),
    )
    .await
}

fn attach_extras(games: &mut [Imported], details: Vec<Details>, owned: &HashSet<String>) {
    for product in details {
        let id = product.id.to_string();
        let Some(game) = games.iter_mut().find(|game| game.store_game_id == id) else {
            continue;
        };
        let titles: HashMap<u64, String> = product
            .expanded_dlcs
            .into_iter()
            .map(|dlc| (dlc.id, dlc.title))
            .collect();
        // Sem DLC, a GOG manda uma lista vazia no lugar do objeto.
        let list = product.dlcs["products"].as_array().into_iter().flatten();
        for id in list.filter_map(|dlc| dlc["id"].as_u64()) {
            if owned.contains(&id.to_string()) {
                let title = titles.get(&id).cloned().unwrap_or_default();
                game.dlcs.push((id.to_string(), title));
            }
        }
    }
}

/// Token válido para a API da conta, renovado pelo gogdl quando venceu.
pub async fn token(app: &AppHandle) -> Result<String> {
    Ok(auth(app, None)
        .await?
        .ok_or(Error::Session(Store::Gog))?
        .access_token)
}

async fn release(id: u64) -> Result<Release> {
    get_json(HTTP.get(format!(
        "https://gamesdb.gog.com/platforms/gog/external_releases/{id}"
    )))
    .await
}

fn to_imported(product: Product, release: Release) -> Imported {
    let art = release.game.unwrap_or_default();
    let background = art.background.map(Image::url);
    Imported {
        store_game_id: product.id.to_string(),
        title: product.title,
        release_year: release
            .first_release_date
            .and_then(|date| date.get(..4)?.parse().ok()),
        cover_url: art.vertical_cover.map(Image::url),
        banner_url: background.clone(),
        hero_url: background,
        ..Imported::default()
    }
}

/// O instalador da GOG, com ou sem Galaxy, registra cada jogo no Windows.
#[cfg(windows)]
pub fn read() -> Reading {
    use crate::library::{Installed, InstalledMap};
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};

    let mut games = InstalledMap::new();
    let Ok(root) =
        RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\WOW6432Node\\GOG.com\\Games")
    else {
        return Reading::new(games, ListState::Ok);
    };
    let (mut keys, mut with_path) = (0, 0);
    for id in root.enum_keys().flatten() {
        keys += 1;
        let Ok(key) = root.open_subkey(&id) else {
            continue;
        };
        let text = |name: &str| {
            key.get_value::<String, _>(name)
                .ok()
                .filter(|v| !v.is_empty())
        };
        with_path += usize::from(text("path").is_some());
        // `dependsOn` preenchido é DLC. A pasta some quando o jogo é apagado à mão.
        let Some(path) = text("path").filter(|path| std::path::Path::new(path).is_dir()) else {
            continue;
        };
        if text("dependsOn").is_none() {
            games.insert(
                id,
                Installed {
                    path,
                    version: text("ver"),
                    size_bytes: None,
                },
            );
        }
    }
    Reading::new(games, list_state(keys, with_path))
}

#[cfg(not(windows))]
pub fn read() -> Reading {
    Reading::empty(ListState::Ok)
}

/// Sem jogo instalado a chave não existe, então a lista nunca "falta".
#[cfg(any(windows, test))]
fn list_state(keys: usize, with_path: usize) -> ListState {
    if keys > 0 && with_path == 0 {
        ListState::Broken("nenhum jogo no registro do Windows tem a pasta")
    } else {
        ListState::Ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_login_code_only_from_gog() {
        let code = |url: &str| code_from_url(&Url::parse(url).unwrap());
        assert_eq!(
            code("https://embed.gog.com/on_login_success?origin=client&code=-aB_1"),
            Some("-aB_1".into())
        );
        for url in [
            LOGIN_URL,
            "https://embed.gog.com/on_login_success?origin=client",
            "https://exemplo.com/on_login_success?code=x",
        ] {
            assert_eq!(code(url), None, "{url}");
        }
    }

    #[test]
    fn puts_each_dlc_in_its_game() {
        let details: Vec<Details> = serde_json::from_str(
            r#"[{"id":1,"title":"Jogo","dlcs":{"products":[{"id":10,"link":"x"},{"id":11},{"id":12}]},
                 "expanded_dlcs":[{"id":10,"title":"Armadura"},{"id":12,"title":"Não tenho"}]},
                {"id":2,"title":"Sem DLC","dlcs":[]}]"#,
        )
        .unwrap();
        let game = |id: &str| Imported {
            store_game_id: id.into(),
            ..Imported::default()
        };
        let mut games = [game("1"), game("2")];
        let owned = HashSet::from(["10".to_owned(), "11".to_owned()]);
        attach_extras(&mut games, details, &owned);
        assert_eq!(
            games[0].dlcs,
            [
                ("10".to_owned(), "Armadura".to_owned()),
                ("11".to_owned(), String::new())
            ]
        );
        assert!(games[1].dlcs.is_empty());
    }

    #[test]
    fn converts_products() {
        let page: ProductPage = serde_json::from_str(
            r#"{"totalPages":1,"products":[{"id":1207658924,"title":"The Witcher","image":"//x"}]}"#,
        )
        .unwrap();
        let release: Release = serde_json::from_str(
            r#"{"first_release_date":"2007-10-26T00:00:00+0000","game":{
                "vertical_cover":{"url_format":"https://images.gog.com/a{formatter}.{ext}?namespace=gamesdb"},
                "background":null}}"#,
        )
        .unwrap();
        let game = to_imported(page.products.into_iter().next().unwrap(), release);
        assert_eq!(game.release_year, Some(2007));
        assert_eq!(
            game.cover_url.as_deref(),
            Some("https://images.gog.com/a.jpg?namespace=gamesdb")
        );
        assert_eq!(game.hero_url, None);
    }

    #[test]
    fn warns_only_when_no_game_key_has_a_folder() {
        assert_eq!(list_state(0, 0), ListState::Ok);
        assert_eq!(list_state(3, 1), ListState::Ok);
        assert!(matches!(list_state(3, 0), ListState::Broken(_)));
    }
}
