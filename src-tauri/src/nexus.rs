//! Mods do Nexus. O site manda um link `nxm://` quando a pessoa clica em "Mod Manager
//! Download"; a Arcádia baixa o arquivo e guarda numa pasta por jogo. Não instala, não
//! abre nem descompacta nada.
//!
//! O Nexus só aceita chave pessoal em testes: enquanto a Arcádia não estiver registrada
//! lá, isto só existe na Dev, na Teste e em compilações de desenvolvimento.
//! <https://help.nexusmods.com/article/114-api-acceptable-use-policy>

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use reqwest::{StatusCode, header};
use rusqlite::{Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::{OnceCell, Semaphore};

use crate::credentials::{self, SystemVault, Vault};
use crate::db::Database;
use crate::error::{Error, Result};
use crate::library::normalize_title;
use crate::nxm::{self, Link};
use crate::saves::file_name;
use crate::stores::HTTP;
use crate::{demo, logs};

pub const AVAILABLE: bool = cfg!(any(feature = "dev", feature = "clean", debug_assertions));

const API: &str = "https://api.nexusmods.com/v1";
const SITE: &str = "https://www.nexusmods.com";
const KEYS_PAGE: &str = "https://www.nexusmods.com/settings/api-keys";
const VAULT_KEY: &str = "nexus.account";
const CHANGED: &str = "mods-changed";
const ARRIVED: &str = "mod-arrived";
/// De quantos em quantos bytes a tela é avisada.
const REPORT_EVERY: u64 = 4 << 20;
/// O limite do cliente HTTP conta o download inteiro. Aqui vale outro, e uma conexão
/// parada cai antes.
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(12 * 3600);
const STALLED: Duration = Duration::from_secs(60);

/// Um arquivo por vez: vários cliques seguidos esperam a vez.
static TURN: Semaphore = Semaphore::const_new(1);
/// Os que estão baixando, e se a pessoa mandou cancelar.
static ACTIVE: Mutex<Option<HashMap<i64, bool>>> = Mutex::new(None);
/// O que chegou do site e a tela ainda não mostrou.
static ARRIVAL: Mutex<Option<Arrival>> = Mutex::new(None);

fn active() -> MutexGuard<'static, Option<HashMap<i64, bool>>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn cancelled(id: i64) -> bool {
    active()
        .as_ref()
        .and_then(|list| list.get(&id).copied())
        .unwrap_or(false)
}

/// Volta quando a pessoa cancelar, mesmo com o download na fila ou sem receber nada.
async fn until_cancelled(id: i64) {
    while !cancelled(id) {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

fn action(message: impl Into<String>) -> Error {
    Error::Action(message.into())
}

#[derive(Serialize, Deserialize)]
struct Account {
    key: String,
    name: String,
    premium: bool,
}

fn account(vault: &impl Vault) -> Result<Option<Account>> {
    credentials::load(vault, VAULT_KEY)?
        .map(|text| serde_json::from_str(&text).map_err(|_| Error::CorruptCredential))
        .transpose()
}

#[derive(Serialize)]
pub struct Status {
    available: bool,
    name: Option<String>,
    premium: bool,
    handler: nxm::Handler,
}

pub fn status() -> Result<Status> {
    // O exemplo não olha o cofre nem o registro de quem está usando o PC.
    let account = if AVAILABLE && !demo::requested() {
        account(&SystemVault)?
    } else {
        None
    };
    Ok(Status {
        available: AVAILABLE,
        premium: account.as_ref().is_some_and(|a| a.premium),
        handler: if account.is_some() {
            nxm::handler()
        } else {
            nxm::Handler::default()
        },
        name: account.map(|a| a.name),
    })
}

#[derive(Deserialize)]
struct Validated {
    name: String,
    #[serde(default)]
    is_premium: bool,
}

async fn get<T: DeserializeOwned>(key: &str, path: &str, query: &[(&str, String)]) -> Result<T> {
    let response = HTTP
        .get(format!("{API}{path}"))
        .query(query)
        // O `User-Agent` já leva nome e versão; o Nexus pede também estes.
        .header("Application-Name", "Arcadia")
        .header("Application-Version", env!("CARGO_PKG_VERSION"))
        .header("apikey", key)
        .send()
        .await?;
    match response.status() {
        StatusCode::UNAUTHORIZED => Err(action(
            "O Nexus Mods recusou a chave. Conecte de novo em Integrações.",
        )),
        StatusCode::TOO_MANY_REQUESTS => Err(action(
            "O Nexus Mods limitou os pedidos por agora. Tente de novo mais tarde.",
        )),
        _ => Ok(response.error_for_status()?.json().await?),
    }
}

pub async fn connect(key: &str) -> Result<()> {
    if demo::requested() {
        return Err(Error::Demo);
    }
    if !AVAILABLE {
        return Err(action("O Nexus Mods ainda não está ligado nesta versão."));
    }
    let key = key.trim();
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(action(
            "Essa chave não parece do Nexus Mods. Copie ela inteira.",
        ));
    }
    let user: Validated = get(key, "/users/validate.json", &[]).await?;
    let account = Account {
        key: key.to_owned(),
        name: user.name,
        premium: user.is_premium,
    };
    credentials::save(
        &SystemVault,
        VAULT_KEY,
        &serde_json::json!(account).to_string(),
    )?;
    // Com outro gerenciador recebendo os links, quem decide trocar é a pessoa.
    if nxm::handler().other.is_none() {
        nxm::take()?;
    }
    Ok(())
}

pub fn disconnect() -> Result<()> {
    nxm::give_back()?;
    credentials::delete(&SystemVault, VAULT_KEY)
}

/// Passa a receber os links do site, ou os devolve a quem os recebia.
pub fn receive_links(on: bool) -> Result<()> {
    if !on {
        return nxm::give_back();
    }
    if account(&SystemVault)?.is_none() {
        return Err(action("Conecte o Nexus Mods em Integrações."));
    }
    nxm::take()
}

pub fn open_keys_page(app: &AppHandle) -> Result<()> {
    Ok(app.opener().open_url(KEYS_PAGE, None::<&str>)?)
}

/// O que a tela mostra quando chega um link do site.
#[derive(Debug, Clone, Serialize)]
pub struct Arrival {
    error: Option<String>,
}

pub fn take_arrival() -> Option<Arrival> {
    ARRIVAL.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Um link vindo do navegador, pelos argumentos do programa.
pub fn receive(app: &AppHandle, args: impl IntoIterator<Item = String>) {
    let Some(link) = args.into_iter().find(|arg| nxm::is_link(arg)) else {
        return;
    };
    if !AVAILABLE || demo::requested() {
        return;
    }
    let error = begin(app, &link).err().map(|e| e.to_string());
    *ARRIVAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arrival { error });
    let _ = app.emit(ARRIVED, ());
}

fn begin(app: &AppHandle, link: &str) -> Result<()> {
    let link = nxm::parse(link)?;
    let account =
        account(&SystemVault)?.ok_or_else(|| action("Conecte o Nexus Mods em Integrações."))?;
    let root = root(app)?;
    let db = app.state::<Database>();
    let id = {
        let conn = db.lock();
        let Some(id) = register(&conn, &root, &link)? else {
            return Ok(());
        };
        let mut active = active();
        let list = active.get_or_insert_default();
        // O mesmo botão clicado duas vezes.
        if list.contains_key(&id) {
            return Ok(());
        }
        list.insert(id, false);
        id
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = tokio::select! {
            result = download(&app, &root, id, &link, &account.key) => result,
            () = until_cancelled(id) => Ok(()),
        };
        let db = app.state::<Database>();
        {
            let conn = db.lock();
            let stop = active()
                .as_mut()
                .and_then(|list| list.remove(&id))
                .unwrap_or(false);
            if stop {
                if let Err(e) = forget(&conn, &root, id) {
                    logs::error("mod cancelado", &e.to_string());
                }
            } else if let Err(e) = result {
                logs::error("mod do Nexus", &e.to_string());
                let _ = conn.execute(
                    "UPDATE mod_downloads SET state = 'failed', error = ?2 WHERE id = ?1",
                    (id, e.to_string()),
                );
            }
        }
        let _ = app.emit(CHANGED, ());
    });
    Ok(())
}

/// A linha do arquivo na lista. `None` se ele já está guardado.
fn register(conn: &Connection, root: &Path, link: &Link) -> Result<Option<i64>> {
    let known: Option<(i64, String, Option<String>)> = conn
        .query_row(
            "SELECT id, state, file FROM mod_downloads
              WHERE domain = ?1 AND mod_id = ?2 AND file_id = ?3",
            (&link.domain, link.mod_id, link.file_id),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    if let Some((id, state, file)) = known {
        let kept = file.is_some_and(|file| root.join(&link.domain).join(file).is_file());
        if state == "done" && kept {
            return Ok(None);
        }
        conn.execute(
            "UPDATE mod_downloads SET state = 'running', error = NULL, created_at = datetime('now')
              WHERE id = ?1",
            [id],
        )?;
        return Ok(Some(id));
    }
    conn.execute(
        "INSERT INTO mod_downloads (domain, mod_id, file_id) VALUES (?1, ?2, ?3)",
        (&link.domain, link.mod_id, link.file_id),
    )?;
    Ok(Some(conn.last_insert_rowid()))
}

/// `Downloads\Arcadia\Mods`, ou a pasta de dados se o Windows não disser qual é.
fn root(app: &AppHandle) -> Result<PathBuf> {
    // Os mods inventados do exemplo não podem apontar para arquivos de verdade.
    if demo::requested() {
        return Ok(app
            .path()
            .app_local_data_dir()?
            .join("exemplo")
            .join("Mods"));
    }
    let base = app
        .path()
        .download_dir()
        .or_else(|_| app.path().app_local_data_dir())?;
    let name = if cfg!(feature = "dev") {
        "Arcadia Dev"
    } else if cfg!(feature = "clean") {
        "Arcadia Teste"
    } else {
        "Arcadia"
    };
    Ok(base.join(name).join("Mods"))
}

#[derive(Deserialize)]
struct Server {
    #[serde(rename = "URI")]
    uri: String,
}

#[derive(Deserialize)]
struct ModInfo {
    /// Falta num mod escondido pelo autor.
    name: Option<String>,
}

#[derive(Deserialize)]
struct FileInfo {
    file_name: String,
    name: Option<String>,
    version: Option<String>,
    size_in_bytes: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
struct NexusGame {
    name: String,
    domain_name: String,
}

/// O endereço do arquivo. O pedido vai antes de esperar a vez, porque a autorização do
/// site vence; o endereço dura horas.
async fn address(link: &Link, key: &str) -> Result<String> {
    let query: Vec<(&str, String)> = match &link.grant {
        Some((grant, expires)) => {
            vec![("key", grant.clone()), ("expires", expires.to_string())]
        }
        None => Vec::new(),
    };
    let Link {
        domain,
        mod_id,
        file_id,
        ..
    } = link;
    let path = format!("/games/{domain}/mods/{mod_id}/files/{file_id}/download_link.json");
    let servers: Vec<Server> = get(key, &path, &query).await.map_err(|e| match &e {
        Error::Http(http) if http.status().is_some_and(|s| s.is_client_error()) => action(
            "O Nexus Mods não liberou este arquivo. O link pode ter vencido ou ser de outra conta: clique em Mod Manager Download de novo.",
        ),
        _ => e,
    })?;
    servers
        .into_iter()
        .map(|server| server.uri)
        .find(|uri| uri.starts_with("https://"))
        .ok_or_else(|| action("O Nexus Mods não informou de onde baixar. Tente de novo."))
}

async fn download(app: &AppHandle, root: &Path, id: i64, link: &Link, key: &str) -> Result<()> {
    // A tela já mostra a linha enquanto os nomes não chegam.
    let _ = app.emit(CHANGED, ());
    let url = address(link, key).await?;
    let Link {
        domain,
        mod_id,
        file_id,
        ..
    } = link;
    let base = format!("/games/{domain}");
    let info: FileInfo = get(
        key,
        &format!("{base}/mods/{mod_id}/files/{file_id}.json"),
        &[],
    )
    .await?;
    let about: ModInfo = get(key, &format!("{base}/mods/{mod_id}.json"), &[]).await?;
    let game: NexusGame = get(key, &format!("{base}.json"), &[]).await?;
    let dir = root.join(domain);
    let name = {
        let db = app.state::<Database>();
        let conn = db.lock();
        let name = free_name(&conn, &dir, link, &info.file_name)?;
        conn.execute(
            "UPDATE mod_downloads SET game_name = ?2, name = ?3, label = ?4, version = ?5,
                    file = ?6, total_bytes = ?7 WHERE id = ?1",
            (
                id,
                &game.name,
                about.name.or_else(|| info.name.clone()),
                &info.name,
                &info.version,
                &name,
                info.size_in_bytes.map(|n| n as i64),
            ),
        )?;
        match_game(&conn, domain, &game.name)?;
        name
    };
    let _ = app.emit(CHANGED, ());
    let _turn = TURN.acquire().await.map_err(|e| action(e.to_string()))?;
    std::fs::create_dir_all(&dir)?;
    let part = dir.join(format!("{name}.part"));
    let mut reported = 0;
    let done = fetch(&url, &part, info.size_in_bytes, |done, total| {
        if reported == 0 || done - reported >= REPORT_EVERY {
            reported = done;
            let _ = app.state::<Database>().lock().execute(
                "UPDATE mod_downloads SET done_bytes = ?2, total_bytes = coalesce(?3, total_bytes)
                  WHERE id = ?1",
                (id, done as i64, total.map(|n| n as i64)),
            );
            let _ = app.emit(CHANGED, ());
        }
    })
    .await?;
    std::fs::rename(&part, dir.join(&name))?;
    app.state::<Database>().lock().execute(
        "UPDATE mod_downloads SET state = 'done', done_bytes = ?2, total_bytes = ?2 WHERE id = ?1",
        (id, done as i64),
    )?;
    Ok(())
}

/// Baixa para `part`, continuando de onde parou.
async fn fetch(
    url: &str,
    part: &Path,
    expected: Option<u64>,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<u64> {
    let mut have = std::fs::metadata(part).map_or(0, |m| m.len());
    if expected.is_some_and(|size| have > size) {
        std::fs::remove_file(part)?;
        have = 0;
    }
    if have > 0 && expected == Some(have) {
        return Ok(have);
    }
    let mut request = HTTP.get(url).timeout(DOWNLOAD_LIMIT);
    if have > 0 {
        request = request.header(header::RANGE, format!("bytes={have}-"));
    }
    let mut response = request.send().await?.error_for_status()?;
    let resumed = response.status() == StatusCode::PARTIAL_CONTENT;
    let mut done = if resumed { have } else { 0 };
    let total = response.content_length().map(|n| n + done).or(expected);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(part)?;
    loop {
        let chunk = tokio::time::timeout(STALLED, response.chunk())
            .await
            .map_err(|_| action("O download parou no meio. Clique em Mod Manager Download de novo para continuar."))??;
        let Some(chunk) = chunk else { break };
        file.write_all(&chunk)?;
        done += chunk.len() as u64;
        progress(done, total);
    }
    file.flush()?;
    if [total, expected]
        .into_iter()
        .flatten()
        .any(|size| size != done)
    {
        drop(file);
        // Maior ou menor que o prometido, não dá para continuar dele.
        std::fs::remove_file(part)?;
        return Err(action(
            "O arquivo veio incompleto. Baixe de novo pelo site.",
        ));
    }
    Ok(done)
}

/// O nome do arquivo na pasta. O do Nexus já leva os números do mod; se mesmo assim
/// outro arquivo usar o nome, ganha um número na frente. Quem já tem nome fica com ele.
fn free_name(conn: &Connection, dir: &Path, link: &Link, wanted: &str) -> Result<String> {
    let own: Option<String> = conn
        .query_row(
            "SELECT file FROM mod_downloads WHERE domain = ?1 AND mod_id = ?2 AND file_id = ?3",
            (&link.domain, link.mod_id, link.file_id),
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    if let Some(own) = own {
        return Ok(file_name(&own));
    }
    let base = file_name(wanted);
    let mut name = base.clone();
    let mut tries = 1;
    loop {
        // O download passa antes por `<nome>.part`, que também não pode ser de outro.
        let part = format!("{name}.part");
        let listed: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM mod_downloads
                             WHERE domain = ?1
                               AND (file COLLATE NOCASE IN (?2, ?3)
                                    OR file || '.part' = ?2 COLLATE NOCASE))",
            (&link.domain, &name, &part),
            |row| row.get(0),
        )?;
        // O que está na pasta e fora da lista pode ser da pessoa.
        if !listed && !dir.join(&name).exists() && !dir.join(&part).exists() {
            return Ok(name);
        }
        name = match tries {
            1 => format!("{}-{base}", link.file_id),
            _ => format!("{}-{tries}-{base}", link.file_id),
        };
        tries += 1;
    }
}

/// O mesmo jogo, mesmo que um dos nomes venha com mais coisa em volta, como
/// `The Elder Scrolls V: Skyrim Special Edition` e `Skyrim Special Edition`.
fn same_game(ours: &str, nexus: &str) -> bool {
    ours == nexus || (nexus.contains(' ') && format!(" {ours} ").ends_with(&format!(" {nexus} ")))
}

/// Liga o jogo do Nexus a um da biblioteca, se houver só um candidato. Senão a pessoa
/// escolhe.
fn match_game(conn: &Connection, domain: &str, name: &str) -> Result<()> {
    let known: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM nexus_games WHERE domain = ?1)",
        [domain],
        |row| row.get(0),
    )?;
    if known {
        return Ok(());
    }
    let name = normalize_title(name);
    let mut stmt = conn.prepare("SELECT id, group_id, title_normalized FROM games")?;
    let all: Vec<(i64, Option<i64>, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut found: Vec<_> = all.iter().filter(|(_, _, title)| *title == name).collect();
    if found.is_empty() {
        found = all
            .iter()
            .filter(|(_, _, title)| same_game(title, &name))
            .collect();
    }
    if let Some((first, group, _)) = found.first()
        && found.iter().all(|(_, other, _)| other == group)
    {
        link_game(conn, domain, *first)?;
    }
    Ok(())
}

fn link_game(conn: &Connection, domain: &str, game: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO nexus_games (domain, game_id) VALUES (?1, ?2)
         ON CONFLICT (domain) DO UPDATE SET game_id = excluded.game_id",
        (domain, game),
    )?;
    Ok(())
}

/// A pessoa disse de qual jogo são os mods. `version` é o jogo dentro do grupo.
pub fn assign(app: &AppHandle, id: i64, version: i64) -> Result<()> {
    let db = app.state::<Database>();
    let conn = db.lock();
    let domain: Option<String> = conn
        .query_row(
            "SELECT domain FROM mod_downloads WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(domain) = domain {
        link_game(&conn, &domain, version)?;
        let _ = app.emit(CHANGED, ());
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    id: i64,
    /// O jogo da biblioteca, se a Arcádia souber qual é.
    group: Option<i64>,
    /// O nome dele, ou o que o Nexus usa.
    game: String,
    name: Option<String>,
    label: Option<String>,
    version: Option<String>,
    state: String,
    error: Option<String>,
    done_bytes: i64,
    total_bytes: Option<i64>,
}

pub fn list(conn: &Connection, group: Option<i64>) -> Result<Vec<Item>> {
    let mut stmt = conn.prepare(
        "SELECT m.id, gr.id, coalesce(gr.title, m.game_name, m.domain), m.name, m.label,
                m.version, m.state, m.error, m.done_bytes, m.total_bytes
           FROM mod_downloads m
           LEFT JOIN nexus_games n ON n.domain = m.domain
           LEFT JOIN games g ON g.id = n.game_id
           LEFT JOIN game_groups gr ON gr.id = g.group_id
          WHERE ?1 IS NULL OR gr.id = ?1
          ORDER BY m.state = 'running' DESC, m.created_at DESC, m.id DESC",
    )?;
    let rows = stmt.query_map([group], |row| {
        Ok(Item {
            id: row.get(0)?,
            group: row.get(1)?,
            game: row.get(2)?,
            name: row.get(3)?,
            label: row.get(4)?,
            version: row.get(5)?,
            state: row.get(6)?,
            error: row.get(7)?,
            done_bytes: row.get(8)?,
            total_bytes: row.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Os que ficaram pela metade quando a Arcádia fechou.
pub fn recover(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE mod_downloads SET state = 'failed', error = ?1 WHERE state = 'running'",
        ["A Arcádia fechou no meio do download. Clique em Mod Manager Download de novo para continuar."],
    )?;
    Ok(())
}

/// Há um mod baixando agora?
pub fn busy() -> bool {
    active().as_ref().is_some_and(|list| !list.is_empty())
}

fn stored(conn: &Connection, id: i64) -> Result<Option<(String, Option<String>)>> {
    Ok(conn
        .query_row(
            "SELECT domain, file FROM mod_downloads WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

/// Apaga o arquivo e tira da lista. Só mexe em `<pasta dos mods>/<jogo>`.
fn forget(conn: &Connection, root: &Path, id: i64) -> Result<()> {
    if let Some((domain, Some(file))) = stored(conn, id)?
        && nxm::valid_domain(&domain)
    {
        let dir = root.join(domain);
        // O nome já foi limpo ao gravar; limpar de novo garante que não saia da pasta.
        let file = file_name(&file);
        for name in [format!("{file}.part"), file] {
            match std::fs::remove_file(dir.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        // Com mais alguma coisa dentro, a pasta fica.
        let _ = std::fs::remove_dir(dir);
    }
    conn.execute("DELETE FROM mod_downloads WHERE id = ?1", [id])?;
    Ok(())
}

/// Cancela o que está baixando ou apaga o que já foi guardado.
pub fn discard(app: &AppHandle, id: i64) -> Result<()> {
    let root = root(app)?;
    let db = app.state::<Database>();
    let conn = db.lock();
    if let Some(stop) = active().as_mut().and_then(|list| list.get_mut(&id)) {
        // Quem está baixando larga o arquivo e limpa.
        *stop = true;
        return Ok(());
    }
    forget(&conn, &root, id)?;
    let _ = app.emit(CHANGED, ());
    Ok(())
}

/// Mostra o arquivo no Explorador.
pub fn reveal(app: &AppHandle, id: i64) -> Result<()> {
    let found = stored(&app.state::<Database>().lock(), id)?;
    let path = match found {
        Some((domain, Some(file))) => root(app)?.join(domain).join(file),
        _ => return Ok(()),
    };
    if !path.is_file() {
        return Err(action(
            "O arquivo não está mais na pasta. Baixe de novo pelo site.",
        ));
    }
    Ok(app.opener().reveal_item_in_dir(path)?)
}

/// Abre a página do mod, na aba dos arquivos.
pub fn open_page(app: &AppHandle, id: i64) -> Result<()> {
    let page: Option<String> = app
        .state::<Database>()
        .lock()
        .query_row(
            "SELECT domain || '/mods/' || mod_id FROM mod_downloads WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(page) = page {
        app.opener()
            .open_url(format!("{SITE}/{page}?tab=files"), None::<&str>)?;
    }
    Ok(())
}

/// A lista de jogos do Nexus, pedida uma vez enquanto o app está aberto.
static GAMES: OnceCell<Vec<NexusGame>> = OnceCell::const_new();

fn find_domain(games: &[NexusGame], title: &str) -> Option<String> {
    let title = normalize_title(title);
    let named = |test: &dyn Fn(&str) -> bool| {
        games
            .iter()
            .filter(|game| test(&normalize_title(&game.name)))
            // O nome mais comprido é o mais específico.
            .max_by_key(|game| game.name.len())
            .map(|game| game.domain_name.clone())
            .filter(|domain| nxm::valid_domain(domain))
    };
    named(&|name| name == title).or_else(|| named(&|name| same_game(&title, name)))
}

/// Abre a página do jogo no Nexus. Sem saber qual é, a lista de jogos.
pub async fn open_game(app: &AppHandle, group: i64) -> Result<()> {
    let (title, known) = {
        let db = app.state::<Database>();
        let conn = db.lock();
        let title: Option<String> = conn
            .query_row(
                "SELECT title FROM game_groups WHERE id = ?1",
                [group],
                |r| r.get(0),
            )
            .optional()?;
        let known: Option<String> = conn
            .query_row(
                "SELECT n.domain FROM nexus_games n JOIN games g ON g.id = n.game_id
                  WHERE g.group_id = ?1 LIMIT 1",
                [group],
                |row| row.get(0),
            )
            .optional()?;
        (title.unwrap_or_default(), known)
    };
    let mut domain = known;
    if domain.is_none()
        && AVAILABLE
        && !demo::requested()
        && let Ok(Some(account)) = account(&SystemVault)
        && let Ok(games) = GAMES
            .get_or_try_init(|| get(&account.key, "/games.json", &[]))
            .await
    {
        domain = find_domain(games, &title);
    }
    let page = match domain {
        Some(domain) => format!("{SITE}/{domain}"),
        None => format!("{SITE}/games"),
    };
    Ok(app.opener().open_url(page, None::<&str>)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::tests::MemoryVault;

    fn library() -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        db.lock()
            .execute_batch(
                "INSERT INTO games (id, title, title_normalized) VALUES
                     (1, 'The Elder Scrolls V: Skyrim Special Edition', 'the elder scrolls v skyrim special edition'),
                     (2, 'Stardew Valley', 'stardew valley'),
                     (3, 'Inside', 'inside');",
            )
            .unwrap();
        crate::grouping::regroup(&db.lock()).unwrap();
        (dir, db)
    }

    fn link(domain: &str, file_id: i64) -> Link {
        Link {
            domain: domain.into(),
            mod_id: 10,
            file_id,
            grant: None,
        }
    }

    #[test]
    fn finds_the_game_in_the_library() {
        let (_dir, db) = library();
        let conn = db.lock();
        for (domain, name) in [
            ("skyrimspecialedition", "Skyrim Special Edition"),
            ("stardewvalley", "Stardew Valley"),
            ("outro", "Outro Jogo"),
        ] {
            let id = register(&conn, Path::new("x"), &link(domain, 1))
                .unwrap()
                .unwrap();
            conn.execute(
                "UPDATE mod_downloads SET game_name = ?2 WHERE id = ?1",
                (id, name),
            )
            .unwrap();
            match_game(&conn, domain, name).unwrap();
        }
        let items = list(&conn, None).unwrap();
        let game = |name: &str| items.iter().find(|i| i.game.contains(name)).unwrap();
        assert!(game("Skyrim").group.is_some());
        assert!(game("Stardew").group.is_some());
        assert!(game("Outro").group.is_none());
        assert_eq!(list(&conn, game("Stardew").group).unwrap().len(), 1);
        // Uma palavra só casaria com jogo demais.
        assert!(!same_game("dentro inside", "inside"));
    }

    #[test]
    fn finds_the_nexus_page_of_a_game() {
        let games: Vec<NexusGame> = serde_json::from_str(
            r#"[{"name": "Skyrim", "domain_name": "skyrim"},
                {"name": "Skyrim Special Edition", "domain_name": "skyrimspecialedition"},
                {"name": "Estranho Jogo", "domain_name": "../x"}]"#,
        )
        .unwrap();
        let find = |title| find_domain(&games, title);
        assert_eq!(find("Skyrim").as_deref(), Some("skyrim"));
        assert_eq!(
            find("The Elder Scrolls V: Skyrim Special Edition").as_deref(),
            Some("skyrimspecialedition")
        );
        assert_eq!(find("Estranho Jogo"), None);
        assert_eq!(find("Hades"), None);
    }

    #[test]
    fn keeps_one_row_per_file_and_only_deletes_its_own() {
        let (dir, db) = library();
        let conn = db.lock();
        let first = link("jogo", 1);
        let folder = dir.path().join("jogo");
        let id = register(&conn, dir.path(), &first).unwrap().unwrap();
        let name = free_name(&conn, &folder, &first, "../../Mod: a?.zip").unwrap();
        assert!(!name.contains(['/', '\\', ':', '?']));
        conn.execute(
            "UPDATE mod_downloads SET state = 'done', file = ?2 WHERE id = ?1",
            (id, &name),
        )
        .unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(&name), "x").unwrap();
        std::fs::write(folder.join("da pessoa.txt"), "x").unwrap();

        // Já guardado: nada a baixar. Outro arquivo com o mesmo nome não passa por cima.
        assert_eq!(register(&conn, dir.path(), &first).unwrap(), None);
        let free =
            |file_id, wanted| free_name(&conn, &folder, &link("jogo", file_id), wanted).unwrap();
        assert_eq!(free(2, name.as_str()), format!("2-{name}"));
        // Nem quando o nome com número também já é de outro, ou da pessoa.
        std::fs::write(folder.join(format!("2-{name}")), "x").unwrap();
        assert_eq!(free(2, name.as_str()), format!("2-2-{name}"));
        assert_eq!(free(2, "da pessoa.txt"), "2-da pessoa.txt");
        // Nem o arquivo temporário: nem o de outro download, nem um que já estava lá.
        let temporary = format!("{name}.part");
        let other = free_name(&conn, &folder, &link("jogo", 2), &temporary).unwrap();
        assert_eq!(other, format!("2-{temporary}"));
        std::fs::write(folder.join("solto.zip.part"), "x").unwrap();
        assert_eq!(free(2, "solto.zip"), "2-solto.zip");
        // Baixar de novo o mesmo arquivo mantém o nome.
        assert_eq!(free(1, "outro.zip"), name);

        forget(&conn, dir.path(), id).unwrap();
        assert!(!folder.join(&name).exists());
        assert!(folder.join("da pessoa.txt").exists());
        assert!(list(&conn, None).unwrap().is_empty());
    }

    #[test]
    fn a_download_cut_by_closing_can_start_again() {
        let (dir, db) = library();
        let conn = db.lock();
        let id = register(&conn, dir.path(), &link("jogo", 1)).unwrap();
        recover(&conn).unwrap();
        let item = &list(&conn, None).unwrap()[0];
        assert_eq!(item.state, "failed");
        assert!(item.error.is_some());
        assert_eq!(register(&conn, dir.path(), &link("jogo", 1)).unwrap(), id);
        assert!(list(&conn, None).unwrap()[0].error.is_none());
    }

    #[test]
    fn the_account_lives_in_the_vault() {
        let vault = MemoryVault::default();
        assert!(account(&vault).unwrap().is_none());
        credentials::save(
            &vault,
            VAULT_KEY,
            r#"{"key": "k", "name": "Ana", "premium": false}"#,
        )
        .unwrap();
        assert_eq!(account(&vault).unwrap().unwrap().name, "Ana");
        credentials::save(&vault, VAULT_KEY, "lixo").unwrap();
        assert!(account(&vault).is_err());
    }

    #[test]
    fn cancelling_does_not_wait_for_the_turn() {
        tauri::async_runtime::block_on(async {
            let id = -1;
            active().get_or_insert_default().insert(id, false);
            let limit = Duration::from_secs(5);
            assert!(
                tokio::time::timeout(Duration::from_millis(300), until_cancelled(id))
                    .await
                    .is_err()
            );
            active().get_or_insert_default().insert(id, true);
            let queue = Semaphore::new(0);
            let cancelled = tokio::time::timeout(limit, async {
                tokio::select! {
                    _ = queue.acquire() => false,
                    () = until_cancelled(id) => true,
                }
            })
            .await;
            active().get_or_insert_default().remove(&id);
            assert_eq!(cancelled.ok(), Some(true));
        });
    }

    /// Um servidor local que entrega `body` e entende `Range`.
    async fn serve(body: &'static [u8]) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = vec![0; 4096];
                let read = socket.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..read]).to_lowercase();
                let from: usize = request
                    .split_once("range: bytes=")
                    .and_then(|(_, rest)| rest.split('-').next()?.parse().ok())
                    .unwrap_or(0);
                let status = if from > 0 {
                    "206 Partial Content"
                } else {
                    "200 OK"
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len() - from
                );
                socket.write_all(head.as_bytes()).await.unwrap();
                socket.write_all(&body[from..]).await.unwrap();
            }
        });
        format!("http://{address}/")
    }

    #[test]
    fn downloads_resumes_and_checks_the_size() {
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let part = dir.path().join("mod.zip.part");
            let url = serve(b"abcdef").await;
            std::fs::write(&part, "abc").unwrap();
            let done = fetch(&url, &part, Some(6), |_, _| ()).await.unwrap();
            assert_eq!(done, 6);
            assert_eq!(std::fs::read(&part).unwrap(), b"abcdef");

            std::fs::remove_file(&part).unwrap();
            // O servidor entregou tudo o que prometeu, mas não o que o Nexus informou.
            assert!(fetch(&url, &part, Some(9), |_, _| ()).await.is_err());
            assert!(!part.exists());
        });
    }
}
