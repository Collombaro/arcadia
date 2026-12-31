//! Steam: biblioteca pela Web API oficial, instalados pelos arquivos do cliente.
//!
//! A pessoa entra pelo site da Steam ou cola uma chave da Web API. Do site fica só o
//! token de renovação, no cofre; ele rende um token de acesso a cada sincronização.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::{StreamExt, stream};
use reqwest::multipart::Form;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Url};
use tokio::sync::Mutex;
use tokio::time::Instant;

use super::{HTTP, Identity, ListState, Reading, get_json, parse, vdf};
use crate::credentials::{self, SystemVault};
use crate::error::{Error, Result};
use crate::library::{Imported, Installed, InstalledMap, Store};
use crate::login::{self, Finish, Login};
use crate::logs;

pub const KEY_PAGE: &str = "https://steamcommunity.com/dev/apikey";
const API: &str = "https://api.steampowered.com";
const ART: &str = "https://shared.akamai.steamstatic.com/store_item_assets";
/// Jogos por consulta à loja; o pedido vai no endereço, que tem limite.
const STORE_BATCH: usize = 50;
const EXTRA_REQUESTS: usize = 4;
/// DLC e trilha sonora, no tipo que a loja informa.
const EXTRA_KINDS: [u32; 2] = [4, 11];
const VAULT_KEY: &str = "steam.api-key";
const VAULT_SESSION: &str = "steam.session";
const LOGIN_URL: &str = "https://store.steampowered.com/login/?redir=about%2F";
const RENEW_URL: &str = "https://login.steampowered.com/jwt/finalizelogin";
const STORE_HOST: &str = "store.steampowered.com";
const REFRESH_COOKIE: &str = "steamRefresh_steam";
const ACCESS_COOKIE: &str = "steamLoginSecure";
/// Bit de "totalmente instalado" em `StateFlags`.
const FULLY_INSTALLED: u32 = 4;
const UPDATE_RUNNING: u32 = 256;
const UPDATE_PAUSED: u32 = 512;
const UPDATE_STARTED: u32 = 1024;

#[derive(Deserialize)]
struct Envelope<T> {
    response: T,
}

#[derive(Deserialize)]
struct OwnedGames {
    /// Ausente quando a Steam não deixa ver os jogos do perfil.
    game_count: Option<u32>,
    #[serde(default)]
    games: Vec<OwnedGame>,
}

#[derive(Deserialize)]
struct OwnedGame {
    appid: u32,
    name: Option<String>,
    #[serde(default)]
    playtime_forever: i64,
    #[serde(default)]
    rtime_last_played: i64,
}

#[derive(Deserialize)]
struct StoreItems {
    #[serde(default)]
    store_items: Vec<StoreItem>,
}

#[derive(Deserialize)]
struct StoreItem {
    appid: Option<u32>,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "type")]
    kind: u32,
    #[serde(default)]
    related_items: Related,
    #[serde(default)]
    assets: Assets,
    #[serde(default)]
    release: ReleaseDates,
}

#[derive(Default, Deserialize)]
struct Related {
    parent_appid: Option<u32>,
}

/// O que a loja sabe da conta. Aqui só interessa o que não é jogo.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoreAccount {
    rg_owned_apps: Vec<u32>,
}

#[derive(Default, Deserialize)]
struct Assets {
    /// `steam/apps/620/${FILENAME}?t=1700000000`
    asset_url_format: Option<String>,
    library_capsule: Option<String>,
    header: Option<String>,
    library_hero: Option<String>,
}

#[derive(Default, Deserialize)]
struct ReleaseDates {
    original_release_date: Option<i64>,
    steam_release_date: Option<i64>,
}

#[derive(Deserialize)]
struct Vanity {
    steamid: Option<String>,
}

#[derive(Deserialize)]
struct Players {
    players: Vec<Player>,
}

#[derive(Deserialize)]
struct Player {
    personaname: String,
}

/// Os cookies de login da Steam têm a forma `id||token`.
#[derive(Debug, Clone, PartialEq)]
struct Token {
    steam_id: String,
    value: String,
}

impl Token {
    fn parse(cookie: &str) -> Option<Self> {
        let cookie = cookie.replace("%7C", "|").replace("%7c", "|");
        let (id, value) = cookie.split_once("||")?;
        (is_steam_id(id) && !value.is_empty()).then(|| Self {
            steam_id: id.to_owned(),
            value: value.to_owned(),
        })
    }
}

/// O que autoriza as consultas à Web API.
enum Access {
    Key(String),
    Token(String),
}

impl Access {
    fn param(&self) -> (&str, &str) {
        match self {
            Access::Key(key) => ("key", key),
            Access::Token(token) => ("access_token", token),
        }
    }

    fn refused(&self) -> Error {
        match self {
            Access::Key(_) => {
                Error::Steam("A Steam recusou a chave. Confira se ela foi copiada inteira.")
            }
            Access::Token(_) => Error::Session(Store::Steam),
        }
    }
}

#[derive(Deserialize)]
struct Renewal {
    /// Ausente quando a Steam recusa o token.
    #[serde(default)]
    transfer_info: Vec<Transfer>,
}

/// Endereço que entrega o cookie de acesso de um dos sites da Steam.
#[derive(Deserialize)]
struct Transfer {
    url: Url,
    params: HashMap<String, String>,
}

fn cookie(response: &reqwest::Response, name: &str) -> Option<Token> {
    response
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|header| header.to_str().ok()?.split(';').next()?.split_once('='))
        .find(|(key, _)| *key == name)
        .and_then(|(_, value)| Token::parse(value))
}

fn form<'a>(fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> Form {
    fields.into_iter().fold(Form::new(), |form, (name, value)| {
        form.text(name.to_owned(), value.to_owned())
    })
}

/// Os mesmos passos do site da Steam. Devolve o token de acesso e, se a Steam
/// trocar, o novo token de renovação.
async fn renew(session: &Token) -> Result<(Access, Option<Token>)> {
    let refused = || Error::Session(Store::Steam);
    let response = HTTP
        .post(RENEW_URL)
        .header("Origin", "https://store.steampowered.com")
        .header("Referer", "https://store.steampowered.com/")
        .multipart(form([
            ("nonce", session.value.as_str()),
            ("sessionid", "0123456789abcdef01234567"),
            ("redir", "https://store.steampowered.com/about/"),
        ]))
        .send()
        .await?
        .error_for_status()?;
    let renewed = cookie(&response, REFRESH_COOKIE).filter(|token| token != session);
    let renewal: Renewal = parse(Store::Steam, &response.bytes().await?)?;
    let transfer = renewal
        .transfer_info
        .into_iter()
        .find(|transfer| {
            transfer.url.scheme() == "https" && transfer.url.host_str() == Some(STORE_HOST)
        })
        .ok_or_else(refused)?;
    let fields = transfer
        .params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .chain([("steamID", session.steam_id.as_str())]);
    let response = HTTP
        .post(transfer.url)
        .multipart(form(fields))
        .send()
        .await?
        .error_for_status()?;
    let access = cookie(&response, ACCESS_COOKIE).ok_or_else(refused)?;
    Ok((Access::Token(access.value), renewed))
}

fn save_session(token: &Token) -> Result<()> {
    let text = format!("{}||{}", token.steam_id, token.value);
    credentials::save(&SystemVault, VAULT_SESSION, &text)
}

/// Login no site da Steam, por senha ou QR code. `None` se a pessoa fechar a janela.
pub async fn log_in(app: &AppHandle) -> Result<Option<Identity>> {
    let login = Login {
        store: Store::Steam,
        url: Url::parse(LOGIN_URL).expect("endereço fixo"),
        finish: Finish::Cookie(REFRESH_COOKIE),
        user_agent: None,
        remember: false,
    };
    let Some(value) = login::ask(app, login).await? else {
        return Ok(None);
    };
    let session = Token::parse(&value).ok_or(Error::LoginRefused(Store::Steam))?;
    let (access, renewed) = renew(&session).await?;
    let id = session.steam_id.clone();
    fetch(&access, &id).await?;
    // Só para mostrar o nome: sem ele a conexão vale do mesmo jeito.
    let name = persona(&access, &id).await.ok().flatten();
    save_session(&renewed.unwrap_or(session))?;
    credentials::delete(&SystemVault, VAULT_KEY)?;
    Ok(Some(Identity { id, name }))
}

/// O último acesso, para não renovar o login a cada jogo da lista.
static RECENT: Mutex<Option<(Instant, String)>> = Mutex::const_new(None);
const REUSE: Duration = Duration::from_secs(30 * 60);

async fn shared_access() -> Result<Access> {
    let mut recent = RECENT.lock().await;
    if let Some((since, token)) = recent.as_ref()
        && since.elapsed() < REUSE
    {
        return Ok(Access::Token(token.clone()));
    }
    let access = access().await?;
    if let Access::Token(token) = &access {
        *recent = Some((Instant::now(), token.clone()));
    }
    Ok(access)
}

async fn access() -> Result<Access> {
    if let Some(text) = credentials::load(&SystemVault, VAULT_SESSION)? {
        let session = Token::parse(&text).ok_or(Error::CorruptCredential)?;
        let (access, renewed) = renew(&session).await?;
        if let Some(token) = renewed {
            save_session(&token)?;
        }
        return Ok(access);
    }
    credentials::load(&SystemVault, VAULT_KEY)?
        .map(Access::Key)
        .ok_or(Error::Session(Store::Steam))
}

async fn call<T: serde::de::DeserializeOwned>(
    method: &str,
    access: &Access,
    params: &[(&str, &str)],
) -> Result<T> {
    let request = HTTP
        .get(format!("{API}/{method}/"))
        .query(&[access.param()])
        .query(params);
    match get_json::<Envelope<T>>(request).await {
        Ok(envelope) => Ok(envelope.response),
        Err(Error::Http(e)) if matches!(e.status().map(|s| s.as_u16()), Some(401 | 403)) => {
            Err(access.refused())
        }
        Err(e) => Err(e),
    }
}

#[derive(Debug, PartialEq)]
enum Profile {
    Id(String),
    Vanity(String),
}

fn is_steam_id(text: &str) -> bool {
    text.len() == 17 && text.starts_with("7656") && text.bytes().all(|b| b.is_ascii_digit())
}

/// Aceita o SteamID64, o endereço do perfil ou o nome personalizado.
fn parse_profile(text: &str) -> Option<Profile> {
    let parts: Vec<_> = text.split('/').filter(|part| !part.is_empty()).collect();
    let after = |name| {
        let index = parts.iter().position(|part| *part == name)?;
        parts.get(index + 1).copied()
    };
    let word = match (after("profiles"), after("id")) {
        (Some(id), _) => return is_steam_id(id).then(|| Profile::Id(id.into())),
        (None, Some(name)) => name,
        (None, None) if parts.len() == 1 => parts[0],
        _ => return None,
    };
    Some(if is_steam_id(word) {
        Profile::Id(word.into())
    } else {
        Profile::Vanity(word.into())
    })
}

/// Confere a chave e o perfil na Steam antes de guardar.
pub async fn connect(key: &str, profile: &str) -> Result<Identity> {
    if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Steam("A chave da Steam tem 32 letras e números."));
    }
    let access = Access::Key(key.to_owned());
    let id = match parse_profile(profile) {
        None => {
            return Err(Error::Steam(
                "Perfil não reconhecido. Cole o endereço do seu perfil ou o SteamID64.",
            ));
        }
        Some(Profile::Id(id)) => id,
        Some(Profile::Vanity(name)) => call::<Vanity>(
            "ISteamUser/ResolveVanityURL/v1",
            &access,
            &[("vanityurl", &name)],
        )
        .await?
        .steamid
        .ok_or(Error::Steam("A Steam não encontrou esse perfil."))?,
    };
    let name = persona(&access, &id)
        .await?
        .ok_or(Error::Steam("A Steam não encontrou esse perfil."))?;
    fetch(&access, &id).await?;
    credentials::save(&SystemVault, VAULT_KEY, key)?;
    credentials::delete(&SystemVault, VAULT_SESSION)?;
    Ok(Identity {
        id,
        name: Some(name),
    })
}

async fn persona(access: &Access, id: &str) -> Result<Option<String>> {
    let found: Players = call(
        "ISteamUser/GetPlayerSummaries/v2",
        access,
        &[("steamids", id)],
    )
    .await?;
    Ok(found.players.into_iter().next().map(|p| p.personaname))
}

pub fn forget() -> Result<()> {
    credentials::delete(&SystemVault, VAULT_SESSION)?;
    credentials::delete(&SystemVault, VAULT_KEY)
}

/// Os jogos da conta e os que a Família Steam compartilha com ela.
/// `family_before` são os da última vez, que ficam se a consulta falhar.
pub async fn games(steam_id: &str, family_before: Vec<Imported>) -> Result<Vec<Imported>> {
    let access = access().await?;
    let mut games = fetch(&access, steam_id).await?;
    // A família só responde ao login dentro do app, não à chave da Web API.
    if matches!(access, Access::Token(_)) {
        let shared = family(&access, steam_id).await.unwrap_or_else(|e| {
            logs::error("Família Steam", &e.to_string());
            family_before
        });
        let owned: HashSet<String> = games.iter().map(|g| g.store_game_id.clone()).collect();
        games.extend(
            shared
                .into_iter()
                .filter(|game| !owned.contains(&game.store_game_id)),
        );
    }
    for batch in games.chunks_mut(STORE_BATCH) {
        // Sem a resposta da loja, os jogos entram sem arte e a próxima
        // sincronização tenta de novo.
        let appids = batch
            .iter()
            .filter_map(|game| game.store_game_id.parse().ok());
        if let Ok(items) = store_items(appids).await {
            add_store_data(batch, items);
        }
    }
    // A loja só mostra o que a conta tem para quem entrou pelo app.
    if let Access::Token(token) = &access
        && let Err(e) = add_extras(&mut games, steam_id, token).await
    {
        logs::error("DLCs da Steam", &e.to_string());
    }
    Ok(games)
}

/// DLCs e trilhas sonoras da conta, cada uma no seu jogo.
async fn add_extras(games: &mut [Imported], steam_id: &str, token: &str) -> Result<()> {
    let account: StoreAccount = get_json(
        HTTP.get(format!("https://{STORE_HOST}/dynamicstore/userdata/"))
            .header("Cookie", format!("{ACCESS_COOKIE}={steam_id}%7C%7C{token}")),
    )
    .await?;
    let known: HashSet<u32> = games
        .iter()
        .filter_map(|game| game.store_game_id.parse().ok())
        .collect();
    let others: Vec<u32> = account
        .rg_owned_apps
        .into_iter()
        .filter(|appid| !known.contains(appid))
        .collect();
    let batches: Vec<Vec<u32>> = others.chunks(STORE_BATCH).map(<[u32]>::to_vec).collect();
    let mut answers = stream::iter(batches)
        .map(|batch| store_items(batch.into_iter()))
        .buffer_unordered(EXTRA_REQUESTS);
    while let Some(items) = answers.next().await {
        attach_extras(games, items?);
    }
    Ok(())
}

fn attach_extras(games: &mut [Imported], items: Vec<StoreItem>) {
    for item in items {
        let (Some(appid), Some(parent)) = (item.appid, item.related_items.parent_appid) else {
            continue;
        };
        if !EXTRA_KINDS.contains(&item.kind) || item.name.is_empty() {
            continue;
        }
        let parent = parent.to_string();
        if let Some(game) = games.iter_mut().find(|game| game.store_game_id == parent) {
            game.dlcs.push((appid.to_string(), item.name));
        }
    }
}

/// As conquistas de um jogo e o que a pessoa já conseguiu, como a Steam responde.
pub enum Achievements {
    None,
    /// `GetSchemaForGame` e `GetPlayerAchievements`, que só aceitam a chave.
    Stats(Value, Value),
    /// `GetGameAchievements` e `GetUserAchievements`, que aceitam o login.
    Player(Value, Value),
}

/// Uma pergunta ao `IPlayerService`. Ele responde 200 e vazio até quando recusa; o
/// que houve vem no cabeçalho.
async fn ask_player(method: &str, access: &Access, params: &[(&str, &str)]) -> Result<Value> {
    let response = HTTP
        .get(format!("{API}/IPlayerService/{method}/v1/"))
        .query(&[access.param()])
        .query(params)
        .send()
        .await?;
    let refused = || {
        // O acesso guardado não serve mais: o próximo pedido renova o login.
        if let Ok(mut recent) = RECENT.try_lock() {
            *recent = None;
        }
        access.refused()
    };
    if matches!(response.status().as_u16(), 401 | 403) {
        return Err(refused());
    }
    let response = response.error_for_status()?;
    let result = response.headers().get("x-eresult").cloned();
    match result.as_ref().and_then(|value| value.to_str().ok()) {
        // 42: não há nada, como num jogo sem conquistas.
        None | Some("1" | "42") => {}
        // 5 e 15: login inválido e acesso negado.
        Some("5" | "15") => return Err(refused()),
        Some(code) => {
            return Err(Error::Response {
                store: Store::Steam,
                reason: format!("{method}: {code}"),
            });
        }
    }
    Ok(parse::<Envelope<Value>>(Store::Steam, &response.bytes().await?)?.response)
}

pub async fn achievements(steam_id: &str, appid: &str) -> Result<Achievements> {
    let access = shared_access().await?;
    let app = [("appid", appid)];
    if let Access::Token(_) = &access {
        let language = ("language", crate::lang::steam());
        let schema = ask_player("GetGameAchievements", &access, &[app[0], language]).await?;
        if schema["achievements"].as_array().is_none_or(Vec::is_empty) {
            return Ok(Achievements::None);
        }
        let user = [app[0], ("steamid", steam_id)];
        let player = ask_player("GetUserAchievements", &access, &user).await?;
        return Ok(Achievements::Player(schema, player));
    }
    let ask = async |method: &str, extra: &[(&str, &str)]| {
        let response = HTTP
            .get(format!("{API}/ISteamUserStats/{method}/"))
            .query(&[access.param(), ("l", crate::lang::steam())])
            .query(&app)
            .query(extra)
            .send()
            .await?;
        match response.status().as_u16() {
            // Só é "sem conquistas" quando a Steam diz: um pedido recusado também é 400.
            400 => {
                let failed = response.error_for_status_ref().map(drop);
                let answer: Value = response.json().await.unwrap_or_default();
                if answer["playerstats"]["error"].is_string() {
                    return Ok(Value::Null);
                }
                failed.map(|()| Value::Null).map_err(Error::from)
            }
            401 | 403 => Err(Error::Steam(
                "A Steam não mostrou as conquistas. Deixe \"Detalhes dos jogos\" público na privacidade do perfil ou conecte com a chave da Web API.",
            )),
            _ => Ok(response.error_for_status()?.json().await?),
        }
    };
    let player = ask("GetPlayerAchievements/v1", &[("steamid", steam_id)]).await?;
    if player.is_null() {
        return Ok(Achievements::None);
    }
    // Sem o esquema faltam só os ícones.
    let schema = ask("GetSchemaForGame/v2", &[]).await.unwrap_or_default();
    Ok(Achievements::Stats(schema, player))
}

/// Artes e ano de lançamento. Os jogos novos têm um código no endereço da arte,
/// que só a loja informa.
async fn store_items(appids: impl Iterator<Item = u32>) -> Result<Vec<StoreItem>> {
    let ids: Vec<_> = appids.map(|appid| json!({ "appid": appid })).collect();
    let input = json!({
        "ids": ids,
        "context": { "language": "brazilian", "country_code": "BR" },
        "data_request": { "include_assets": true, "include_release": true },
    });
    let request = HTTP
        .get(format!("{API}/IStoreBrowseService/GetItems/v1/"))
        .query(&[("input_json", input.to_string())]);
    let envelope: Envelope<StoreItems> = get_json(request).await?;
    Ok(envelope.response.store_items)
}

/// As artes de um jogo na loja da Steam, que não pede login para mostrá-las.
#[derive(Default)]
pub struct StoreArt {
    pub cover: Option<String>,
    pub banner: Option<String>,
    pub hero: Option<String>,
}

pub async fn art(appids: &[u32]) -> Result<HashMap<u32, StoreArt>> {
    let mut found = HashMap::new();
    for batch in appids.chunks(STORE_BATCH) {
        for item in store_items(batch.iter().copied()).await? {
            if let Some(appid) = item.appid {
                found.insert(appid, item.assets.into());
            }
        }
    }
    Ok(found)
}

impl From<Assets> for StoreArt {
    fn from(assets: Assets) -> Self {
        let art = |file: Option<String>| {
            let path = assets.asset_url_format.as_ref()?;
            Some(format!("{ART}/{}", path.replace("${FILENAME}", &file?)))
        };
        Self {
            cover: art(assets.library_capsule),
            banner: art(assets.header),
            hero: art(assets.library_hero),
        }
    }
}

fn add_store_data(games: &mut [Imported], items: Vec<StoreItem>) {
    let mut items: HashMap<_, _> = items
        .into_iter()
        .filter_map(|item| Some((item.appid?.to_string(), item)))
        .collect();
    for game in games {
        let Some(StoreItem {
            assets, release, ..
        }) = items.remove(&game.store_game_id)
        else {
            continue;
        };
        let art = StoreArt::from(assets);
        game.cover_url = art.cover;
        game.hero_url = art.hero.or(art.banner.clone());
        game.banner_url = art.banner;
        game.release_year = release
            .original_release_date
            .or(release.steam_release_date)
            .filter(|date| *date > 0)
            .map(year);
    }
}

/// Ano, em UTC, de segundos desde 1970 (algoritmo `civil_from_days`).
fn year(seconds: i64) -> i64 {
    let days = seconds.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day_of_year = day - (365 * year + year / 4 - year / 100);
    // O ano do algoritmo começa em março.
    year + era * 400 + i64::from(day_of_year >= 306)
}

async fn fetch(access: &Access, steam_id: &str) -> Result<Vec<Imported>> {
    let owned = call::<OwnedGames>(
        "IPlayerService/GetOwnedGames/v1",
        access,
        &[
            ("steamid", steam_id),
            ("include_appinfo", "true"),
            ("include_played_free_games", "true"),
        ],
    )
    .await?;
    to_imported(owned)
}

#[derive(Deserialize, Default)]
struct FamilyGroup {
    /// Número grande demais para o JSON, então a Steam manda como texto.
    #[serde(default)]
    family_groupid: Option<Value>,
}

#[derive(Deserialize, Default)]
struct SharedLibrary {
    #[serde(default)]
    apps: Vec<SharedApp>,
}

#[derive(Deserialize)]
struct SharedApp {
    appid: u32,
    #[serde(default)]
    owner_steamids: Vec<Value>,
    name: Option<String>,
    /// Diferente de 0: o jogo não entra no compartilhamento.
    #[serde(default)]
    exclude_reason: i64,
    /// 1 é jogo.
    #[serde(default = "game_type")]
    app_type: i64,
}

fn game_type() -> i64 {
    1
}

fn number_text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

/// Consulta não oficial, a mesma que a loja da Steam usa.
async fn family(access: &Access, steam_id: &str) -> Result<Vec<Imported>> {
    let group = call::<FamilyGroup>(
        "IFamilyGroupsService/GetFamilyGroupForUser/v1",
        access,
        &[("steamid", steam_id)],
    )
    .await?;
    let Some(group) = group.family_groupid.map(|id| number_text(&id)) else {
        return Ok(Vec::new());
    };
    if group == "0" {
        return Ok(Vec::new());
    }
    let library = call::<SharedLibrary>(
        "IFamilyGroupsService/GetSharedLibraryApps/v1",
        access,
        &[
            ("family_groupid", group.as_str()),
            ("steamid", steam_id),
            ("include_own", "true"),
            ("include_excluded", "false"),
            ("include_non_games", "false"),
            ("language", crate::lang::steam()),
            ("max_apps", "20000"),
        ],
    )
    .await?;
    Ok(shared_games(library, steam_id))
}

/// Só o que é dos outros: o que a pessoa tem já vem da lista dela.
fn shared_games(library: SharedLibrary, steam_id: &str) -> Vec<Imported> {
    library
        .apps
        .into_iter()
        .filter(|app| app.exclude_reason == 0 && app.app_type == 1)
        .filter_map(|app| {
            let owners: Vec<_> = app.owner_steamids.iter().map(number_text).collect();
            if owners.is_empty() || owners.iter().any(|id| id == steam_id) {
                return None;
            }
            Some(Imported {
                store_game_id: app.appid.to_string(),
                title: app.name.unwrap_or_else(|| format!("App {}", app.appid)),
                family: owners.len() as u32,
                ..Imported::default()
            })
        })
        .collect()
}

fn to_imported(owned: OwnedGames) -> Result<Vec<Imported>> {
    if owned.game_count.is_none() {
        return Err(Error::Steam(
            "A Steam não mostrou os jogos desse perfil. Use a chave da mesma conta ou deixe \"Detalhes dos jogos\" público na privacidade do perfil.",
        ));
    }
    Ok(owned
        .games
        .into_iter()
        .map(|game| Imported {
            store_game_id: game.appid.to_string(),
            title: game.name.unwrap_or_else(|| format!("App {}", game.appid)),
            minutes: game.playtime_forever,
            last_played: (game.rtime_last_played > 0).then_some(game.rtime_last_played),
            ..Imported::default()
        })
        .collect())
}

/// Pasta do cliente da Steam.
pub fn root() -> Option<PathBuf> {
    #[cfg(windows)]
    let root = {
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Valve\\Steam")
            .and_then(|key| key.get_value::<String, _>("SteamPath"))
            .ok()
            .map(PathBuf::from)
    };
    #[cfg(not(windows))]
    let root = super::env_dir("HOME").map(|home| home.join(".local/share/Steam"));
    root.filter(|path| path.is_dir())
}

fn read_vdf(path: &Path) -> Option<vdf::Value> {
    let bytes = std::fs::read(path).ok()?;
    Some(vdf::parse(&String::from_utf8_lossy(&bytes)))
}

#[derive(Debug, PartialEq, Serialize)]
pub struct LocalAccount {
    pub id: String,
    name: String,
}

/// A última conta que entrou no cliente da Steam.
pub fn local_account(root: &Path) -> Option<LocalAccount> {
    let file = read_vdf(&root.join("config/loginusers.vdf"))?;
    let users = file.get("users")?.entries();
    let (id, user) = users
        .iter()
        .find(|(_, user)| user.text("MostRecent") == Some("1"))
        .or(users.first())?;
    Some(LocalAccount {
        id: id.clone(),
        name: user.text("PersonaName").unwrap_or(id).to_owned(),
    })
}

/// O que a Steam anota de um jogo instalado ou a caminho.
pub struct Manifest {
    pub id: String,
    pub flags: u32,
    pub installed: Installed,
    /// Onde ela junta o que está baixando.
    pub downloading: PathBuf,
    pub downloaded: u64,
    pub to_download: u64,
    pub to_stage: u64,
}

impl Manifest {
    pub fn is_installed(&self) -> bool {
        self.flags & FULLY_INSTALLED != 0
    }

    pub fn is_downloading(&self) -> bool {
        self.flags & (UPDATE_RUNNING | UPDATE_STARTED) != 0
    }

    pub fn is_paused(&self) -> bool {
        self.flags & UPDATE_PAUSED != 0
    }
}

/// Lê os `appmanifest_*.acf` de cada pasta de biblioteca e conta quantos havia.
/// Pastas de discos desligados são puladas.
fn walk(root: &Path) -> (Vec<Manifest>, usize) {
    let mut files = 0;
    let mut folders = vec![root.to_owned()];
    if let Some(file) = read_vdf(&root.join("steamapps/libraryfolders.vdf"))
        && let Some(list) = file.get("libraryfolders")
    {
        folders.extend(
            list.entries()
                .iter()
                .filter_map(|(_, folder)| folder.text("path").map(PathBuf::from)),
        );
    }
    let mut games = Vec::new();
    for apps in folders.iter().map(|folder| folder.join("steamapps")) {
        for entry in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            files += 1;
            let Some(file) = read_vdf(&entry.path()) else {
                continue;
            };
            let Some(state) = file.get("AppState") else {
                continue;
            };
            let (Some(id), Some(dir)) = (state.text("appid"), state.text("installdir")) else {
                continue;
            };
            let number = |name| state.text(name).and_then(|n| n.parse().ok()).unwrap_or(0);
            games.push(Manifest {
                id: id.to_owned(),
                flags: state
                    .text("StateFlags")
                    .and_then(|f| f.parse().ok())
                    .unwrap_or(0),
                installed: Installed {
                    path: apps.join("common").join(dir).display().to_string(),
                    version: state.text("buildid").map(str::to_owned),
                    size_bytes: state.text("SizeOnDisk").and_then(|size| size.parse().ok()),
                },
                downloading: apps.join("downloading").join(id),
                downloaded: number("BytesDownloaded"),
                to_download: number("BytesToDownload"),
                to_stage: number("BytesToStage"),
            });
        }
    }
    (games, files)
}

/// `root` é `None` sem a Steam no PC.
pub fn read(root: Option<&Path>) -> Reading {
    let Some(root) = root else {
        return Reading::empty(ListState::Ok);
    };
    let (games, state) = scan(root);
    Reading::new(installed(games), state)
}

/// Os manifestos e a situação da lista, numa leitura só.
pub fn scan(root: &Path) -> (Vec<Manifest>, ListState) {
    let (games, files) = walk(root);
    let list = root.join("steamapps/libraryfolders.vdf");
    let state = if files > 0 && games.is_empty() {
        ListState::Broken("nenhum appmanifest pôde ser lido")
    } else if !list.exists() {
        ListState::Missing("o libraryfolders.vdf não existe")
    } else if read_vdf(&list).is_none_or(|file| file.get("libraryfolders").is_none()) {
        ListState::Broken("o libraryfolders.vdf não tem o bloco libraryfolders")
    } else {
        ListState::Ok
    };
    (games, state)
}

pub fn installed(games: Vec<Manifest>) -> InstalledMap {
    games
        .into_iter()
        .filter(Manifest::is_installed)
        .map(|game| (game.id, game.installed))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_each_dlc_in_its_game() {
        let account: StoreAccount =
            serde_json::from_str(r#"{"rgWishlist":[1],"rgOwnedApps":[292030,378649]}"#).unwrap();
        assert_eq!(account.rg_owned_apps, [292030, 378649]);
        let items: StoreItems = serde_json::from_value(json!({"store_items": [
            {"appid": 378649, "name": "Hearts of Stone", "type": 4, "related_items": {"parent_appid": 292030}},
            {"appid": 5, "name": "Demo", "type": 1, "related_items": {"parent_appid": 292030}},
            {"appid": 6, "name": "De um jogo que não tenho", "type": 4, "related_items": {"parent_appid": 7}},
            {"appid": 8, "success": 1}
        ]}))
        .unwrap();
        let mut games = [Imported {
            store_game_id: "292030".into(),
            ..Imported::default()
        }];
        attach_extras(&mut games, items.store_items);
        assert_eq!(
            games[0].dlcs,
            [("378649".to_owned(), "Hearts of Stone".to_owned())]
        );
    }

    #[test]
    fn keeps_only_what_others_share() {
        let library: SharedLibrary = serde_json::from_value(json!({"apps": [
            {"appid": 10, "name": "Só meu", "owner_steamids": ["76561197960287930"]},
            {"appid": 20, "name": "De dois", "owner_steamids": ["1", "2"], "rt_playtime": 9},
            {"appid": 30, "name": "Meu e de outro", "owner_steamids": ["1", "76561197960287930"]},
            {"appid": 40, "name": "Fora", "owner_steamids": ["1"], "exclude_reason": 3},
            {"appid": 50, "name": "Programa", "owner_steamids": ["1"], "app_type": 2}
        ]}))
        .unwrap();
        let shared = shared_games(library, "76561197960287930");
        assert_eq!(
            shared
                .iter()
                .map(|g| (g.title.as_str(), g.family))
                .collect::<Vec<_>>(),
            [("De dois", 2)]
        );
    }

    #[test]
    fn reads_the_profile_in_any_form() {
        let id = "76561197960287930";
        for text in [
            id.to_owned(),
            format!("https://steamcommunity.com/profiles/{id}/"),
            format!("steamcommunity.com/profiles/{id}/games"),
        ] {
            assert_eq!(parse_profile(&text), Some(Profile::Id(id.into())), "{text}");
        }
        for text in ["gabe", "https://steamcommunity.com/id/gabe/"] {
            assert_eq!(
                parse_profile(text),
                Some(Profile::Vanity("gabe".into())),
                "{text}"
            );
        }
        for text in [
            "",
            "https://steamcommunity.com/",
            "steamcommunity.com/profiles/123",
        ] {
            assert_eq!(parse_profile(text), None, "{text}");
        }
    }

    #[test]
    fn reads_login_cookies() {
        let token = Token {
            steam_id: "76561197960287930".into(),
            value: "aaa.bbb.ccc".into(),
        };
        for text in [
            "76561197960287930%7C%7Caaa.bbb.ccc",
            "76561197960287930||aaa.bbb.ccc",
        ] {
            assert_eq!(Token::parse(text).as_ref(), Some(&token), "{text}");
        }
        for text in ["", "76561197960287930||", "abc||aaa", "aaa.bbb.ccc"] {
            assert_eq!(Token::parse(text), None, "{text}");
        }
        let refused: Renewal = serde_json::from_str(r#"{"success":false,"error":8}"#).unwrap();
        assert!(refused.transfer_info.is_empty());
    }

    #[test]
    fn converts_owned_games() {
        let json = r#"{"response":{"game_count":2,"games":[
            {"appid":620,"name":"Portal 2","playtime_forever":1140,"rtime_last_played":1700000000,"img_icon_url":"x"},
            {"appid":10,"name":"Counter-Strike","playtime_forever":0,"rtime_last_played":0}]}}"#;
        let owned = serde_json::from_str::<Envelope<OwnedGames>>(json)
            .unwrap()
            .response;
        let games = to_imported(owned).unwrap();
        assert_eq!(
            (games[0].minutes, games[0].last_played),
            (1140, Some(1_700_000_000))
        );
        assert_eq!(
            (games[1].title.as_str(), games[1].last_played),
            ("Counter-Strike", None)
        );

        let items = r#"{"response":{"store_items":[
            {"item_type":0,"id":620,"success":1,"appid":620,"assets":{
                "asset_url_format":"steam/apps/620/${FILENAME}?t=17","library_capsule":"abc/library_600x900.jpg","header":"header.jpg"},
             "release":{"steam_release_date":1303171200}},
            {"id":999,"success":15}]}}"#;
        let items = serde_json::from_str::<Envelope<StoreItems>>(items).unwrap();
        let mut games = games;
        add_store_data(&mut games, items.response.store_items);
        assert_eq!(
            games[0].cover_url.as_deref(),
            Some(
                "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/620/abc/library_600x900.jpg?t=17"
            )
        );
        assert_eq!(games[0].hero_url, games[0].banner_url);
        assert_eq!(
            (games[0].release_year, games[1].release_year),
            (Some(2011), None)
        );
        for (seconds, expected) in [
            (0, 1970),
            (946_684_799, 1999),
            (946_684_800, 2000),
            (1_709_164_800, 2024),
        ] {
            assert_eq!(year(seconds), expected);
        }

        let private = serde_json::from_str::<Envelope<OwnedGames>>(r#"{"response":{}}"#).unwrap();
        assert!(to_imported(private.response).is_err());
        let empty =
            serde_json::from_str::<Envelope<OwnedGames>>(r#"{"response":{"game_count":0}}"#);
        assert_eq!(to_imported(empty.unwrap().response).unwrap(), []);
    }

    #[test]
    fn finds_installed_games_and_the_local_account() {
        let dir = tempfile::tempdir().unwrap();
        let (root, other) = (dir.path().join("Steam"), dir.path().join("Jogos"));
        for folder in [
            root.join("steamapps"),
            root.join("config"),
            other.join("steamapps"),
        ] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let escaped = other.display().to_string().replace('\\', "\\\\");
        std::fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!("\"libraryfolders\" {{ \"0\" {{ \"path\" \"Z:\\\\sumiu\" }} \"1\" {{ \"path\" \"{escaped}\" }} }}"),
        )
        .unwrap();
        let manifest = |id: u32, flags: u32| {
            format!(
                "\"AppState\" {{ \"appid\" \"{id}\" \"StateFlags\" \"{flags}\" \"installdir\" \"Jogo {id}\" \"SizeOnDisk\" \"5000000000\" }}"
            )
        };
        std::fs::write(root.join("steamapps/appmanifest_1.acf"), manifest(1, 4)).unwrap();
        std::fs::write(root.join("steamapps/appmanifest_2.acf"), manifest(2, 1026)).unwrap();
        std::fs::write(other.join("steamapps/appmanifest_3.acf"), manifest(3, 6)).unwrap();
        let games = read(Some(&root)).games;
        let mut ids: Vec<_> = games.keys().map(String::as_str).collect();
        ids.sort();
        assert_eq!(ids, ["1", "3"]);
        assert_eq!(games["3"].size_bytes, Some(5_000_000_000));
        assert!(Path::new(&games["3"].path).ends_with("steamapps/common/Jogo 3"));

        assert_eq!(local_account(&root), None);
        std::fs::write(
            root.join("config/loginusers.vdf"),
            r#""users" { "1" { "PersonaName" "A" "MostRecent" "0" } "2" { "PersonaName" "B" "MostRecent" "1" } }"#,
        )
        .unwrap();
        let account = local_account(&root).unwrap();
        assert_eq!((account.id.as_str(), account.name.as_str()), ("2", "B"));
    }

    #[test]
    fn tells_when_the_lists_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("steamapps")).unwrap();
        let state = || read(Some(root)).state;
        assert_eq!(read(None).state, ListState::Ok);
        assert!(matches!(state(), ListState::Missing(_)));

        let list = root.join("steamapps/libraryfolders.vdf");
        std::fs::write(&list, "\"libraryfolders\" { }").unwrap();
        assert_eq!(state(), ListState::Ok);

        std::fs::write(&list, "\"outro\" { }").unwrap();
        assert!(matches!(state(), ListState::Broken(_)));

        std::fs::write(&list, "\"libraryfolders\" { }").unwrap();
        std::fs::write(root.join("steamapps/appmanifest_1.acf"), "lixo").unwrap();
        assert!(matches!(state(), ListState::Broken(_)));

        // Um entendido, mesmo ainda baixando, já basta.
        std::fs::write(
            root.join("steamapps/appmanifest_2.acf"),
            "\"AppState\" { \"appid\" \"2\" \"installdir\" \"x\" }",
        )
        .unwrap();
        assert_eq!(state(), ListState::Ok);
    }
}
