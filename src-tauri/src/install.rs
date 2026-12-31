//! Instalar, atualizar, verificar e desinstalar, com uma fila de um download por vez.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::Notify;

use crate::db::Database;
use crate::error::{Error, Fix, Result};
use crate::library::{Store, normalize_title};
use crate::play::Playing;
use crate::session::{self, Session};
use crate::tools::Tool;
use crate::transfer::Transfer;
use crate::{installs, logs, settings, sizes, sync};

const CLI_TIMEOUT: Duration = Duration::from_secs(600);
/// Para adotar um jogo da Amazon, o Nile lê e confere o jogo inteiro.
const NILE_IMPORT_TIMEOUT: Duration = Duration::from_secs(6 * 60 * 60);
const IDLE: Duration = Duration::from_secs(5);
/// Avisa a tela de downloads.
const EVENT: &str = "downloads-changed";
/// A tela não precisa de mais que isto.
const REFRESH: Duration = Duration::from_secs(1);

/// Velocidade e tempo que falta de cada download em andamento. Não vão para o banco:
/// só valem enquanto a CLI roda.
static LIVE: LazyLock<Mutex<HashMap<i64, Transfer>>> = LazyLock::new(Mutex::default);
/// Acorda a fila quando há algo novo nela.
static WAKE: Notify = Notify::const_new();
/// Cópias recém-adotadas cuja verificação espera a janela dos jogos achados fechar:
/// começando antes, ela ocuparia a CLI que os próximos jogos precisam.
static HELD: LazyLock<Mutex<HashSet<i64>>> = LazyLock::new(Mutex::default);
/// Pausa entre as tentativas de usar uma CLI ocupada por pouco tempo.
const RETRY: Duration = Duration::from_millis(500);

fn held() -> std::sync::MutexGuard<'static, HashSet<i64>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Segura na fila o que for desta cópia. Vale só com o app aberto.
pub fn hold(copy_id: i64) {
    held().insert(copy_id);
}

pub fn unhold(copy_id: i64) {
    held().remove(&copy_id);
}

pub fn release_held() {
    held().clear();
    WAKE.notify_one();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Install,
    Update,
    Verify,
}

impl Action {
    fn as_str(self) -> &'static str {
        match self {
            Action::Install => "install",
            Action::Update => "update",
            Action::Verify => "verify",
        }
    }
}

struct Copy {
    store: Store,
    id: String,
    installed: bool,
    path: Option<String>,
}

fn copy(conn: &Connection, id: i64) -> Result<Copy> {
    let (store, store_id, installed, path): (String, String, bool, Option<String>) = conn
        .query_row(
            "SELECT store, store_game_id, installed, install_path FROM copies WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
    Ok(Copy {
        store: Store::parse(&store).ok_or_else(|| action("loja desconhecida"))?,
        id: store_id,
        installed,
        path,
    })
}

fn action(message: impl Into<String>) -> Error {
    Error::Action(message.into())
}

/// Pasta onde os jogos da loja são instalados.
pub fn folder(app: &AppHandle, store: Store) -> Result<PathBuf> {
    if let Some(dir) = settings::install_dir(&app.state::<Database>().lock(), store)? {
        return Ok(dir.into());
    }
    let base = if cfg!(windows) {
        PathBuf::from("C:\\Games\\Arcadia")
    } else {
        app.path().home_dir()?.join("Games/Arcadia")
    };
    Ok(base.join(store.to_string()))
}

pub fn announce(app: &AppHandle) {
    let _ = app.emit(EVENT, ());
}

fn open(app: &AppHandle, url: String) -> Result<()> {
    Ok(app.opener().open_url(url, None::<&str>)?)
}

/// Mostra o pedido na lista até a Steam começar; `steam_downloads.rs` segue daí.
pub fn wait_for_steam(conn: &Connection, copy_id: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO downloads (copy_id, target_dir)
         SELECT ?1, '' WHERE NOT EXISTS (
             SELECT 1 FROM downloads
              WHERE copy_id = ?1 AND state IN ('queued', 'running', 'paused'))",
        [copy_id],
    )?;
    Ok(())
}

/// A tela de downloads da Steam, para pausar ou cancelar por lá.
pub fn open_steam_downloads(app: &AppHandle) -> Result<()> {
    open(app, "steam://open/downloads".into())
}

/// Põe na fila. A Steam instala e verifica pelo próprio programa. `drive` troca o
/// disco de uma instalação e fica valendo para as próximas da mesma loja.
pub fn enqueue(app: &AppHandle, copy_id: i64, wanted: Action, drive: Option<&str>) -> Result<()> {
    let db = app.state::<Database>();
    let copy = copy(&db.lock(), copy_id)?;
    if copy.store == Store::Manual {
        return Err(action(
            "Este jogo foi adicionado à mão: não há de onde baixar.",
        ));
    }
    if copy.store == Store::Itch {
        return match wanted {
            Action::Install => open(app, format!("itch://install?game_id={}", copy.id)),
            _ => Err(action("Atualize e verifique pelo app da itch.io.")),
        };
    }
    if copy.store == Store::Steam {
        let verb = match wanted {
            Action::Install => "install",
            Action::Update => return Err(action("A Steam atualiza os jogos sozinha.")),
            Action::Verify => "validate",
        };
        open(app, format!("steam://{verb}/{}", copy.id))?;
        if wanted == Action::Install && !copy.installed {
            wait_for_steam(&db.lock(), copy_id)?;
            announce(app);
        }
        return Ok(());
    }
    if wanted != Action::Install && !copy.installed {
        return Err(action("o jogo não está instalado"));
    }
    let dir = match (&copy.path, wanted) {
        (Some(path), Action::Update | Action::Verify) => PathBuf::from(path),
        _ => match drive {
            Some(drive) => {
                check_drive(drive)?;
                let dir = sizes::folder_on(drive, copy.store);
                sizes::remember(&db.lock(), copy.store, &dir)?;
                dir.into()
            }
            None => folder(app, copy.store)?,
        },
    };
    let conn = db.lock();
    let pending: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM downloads
          WHERE copy_id = ?1 AND state IN ('queued', 'running', 'paused'))",
        [copy_id],
        |row| row.get(0),
    )?;
    if pending {
        return Err(action("este jogo já está na fila"));
    }
    // Uma tentativa que falhou deixou arquivos: cancelar esta também precisa apagá-los.
    let dir = dir.to_string_lossy();
    let left: Option<(Option<String>, Option<i64>)> = conn
        .query_row(
            "SELECT created_dir, reused_at FROM downloads
              WHERE copy_id = ?1 AND state = 'failed' AND action = ?2 AND target_dir = ?3",
            (copy_id, wanted.as_str(), &dir),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (created, reused) = left.unwrap_or_default();
    // O que aconteceu antes com este jogo não interessa mais.
    conn.execute(
        "DELETE FROM downloads WHERE copy_id = ?1 AND state IN ('done', 'failed', 'cancelled')",
        [copy_id],
    )?;
    conn.execute(
        "INSERT INTO downloads (copy_id, target_dir, action, created_dir, reused_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        (copy_id, &dir, wanted.as_str(), created, reused),
    )?;
    drop(conn);
    announce(app);
    WAKE.notify_one();
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: i64,
    /// Id do grupo na biblioteca.
    pub game: i64,
    pub title: String,
    pub store: Store,
    pub action: String,
    pub state: String,
    pub progress: f64,
    pub error: Option<String>,
    pub fix: Option<String>,
    /// Onde o jogo vai ficar.
    pub folder: String,
    pub copy_id: i64,
    pub done_bytes: Option<i64>,
    pub total_bytes: Option<i64>,
    /// Quanto o jogo ocupa no disco, que é mais do que ele baixa.
    pub disk_bytes: Option<i64>,
    /// Bytes por segundo e segundos que faltam, só enquanto baixa.
    pub speed: Option<i64>,
    pub left: Option<i64>,
    /// Quanto falta no disco, quando foi isso que parou o download.
    pub missing_bytes: Option<i64>,
    pub waiting: Option<Waiting>,
}

/// Por que um download da fila ainda não começou.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase", tag = "for")]
pub enum Waiting {
    /// Um jogo aberto.
    Game { title: String },
    /// O horário escolhido, em minutos desde a meia-noite.
    Hour { minutes: u32 },
    /// Outro download na frente.
    Turn { title: String },
}

pub fn list(conn: &Connection) -> Result<Vec<Download>> {
    let mut stmt = conn.prepare(
        // O que já saiu do PC não está mais "pronto".
        "SELECT d.id, g.title, c.store, d.action, d.state, d.progress, d.error,
                d.fix, d.target_dir, g.group_id, d.copy_id, d.done_bytes, d.total_bytes,
                c.disk_bytes
           FROM downloads d JOIN copies c ON c.id = d.copy_id JOIN games g ON g.id = c.game_id
          WHERE d.state <> 'done' OR c.installed
          ORDER BY CASE d.state WHEN 'running' THEN 0 WHEN 'queued' THEN 1 WHEN 'paused' THEN 2
                                WHEN 'failed' THEN 3 ELSE 4 END,
                   iif(d.state = 'done', -d.id, d.id) LIMIT 100",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(2)?,
            Download {
                id: row.get(0)?,
                title: row.get(1)?,
                store: Store::Steam,
                action: row.get(3)?,
                state: row.get(4)?,
                progress: row.get(5)?,
                error: row.get(6)?,
                fix: row.get(7)?,
                folder: row.get(8)?,
                game: row.get(9)?,
                copy_id: row.get(10)?,
                done_bytes: row.get(11)?,
                total_bytes: row.get(12)?,
                disk_bytes: row.get(13)?,
                speed: None,
                left: None,
                missing_bytes: None,
                waiting: None,
            },
        ))
    })?;
    let mut list = Vec::new();
    for row in rows {
        let (store, mut download) = row?;
        if let Some(store) = Store::parse(&store) {
            download.store = store;
            list.push(download);
        }
    }
    Ok(list)
}

/// A lista com o que só se sabe agora: velocidade, motivo da espera e espaço.
pub fn view(app: &AppHandle) -> Result<Vec<Download>> {
    let db = app.state::<Database>();
    let conn = db.lock();
    let mut list = list(&conn)?;
    let block = blocked(app, &conn)?;
    let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    // A fila vem antes dos pausados, na ordem em que vai baixar.
    let mut ahead: Option<String> = None;
    for item in &mut list {
        match item.state.as_str() {
            "running" => {
                if let Some(now) = live.get(&item.id) {
                    (item.speed, item.left) = (now.speed, now.left);
                }
                if item.store != Store::Steam {
                    ahead = Some(item.title.clone());
                }
            }
            "queued" if item.store != Store::Steam => {
                item.waiting = match (&block, ahead.take()) {
                    (_, Some(title)) => Some(Waiting::Turn { title }),
                    (Some(Waiting::Game { title }), None) => Some(Waiting::Game {
                        title: title.clone(),
                    }),
                    (Some(Waiting::Hour { minutes }), None) => {
                        Some(Waiting::Hour { minutes: *minutes })
                    }
                    _ => None,
                };
                ahead = Some(item.title.clone());
            }
            "failed" if item.fix.as_deref() == Some(Fix::Disk.as_str()) => {
                item.missing_bytes =
                    sizes::still_needed(item.disk_bytes, item.total_bytes, item.done_bytes)
                        .and_then(|needed| sizes::missing(&item.folder, needed));
            }
            _ => {}
        }
    }
    Ok(list)
}

/// Pausar, retomar ou cancelar. O trabalhador percebe a mudança em até um segundo.
pub fn set_state(app: &AppHandle, id: i64, state: &str) -> Result<()> {
    let db = app.state::<Database>();
    let from = match state {
        "paused" => "('queued', 'running')",
        "queued" => "('paused', 'failed')",
        "cancelled" => "('running')",
        _ => return Err(action("estado desconhecido")),
    };
    db.lock().execute(
        &format!(
            "UPDATE downloads SET state = ?2, error = NULL, fix = NULL
              WHERE id = ?1 AND state IN {from}"
        ),
        (id, state),
    )?;
    if state == "cancelled" {
        // O que está baixando sai da lista quando a CLI parar de verdade.
        discard(app, id, "('queued', 'paused', 'failed')")?;
    }
    announce(app);
    WAKE.notify_one();
    Ok(())
}

/// Tira da lista e apaga o que já tinha baixado.
fn discard(app: &AppHandle, id: i64, states: &str) -> Result<()> {
    let db = app.state::<Database>();
    let found: Option<(String, String, Option<String>, Option<i64>)> = db
        .lock()
        .query_row(
            &format!(
                "SELECT action, target_dir, created_dir, reused_at FROM downloads
                  WHERE id = ?1 AND state IN {states}"
            ),
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((action, base, created, reused)) = found else {
        return Ok(());
    };
    if action == Action::Install.as_str() {
        remove_partial(&base, created.as_deref(), reused);
    }
    db.lock()
        .execute("DELETE FROM downloads WHERE id = ?1", [id])?;
    Ok(())
}

/// Só a pasta do download, direto dentro da pasta da loja. Se ela já existia, o que é
/// mais velho que `reused` fica: pode ser um save ou uma configuração da pessoa.
fn remove_partial(base: &str, created: Option<&str>, reused: Option<i64>) {
    let Some(created) = created.map(Path::new) else {
        return;
    };
    // Sem nome próprio, o caminho termina em `..` e aponta para fora da pasta da loja.
    let inside = created.parent() == Some(Path::new(base)) && created.file_name().is_some();
    if !inside || !created.is_dir() {
        return;
    }
    // Logo depois de encerrar a CLI, o Windows ainda segura alguns arquivos.
    for attempt in 1..=10 {
        let removed = match reused {
            Some(since) => remove_newer(created, since),
            None => std::fs::remove_dir_all(created),
        };
        match removed {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                if attempt == 10 {
                    logs::error("apagar download cancelado", &e.to_string());
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            _ => return,
        }
    }
}

/// Milissegundos desde 1970.
fn millis(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |passed| passed.as_millis() as i64)
}

/// Apaga os arquivos escritos de `since` em diante e as pastas que ficarem vazias.
fn remove_newer(dir: &Path, since: i64) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        // Um atalho para outra pasta não é seguido.
        if entry.file_type()?.is_dir() {
            remove_newer(&entry.path(), since)?;
        } else if millis(entry.metadata()?.modified()?) >= since {
            std::fs::remove_file(entry.path())?;
        }
    }
    // Falha quando sobrou alguma coisa, e é isso mesmo.
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

/// Limpa os que já terminaram. Os jogos ficam.
pub fn clear(app: &AppHandle) -> Result<()> {
    app.state::<Database>()
        .lock()
        .execute("DELETE FROM downloads WHERE state = 'done'", [])?;
    announce(app);
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    /// Raiz do disco, como `D:\`.
    pub path: String,
    pub free_bytes: u64,
}

/// Discos com espaço livre, o mais vazio primeiro.
pub fn drives() -> Vec<Drive> {
    let mut drives: Vec<Drive> = sysinfo::Disks::new_with_refreshed_list()
        .map(|disks| {
            disks
                .iter()
                .filter(|disk| !disk.is_read_only())
                .map(|disk| Drive {
                    path: disk.mount_point().display().to_string(),
                    free_bytes: disk.available_space(),
                })
                .collect()
        })
        .unwrap_or_default();
    drives.sort_by_key(|drive| std::cmp::Reverse(drive.free_bytes));
    drives.dedup_by(|a, b| a.path == b.path);
    drives
}

fn check_drive(drive: &str) -> Result<()> {
    if drives().iter().any(|known| known.path == drive) {
        Ok(())
    } else {
        Err(action("esse disco não está mais ligado"))
    }
}

/// Recomeça a instalação em outro disco e apaga o que já tinha baixado no antigo.
pub fn move_to(app: &AppHandle, id: i64, drive: &str) -> Result<()> {
    check_drive(drive)?;
    let db = app.state::<Database>();
    let conn = db.lock();
    let found: Option<(String, String, Option<String>, Option<i64>)> = conn
        .query_row(
            "SELECT c.store, d.target_dir, d.created_dir, d.reused_at
               FROM downloads d JOIN copies c ON c.id = d.copy_id
              WHERE d.id = ?1 AND d.action = 'install' AND d.state IN ('paused', 'failed')",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((store, base, created, reused)) = found else {
        return Ok(());
    };
    let store = Store::parse(&store).ok_or_else(|| action("loja desconhecida"))?;
    conn.execute(
        "UPDATE downloads
            SET target_dir = ?2, created_dir = NULL, reused_at = NULL, state = 'queued',
                progress = 0, done_bytes = NULL, error = NULL, fix = NULL
          WHERE id = ?1",
        (id, sizes::folder_on(drive, store)),
    )?;
    drop(conn);
    remove_partial(&base, created.as_deref(), reused);
    announce(app);
    WAKE.notify_one();
    Ok(())
}

/// Minutos desde a meia-noite, no fuso do computador.
fn now_minutes(conn: &Connection) -> Result<u32> {
    Ok(conn.query_row(
        "SELECT CAST(strftime('%H', 'now', 'localtime') AS INTEGER) * 60
              + CAST(strftime('%M', 'now', 'localtime') AS INTEGER)",
        [],
        |row| row.get(0),
    )?)
}

/// A janela pode atravessar a meia-noite, como das 23h às 7h.
fn inside(now: u32, (start, end): (u32, u32)) -> bool {
    if start <= end {
        (start..end).contains(&now)
    } else {
        now >= start || now < end
    }
}

/// O que segura a fila: um jogo aberto ou o horário escolhido.
fn blocked(app: &AppHandle, conn: &Connection) -> Result<Option<Waiting>> {
    let rules = settings::downloads(conn)?;
    if rules.pause_while_playing
        && let Some(copy) = app.state::<Playing>().open().first()
    {
        let title = conn.query_row(
            "SELECT g.title FROM copies c JOIN games g ON g.id = c.game_id WHERE c.id = ?1",
            [copy],
            |row| row.get(0),
        )?;
        return Ok(Some(Waiting::Game { title }));
    }
    match rules.window {
        Some(window) if !inside(now_minutes(conn)?, window) => {
            Ok(Some(Waiting::Hour { minutes: window.0 }))
        }
        _ => Ok(None),
    }
}

fn allowed(app: &AppHandle) -> Result<bool> {
    Ok(blocked(app, &app.state::<Database>().lock())?.is_none())
}

struct Job {
    id: i64,
    copy_id: i64,
    action: Action,
    dir: String,
}

/// O primeiro da fila que não está segurado.
fn next(conn: &Connection, held: &HashSet<i64>) -> Result<Option<Job>> {
    let mut stmt = conn.prepare(
        "SELECT id, copy_id, action, target_dir FROM downloads
          WHERE state = 'queued' AND copy_id NOT IN (SELECT id FROM copies WHERE store = 'steam')
          ORDER BY id",
    )?;
    let jobs = stmt.query_map([], |row| {
        Ok(Job {
            id: row.get(0)?,
            copy_id: row.get(1)?,
            action: match row.get::<_, String>(2)?.as_str() {
                "update" => Action::Update,
                "verify" => Action::Verify,
                _ => Action::Install,
            },
            dir: row.get(3)?,
        })
    })?;
    for job in jobs {
        let job = job?;
        if !held.contains(&job.copy_id) {
            return Ok(Some(job));
        }
    }
    Ok(None)
}

/// O idioma do app ou, se o jogo não tem, o mais próximo que ele tem. Sem isso a
/// GOG manda só os arquivos que não dependem de idioma, sem o jogo.
pub fn closest_language(available: &[String], wanted: &str) -> Option<String> {
    let base = |tag: &str| tag.split('-').next().map(str::to_lowercase);
    let find = |test: &dyn Fn(&str) -> bool| available.iter().find(|tag| test(tag));
    find(&|tag| tag.eq_ignore_ascii_case(wanted))
        .or_else(|| find(&|tag| base(tag) == base(wanted)))
        .or_else(|| find(&|tag| tag == "en-US"))
        .or_else(|| find(&|tag| base(tag).as_deref() == Some("en")))
        .or_else(|| available.first())
        .cloned()
}

/// O que o gogdl anotou da última vez que baixou o jogo.
fn gog_manifest(app: &AppHandle, game: &str) -> Result<PathBuf> {
    Ok(Tool::Gogdl
        .config_dir(app)?
        .join("heroic_gogdl")
        .join("manifests")
        .join(game))
}

fn read_json(text: &[u8]) -> serde_json::Value {
    serde_json::from_slice(text).unwrap_or_default()
}

fn forget_gog(app: &AppHandle, game: &str) -> Result<()> {
    match std::fs::remove_file(gog_manifest(app, game)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Devolve também o nome da pasta que o gogdl vai usar, se ele disser.
async fn gog_plan(
    app: &AppHandle,
    job: &Job,
    game: &str,
    auth: &str,
) -> Result<(String, Option<String>)> {
    // Atualizar em outro idioma apagaria os arquivos do que está instalado.
    if job.action != Action::Install
        && let Ok(manifest) = std::fs::read(gog_manifest(app, game)?)
        && let Some(language) = read_json(&manifest)["HGLInstallLanguage"].as_str()
    {
        return Ok((language.to_owned(), None));
    }
    let args = [
        "--auth-config-path",
        auth,
        "info",
        game,
        "--platform",
        "windows",
    ];
    let output = Tool::Gogdl.run_logged_in(app, &args, CLI_TIMEOUT).await?;
    let wanted = crate::lang::tag();
    if !output.success {
        // O download decide: ele diz o mesmo erro, com conserto.
        logs::error("gogdl", output.stderr.lines().last().unwrap_or("info"));
        return Ok((wanted.to_owned(), None));
    }
    let info = read_json(output.stdout.trim().as_bytes());
    // `languages` mistura os das DLCs; o tamanho é só do jogo.
    let available: Vec<String> = info["size"]
        .as_object()
        .into_iter()
        .flat_map(|sizes| sizes.keys())
        .filter(|tag| *tag != "*")
        .cloned()
        .collect();
    Ok((
        closest_language(&available, wanted).unwrap_or_else(|| wanted.to_owned()),
        info["folder_name"].as_str().map(str::to_owned),
    ))
}

/// `language` só vale para a GOG: as outras lojas baixam todos.
fn arguments(tool: Tool, job: &Job, game: &str, auth: &str, language: &str) -> Vec<String> {
    let dir = job.dir.as_str();
    let list: Vec<&str> = match (tool, job.action) {
        (Tool::Legendary, Action::Install) => {
            vec!["-y", "install", game, "--base-path", dir, "--skip-sdl"]
        }
        (Tool::Legendary, Action::Update) => vec!["-y", "update", game],
        (Tool::Legendary, Action::Verify) => vec!["-y", "repair", game],
        (Tool::Nile, Action::Install) => vec!["install", game, "--base-path", dir],
        (Tool::Nile, Action::Update) => vec!["update", game, "--path", dir],
        (Tool::Nile, Action::Verify) => vec!["verify", game, "--path", dir],
        // O `download` cria a pasta do jogo; `update` e `repair` recebem a dele.
        (Tool::Gogdl, wanted) => vec![
            "--auth-config-path",
            auth,
            match wanted {
                Action::Install => "download",
                Action::Update => "update",
                Action::Verify => "repair",
            },
            game,
            "--path",
            dir,
            "--platform",
            "windows",
            "--lang",
            language,
            // Como na Epic, o conteúdo adicional que a pessoa tem vem junto.
            "--with-dlcs",
        ],
    };
    list.into_iter().map(str::to_owned).collect()
}

/// A pasta onde a GOG deixou o jogo, pelo arquivo que ela sempre cria.
fn gog_folder(base: &Path, id: &str) -> Option<PathBuf> {
    let marker = format!("goggame-{id}.info");
    std::fs::read_dir(base)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.join(&marker).is_file())
}

async fn installed_path(app: &AppHandle, tool: Tool, job: &Job, game: &str) -> Result<String> {
    let found = match tool {
        Tool::Gogdl => gog_folder(Path::new(&job.dir), game).map(|p| p.display().to_string()),
        Tool::Legendary => {
            let output = tool
                .run(app, &["list-installed", "--json"], CLI_TIMEOUT)
                .await?;
            let list: Vec<serde_json::Value> =
                serde_json::from_str(output.stdout.trim()).unwrap_or_default();
            list.iter()
                .find(|g| g["app_name"] == game)
                .and_then(|g| g["install_path"].as_str())
                .map(str::to_owned)
        }
        Tool::Nile => {
            let file = tool.config_dir(app)?.join("nile/installed.json");
            let list: Vec<serde_json::Value> = std::fs::read(file)
                .ok()
                .and_then(|json| serde_json::from_slice(&json).ok())
                .unwrap_or_default();
            list.iter()
                .find(|g| g["id"] == game)
                .and_then(|g| g["path"].as_str())
                .map(str::to_owned)
        }
    };
    found.ok_or_else(|| action("o download terminou, mas não achei a pasta do jogo"))
}

pub fn tool_of(store: Store) -> Result<Tool> {
    Tool::ALL
        .into_iter()
        .find(|tool| tool.store() == store)
        .ok_or_else(|| action("a Steam cuida disso no programa dela"))
}

fn folders(dir: &Path) -> HashSet<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

/// O título só com letras e números, para comparar com nomes de pastas.
pub(crate) fn plain(title: &str) -> String {
    normalize_title(title).replace(' ', "")
}

/// A pasta que sobrou de uma instalação antiga do jogo, pelo título.
fn leftover(before: &HashSet<PathBuf>, title: &str) -> Option<String> {
    let wanted = plain(title);
    before
        .iter()
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .find(|name| plain(name) == wanted)
}

/// A pasta deste download e se ela já existia. Sem saber o nome, só pode ser uma que
/// apareceu agora.
fn own_folder(
    base: &Path,
    before: &HashSet<PathBuf>,
    name: Option<&str>,
) -> Option<(PathBuf, bool)> {
    let now = folders(base);
    let mut new = now.difference(before);
    let Some(name) = name else {
        return Some((new.next()?.clone(), false));
    };
    // Pelo caminho real: o Windows não diferencia maiúsculas e ignora pontos no fim.
    // Na dúvida, a pasta já existia, e só sai o que é novo.
    let path = base.join(name);
    let real = path.canonicalize().ok()?;
    let created = new.any(|other| other.canonicalize().is_ok_and(|other| other == real));
    path.is_dir().then_some((path, !created))
}

/// `Ok(false)` se a pessoa pausou ou cancelou.
async fn execute(app: &AppHandle, job: &Job) -> Result<bool> {
    let db = app.state::<Database>();
    let copy = copy(&db.lock(), job.copy_id)?;
    let tool = tool_of(copy.store)?;
    let auth = tool.config_dir(app)?.join(session::GOGDL_AUTH);
    let auth = auth.to_string_lossy();
    let (title, known, download): (String, bool, Option<i64>) = db.lock().query_row(
        "SELECT g.title, d.created_dir IS NOT NULL, c.download_bytes
           FROM downloads d JOIN copies c ON c.id = d.copy_id JOIN games g ON g.id = c.game_id
          WHERE d.id = ?1",
        [job.id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let mut language = String::new();
    // O nome da pasta do jogo, quando dá para saber antes de ela aparecer.
    let mut name = None;
    if tool == Tool::Gogdl {
        if job.action == Action::Install && gog_folder(Path::new(&job.dir), &copy.id).is_none() {
            // Com a anotação de uma instalação que não existe mais, o gogdl acha que
            // não há nada a baixar.
            forget_gog(app, &copy.id)?;
        }
        (language, name) = gog_plan(app, job, &copy.id, &auth).await?;
    }
    let args = arguments(tool, job, &copy.id, &auth, &language);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if job.action == Action::Install {
        std::fs::create_dir_all(&job.dir)?;
    }

    let mut last_error = String::new();
    let mut cause = None;
    let mut transfer = Transfer {
        // Numa atualização só vem uma parte.
        download: download.filter(|_| job.action == Action::Install),
        ..Transfer::default()
    };
    let mut shown = Instant::now() - REFRESH;
    let before = folders(Path::new(&job.dir));
    let started = millis(SystemTime::now());
    if tool == Tool::Nile {
        name = leftover(&before, &title);
    }
    let name = Mutex::new(name);
    // Um download que continua já sabe qual é a pasta dele.
    let mut found = known || job.action != Action::Install;
    let result = tool
        .stream(
            app,
            &args,
            |line| {
                if let Some((_, path)) = line.split_once("Install path: ") {
                    let folder = Path::new(path.trim()).file_name();
                    *name.lock().unwrap_or_else(|e| e.into_inner()) =
                        folder.map(|folder| folder.to_string_lossy().into_owned());
                }
                if transfer.read(line) && shown.elapsed() >= REFRESH {
                    shown = Instant::now();
                    let _ = save_progress(&db.lock(), job.id, &transfer);
                    LIVE.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(job.id, transfer);
                    announce(app);
                }
                if cause.is_none() {
                    cause = tool.diagnose(line);
                }
                if line.contains("ERROR") || line.contains("CRITICAL") {
                    last_error = line.to_owned();
                }
            },
            || {
                let name = name.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if !found
                    && let Some((path, reused)) =
                        own_folder(Path::new(&job.dir), &before, name.as_deref())
                {
                    found = true;
                    let _ = db.lock().execute(
                        "UPDATE downloads SET created_dir = ?2, reused_at = ?3 WHERE id = ?1",
                        (job.id, path.to_string_lossy(), reused.then_some(started)),
                    );
                }
                let state: Option<String> = db
                    .lock()
                    .query_row(
                        "SELECT state FROM downloads WHERE id = ?1",
                        [job.id],
                        |row| row.get(0),
                    )
                    .ok();
                let waiting = !allowed(app).unwrap_or(true);
                if waiting {
                    // Volta para a fila e continua quando puder.
                    let _ = db.lock().execute(
                        "UPDATE downloads SET state = 'queued' WHERE id = ?1 AND state = 'running'",
                        [job.id],
                    );
                }
                waiting || state.as_deref() != Some("running")
            },
        )
        .await;
    LIVE.lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&job.id);
    save_progress(&db.lock(), job.id, &transfer)?;
    match result? {
        None => Ok(false),
        // Sem espaço, o gogdl e o Nile saem como se tivesse dado certo.
        Some(true) if matches!(cause, Some(Error::DiskFull)) => Err(Error::DiskFull),
        Some(false) => {
            logs::game_error(app, tool.name(), job.copy_id, &last_error);
            Err(cause.unwrap_or(Error::Fixable(
                "O download parou no meio. Tente de novo: ele continua de onde estava.",
                Fix::Retry,
            )))
        }
        Some(true) => {
            if job.action == Action::Install {
                let path = installed_path(app, tool, job, &copy.id).await?;
                installs::set(&db.lock(), copy.store, &copy.id, Some(&path))?;
                sync::announce(app);
            } else {
                // Numa verificação ou atualização, o que importa é quanto veio de novo.
                db.lock().execute(
                    "UPDATE downloads SET done_bytes = ?2 WHERE id = ?1",
                    (job.id, transfer.downloaded),
                )?;
                // O tamanho mudou: é medido de novo quando alguém olhar.
                db.lock().execute(
                    "UPDATE copies SET size_bytes = NULL WHERE id = ?1",
                    [job.copy_id],
                )?;
            }
            Ok(true)
        }
    }
}

/// Quem para no meio mantém o que já se sabia.
fn save_progress(conn: &Connection, id: i64, now: &Transfer) -> Result<()> {
    conn.execute(
        "UPDATE downloads
            SET progress = max(progress, ?2), done_bytes = coalesce(?3, done_bytes),
                total_bytes = coalesce(?4, total_bytes)
          WHERE id = ?1",
        (id, now.progress, now.done, now.total),
    )?;
    Ok(())
}

/// Uma fila para o app todo. O que ficou rodando quando o app fechou volta a ela.
pub fn start(app: &AppHandle) {
    let _ = app.state::<Database>().lock().execute(
        "UPDATE downloads SET state = 'queued' WHERE state = 'running'
            AND copy_id NOT IN (SELECT id FROM copies WHERE store = 'steam')",
        [],
    );
    // Cancelado com o app fechando: a CLI já parou.
    let _ = clean_cancelled(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        crate::sync::opened(&app).await;
        loop {
            let job = match allowed(&app) {
                Ok(true) => {
                    let db = app.state::<Database>();
                    let conn = db.lock();
                    // Lido com o banco travado: quem segura o faz antes de pôr na fila.
                    next(&conn, &held()).ok().flatten()
                }
                _ => None,
            };
            let Some(job) = job else {
                let _ = tokio::time::timeout(IDLE, WAKE.notified()).await;
                continue;
            };
            let db = app.state::<Database>();
            let _ = db.lock().execute(
                "UPDATE downloads SET state = 'running', error = NULL, fix = NULL WHERE id = ?1",
                [job.id],
            );
            announce(&app);
            let result = execute(&app, &job).await;
            // Pausado: o estado que a pessoa escolheu fica.
            let done = match result {
                Ok(true) => Some(("done", None, None)),
                Ok(false) => None,
                Err(e) => {
                    let message = e.to_string();
                    logs::game_error(&app, "downloads", job.copy_id, &message);
                    // Tentar de novo é o mínimo que sempre dá para oferecer.
                    let fix = e.fix().unwrap_or(Fix::Retry).as_str();
                    Some(("failed", Some(message), Some(fix)))
                }
            };
            if let Some((state, error, fix)) = done {
                let _ = db.lock().execute(
                    "UPDATE downloads SET state = ?2, error = ?3, fix = ?4,
                            progress = iif(?2 = 'done', 1, progress)
                      WHERE id = ?1",
                    (job.id, state, error, fix),
                );
            }
            let _ = clean_cancelled(&app);
            announce(&app);
        }
    });
}

fn clean_cancelled(app: &AppHandle) -> Result<()> {
    let ids: Vec<i64> = app
        .state::<Database>()
        .lock()
        .prepare(
            "SELECT d.id FROM downloads d JOIN copies c ON c.id = d.copy_id
              WHERE d.state = 'cancelled'",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in ids {
        discard(app, id, "('cancelled')")?;
    }
    Ok(())
}

/// A pasta é mesmo deste jogo da GOG? Sem isso ela não é apagada.
pub(crate) fn is_gog_game(dir: &Path, id: &str) -> bool {
    dir.join(format!("goggame-{id}.info")).is_file()
}

/// Só apaga uma pasta que é mesmo do jogo da GOG.
async fn uninstall_gog(dir: &Path, id: &str) -> Result<()> {
    if !is_gog_game(dir, id) {
        return Err(action(
            "não reconheci a pasta deste jogo. Apague pelo Windows para não arriscar outros arquivos.",
        ));
    }
    let uninstaller = dir.join("unins000.exe");
    if uninstaller.is_file() {
        let status = tauri::async_runtime::spawn_blocking(move || {
            std::process::Command::new(uninstaller)
                .arg("/VERYSILENT")
                .status()
        })
        .await??;
        if !status.success() {
            return Err(action("o desinstalador do jogo falhou ou foi cancelado"));
        }
    } else {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// Devolve quanto o disco ganhou. `None` na Steam, que desinstala no programa dela.
pub async fn uninstall(app: &AppHandle, copy_id: i64) -> Result<Option<i64>> {
    let db = app.state::<Database>();
    let copy = copy(&db.lock(), copy_id)?;
    if !copy.installed {
        return Err(action("o jogo não está instalado"));
    }
    let managed = installs::path(&db.lock(), copy.store, &copy.id)?.is_some();
    let folder = copy.path.clone().unwrap_or_default();
    let freed =
        tauri::async_runtime::spawn_blocking(move || crate::saves::size_of(Path::new(&folder)))
            .await?;
    match copy.store {
        Store::Steam => {
            open(app, format!("steam://uninstall/{}", copy.id))?;
            return Ok(None);
        }
        Store::Itch => return Err(action("Desinstale pelo app da itch.io.")),
        Store::Manual => {
            return Err(action(
                "Este jogo foi adicionado à mão. Use Tirar da biblioteca; os arquivos ficam onde estão.",
            ));
        }
        Store::Gog => {
            let dir = copy.path.ok_or_else(|| action("sem pasta de instalação"))?;
            uninstall_gog(Path::new(&dir), &copy.id).await?;
            forget_gog(app, &copy.id)?;
        }
        Store::Epic | Store::Amazon if !managed => {
            return Err(action(format!(
                "Este jogo foi instalado pelo programa da {}. Desinstale por lá.",
                copy.store
            )));
        }
        Store::Epic => {
            run_checked(app, Tool::Legendary, &["-y", "uninstall", &copy.id]).await?;
        }
        Store::Amazon => {
            run_checked(app, Tool::Nile, &["uninstall", &copy.id]).await?;
        }
    }
    installs::set(&db.lock(), copy.store, &copy.id, None)?;
    // A linha "pronto" não vale mais.
    db.lock().execute(
        "DELETE FROM downloads WHERE copy_id = ?1 AND state = 'done'",
        [copy_id],
    )?;
    announce(app);
    sync::announce(app);
    Ok(Some(freed))
}

/// A pasta sumiu, ou o jogo foi apagado por fora: esquece a instalação. Nenhum arquivo
/// é apagado.
pub async fn forget(app: &AppHandle, copy_id: i64) -> Result<()> {
    let db = app.state::<Database>();
    let copy = copy(&db.lock(), copy_id)?;
    // O Nile apaga o que achar na pasta antiga. Com ela de volta, não há o que esquecer.
    if copy
        .path
        .as_deref()
        .is_some_and(|path| Path::new(path).is_dir())
    {
        sync::announce(app);
        return Err(action("a pasta do jogo voltou; tente jogar de novo"));
    }
    forget_tool(app, &copy).await;
    installs::set(&db.lock(), copy.store, &copy.id, None)?;
    sync::announce(app);
    Ok(())
}

/// A CLI pode já não saber do jogo, e tudo bem: era isso que se queria.
async fn forget_tool(app: &AppHandle, copy: &Copy) {
    let result = match copy.store {
        Store::Epic => {
            let args = [
                "-y",
                "uninstall",
                "--keep-files",
                "--skip-uninstaller",
                &copy.id,
            ];
            run_checked(app, Tool::Legendary, &args).await
        }
        Store::Amazon => run_checked(app, Tool::Nile, &["uninstall", &copy.id]).await,
        Store::Gog => forget_gog(app, &copy.id),
        _ => Ok(()),
    };
    if let Err(e) = result {
        logs::error("esquecer instalação", &e.to_string());
    }
}

/// A pasta sumiu: esquece a instalação antiga e baixa de novo.
pub async fn reinstall(app: &AppHandle, copy_id: i64) -> Result<()> {
    forget(app, copy_id).await?;
    enqueue(app, copy_id, Action::Install, None)
}

async fn run_checked(app: &AppHandle, tool: Tool, args: &[&str]) -> Result<()> {
    let output = tool.run(app, args, CLI_TIMEOUT).await?;
    if output.success {
        Ok(())
    } else {
        Err(tool.fail(output.stderr.lines().last().unwrap_or("saiu com erro")))
    }
}

/// As pastas em que o jogo pode estar: a escolhida e, se ela for a que guarda os jogos
/// todos, as de dentro que parecem ser dele.
fn candidates(chosen: &Path, copy: &Copy, title: &str) -> Vec<PathBuf> {
    let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned());
    let old = copy.path.as_deref().and_then(|path| name(Path::new(path)));
    let wanted = plain(title);
    let mut list = vec![chosen.to_owned()];
    let inside = std::fs::read_dir(chosen).into_iter().flatten().flatten();
    for path in inside
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
    {
        let Some(folder) = name(&path) else { continue };
        if old.as_ref() == Some(&folder)
            || plain(&folder) == wanted
            || path.join(format!("goggame-{}.info", copy.id)).is_file()
        {
            list.push(path);
        }
    }
    list
}

/// Adota uma pasta que já tem o jogo, sem baixar de novo. Aceita também a pasta de
/// cima. Devolve a que ficou valendo.
pub async fn import(app: &AppHandle, copy_id: i64, path: &str) -> Result<String> {
    let path = path.trim().trim_matches('"');
    let db = app.state::<Database>();
    let (copy, title) = {
        let conn = db.lock();
        let title: String = conn.query_row(
            "SELECT g.title FROM copies c JOIN games g ON g.id = c.game_id WHERE c.id = ?1",
            [copy_id],
            |row| row.get(0),
        )?;
        (copy(&conn, copy_id)?, title)
    };
    if !Path::new(path).is_dir() {
        return Err(action("essa pasta não existe"));
    }
    match copy.store {
        Store::Steam => return Err(action("A Steam encontra os jogos pelas pastas dela.")),
        Store::Itch | Store::Manual => {
            return Err(action("Não dá para adotar pastas deste tipo de jogo."));
        }
        _ => {}
    }
    // As CLIs recusam um jogo que elas já têm como instalado em outro lugar.
    if copy.installed {
        forget_tool(app, &copy).await;
    }
    let mut result = Err(action("essa pasta não é deste jogo"));
    for folder in candidates(Path::new(path), &copy, &title) {
        match adopt(app, &copy, &folder, Busy::Wait).await {
            Ok(Some(_)) => {
                let path = folder.display().to_string();
                installs::set(&db.lock(), copy.store, &copy.id, Some(&path))?;
                sync::announce(app);
                return Ok(path);
            }
            Ok(None) => result = Err(action("essa pasta não é deste jogo")),
            Err(e) => result = Err(e),
        }
    }
    result
}

/// O que fazer quando a CLI da loja está ocupada, como num download.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Busy {
    Wait,
    /// Espera os usos curtos, mas não um download da loja.
    RefuseDownload,
}

/// Há um download, atualização ou verificação rodando nesta loja?
fn downloading(conn: &Connection, store: Store) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM downloads d JOIN copies c ON c.id = d.copy_id
          WHERE d.state = 'running' AND c.store = ?1)",
        [store.as_str()],
        |row| row.get(0),
    )?)
}

/// Adota exatamente esta pasta, sem procurar nas de dentro e sem esperar um download
/// da loja. `true` se a loja pede que os arquivos sejam verificados.
pub async fn adopt_folder(app: &AppHandle, copy_id: i64, folder: &Path) -> Result<bool> {
    let db = app.state::<Database>();
    let copy = copy(&db.lock(), copy_id)?;
    if copy.installed {
        return Err(action("este jogo já está instalado"));
    }
    let tool = tool_of(copy.store)?;
    let verify = if already_there(tool, &tool.config_dir(app)?, &copy.id, folder) {
        // A CLI recusaria importar o que ela já tem. Só falta conferir os arquivos.
        true
    } else {
        adopt(app, &copy, folder, Busy::RefuseDownload)
            .await?
            .ok_or_else(|| action("pasta incompleta ou não aceita pela loja"))?
    };
    let path = folder.display().to_string();
    installs::set(&db.lock(), copy.store, &copy.id, Some(&path))?;
    sync::announce(app);
    Ok(verify)
}

/// A CLI já tem este jogo como instalado nesta mesma pasta, e só a Arcádia não sabia?
fn already_there(tool: Tool, config: &Path, id: &str, folder: &Path) -> bool {
    let file = match tool {
        Tool::Legendary => "installed.json",
        Tool::Nile => "nile/installed.json",
        Tool::Gogdl => return false,
    };
    let json: serde_json::Value = std::fs::read(config.join(file))
        .ok()
        .and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default();
    let path = match tool {
        Tool::Legendary => json[id]["install_path"].as_str(),
        _ => json
            .as_array()
            .into_iter()
            .flatten()
            .find(|game| game["id"] == id)
            .and_then(|game| game["path"].as_str()),
    };
    // Pelo caminho real: a barra e as maiúsculas podem mudar de um para o outro.
    path.and_then(|path| Path::new(path).canonicalize().ok())
        .is_some_and(|path| folder.canonicalize().is_ok_and(|folder| folder == path))
}

/// O Legendary aceita uma pasta que ainda precisa ser verificada, e só avisa.
fn needs_verify(stderr: &str) -> bool {
    [
        "Some files are missing from the game installation",
        "will have to be verified before it can be updated with legendary",
    ]
    .iter()
    .any(|warning| stderr.contains(warning))
}

/// `None` se a pasta foi recusada sem uma causa conhecida. `Some(true)` se foi aceita
/// e precisa ser verificada.
async fn adopt(app: &AppHandle, copy: &Copy, folder: &Path, busy: Busy) -> Result<Option<bool>> {
    let path = folder.to_string_lossy();
    let (tool, args, done) = match copy.store {
        Store::Epic => (
            Tool::Legendary,
            vec!["-y", "import", &copy.id, &path],
            "has been imported",
        ),
        Store::Amazon => (
            Tool::Nile,
            vec!["import", &copy.id, "--path", &path],
            "Imported",
        ),
        _ => {
            let marker = folder.join(format!("goggame-{}.info", copy.id));
            return Ok(marker.is_file().then_some(false));
        }
    };
    let timeout = match tool {
        Tool::Nile => NILE_IMPORT_TIMEOUT,
        _ => CLI_TIMEOUT,
    };
    let output = match busy {
        Busy::Wait => tool.run_logged_in(app, &args, timeout).await?,
        Busy::RefuseDownload => {
            let dir = tool.config_dir(app)?;
            let session = loop {
                if downloading(&app.state::<Database>().lock(), copy.store)? {
                    return Err(action(format!(
                        "a {} está ocupada agora. Tente de novo quando o download acabar ou for pausado.",
                        copy.store
                    )));
                }
                if let Some(session) = Session::try_open(tool, dir.clone())? {
                    break session;
                }
                tokio::time::sleep(RETRY).await;
            };
            let output = tool.run(app, &args, timeout).await;
            session.close()?;
            output?
        }
    };
    // As duas saem com 0 também quando recusam.
    if output.stderr.contains(done) {
        return Ok(Some(needs_verify(&output.stderr)));
    }
    let cause = output.stderr.lines().find_map(|line| tool.diagnose(line));
    logs::error(tool.name(), output.stderr.lines().last().unwrap_or(""));
    cause.map_or(Ok(None), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_language_the_game_has() {
        let pick = |tags: &[&str], wanted| {
            let tags: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
            closest_language(&tags, wanted)
        };
        assert_eq!(pick(&["en-US"], "pt-BR").as_deref(), Some("en-US"));
        let many = ["de-DE", "en-US", "pt-BR", "es-MX"];
        assert_eq!(pick(&many, "pt-BR").as_deref(), Some("pt-BR"));
        assert_eq!(pick(&many, "es-ES").as_deref(), Some("es-MX"));
        assert_eq!(pick(&["pl-PL"], "pt-BR").as_deref(), Some("pl-PL"));
        // Só arquivos que servem para qualquer idioma.
        assert_eq!(pick(&[], "pt-BR"), None);
    }

    #[test]
    fn finds_the_game_one_folder_below() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["Beat Cop", "Outro", "jogo"] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
        }
        std::fs::write(dir.path().join("jogo/goggame-7.info"), "{}").unwrap();
        let copy = Copy {
            store: Store::Gog,
            id: "7".into(),
            installed: false,
            path: None,
        };
        let mut found = candidates(dir.path(), &copy, "Beat Cop");
        found.sort();
        let expected = ["", "Beat Cop", "jogo"].map(|name| dir.path().join(name));
        assert_eq!(found, expected);
    }

    #[test]
    fn cancelling_deletes_only_what_the_download_created() {
        let dir = tempfile::tempdir().unwrap();
        let (base, game) = (dir.path().join("Epic"), dir.path().join("Epic/Jogo"));
        let base = base.to_str().unwrap();
        std::fs::create_dir_all(game.join("bin")).unwrap();
        remove_partial(base, None, None);
        remove_partial(dir.path().to_str().unwrap(), game.to_str(), None);
        remove_partial(base, Some(base), None);
        remove_partial(base, Some(&format!("{base}/..")), Some(0));
        assert!(game.is_dir());
        remove_partial(base, game.to_str(), None);
        assert!(!game.exists() && Path::new(base).is_dir());
    }

    #[test]
    fn cancelling_keeps_what_was_already_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("TwentyXX");
        std::fs::create_dir_all(game.join("bin")).unwrap();
        std::fs::create_dir(game.join("saves")).unwrap();
        let old = game.join("saves/1.sav");
        std::fs::write(&old, "").unwrap();
        let since = SystemTime::now();
        let file = std::fs::File::options().write(true).open(&old).unwrap();
        file.set_modified(since - Duration::from_secs(60)).unwrap();
        std::fs::write(game.join("bin/20xx.exe"), "").unwrap();
        std::fs::write(game.join("log.txt"), "").unwrap();
        // O relógio do sistema de arquivos pode andar um pouco atrás.
        let since = millis(since) - 1000;
        remove_partial(dir.path().to_str().unwrap(), game.to_str(), Some(since));
        assert!(old.is_file());
        assert!(!game.join("bin").exists() && !game.join("log.txt").exists());
    }

    #[test]
    fn knows_the_folder_of_the_download() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        std::fs::create_dir(base.join("Beat Cop")).unwrap();
        let before = folders(base);
        assert_eq!(own_folder(base, &before, None), None);
        assert_eq!(own_folder(base, &before, Some("Outro")), None);
        let old = (base.join("Beat Cop"), true);
        assert_eq!(own_folder(base, &before, Some("Beat Cop")), Some(old));
        assert_eq!(leftover(&before, "Beat Cop™").as_deref(), Some("Beat Cop"));
        std::fs::create_dir(base.join("Outro")).unwrap();
        let new = Some((base.join("Outro"), false));
        assert_eq!(own_folder(base, &before, Some("Outro")), new);
        assert_eq!(own_folder(base, &before, None), new);
    }

    #[test]
    fn respects_a_window_across_midnight() {
        let night = (23 * 60, 7 * 60);
        assert!(inside(23 * 60 + 30, night) && inside(60, night) && !inside(12 * 60, night));
        assert!(inside(100, (60, 120)) && !inside(120, (60, 120)));
    }

    #[test]
    fn knows_what_the_tool_already_has_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (game, other) = (dir.path().join("TwentyXX"), dir.path().join("Outro"));
        for path in [&game, &other, &dir.path().join("nile")] {
            std::fs::create_dir(path).unwrap();
        }
        let has = |tool, id: &str, folder: &Path| already_there(tool, dir.path(), id, folder);
        assert!(!has(Tool::Legendary, "Quail", &game));
        let epic = serde_json::json!({ "Quail": { "install_path": game } });
        std::fs::write(dir.path().join("installed.json"), epic.to_string()).unwrap();
        let amazon = serde_json::json!([{ "id": "a1", "path": game }]);
        std::fs::write(dir.path().join("nile/installed.json"), amazon.to_string()).unwrap();
        for (tool, id) in [(Tool::Legendary, "Quail"), (Tool::Nile, "a1")] {
            assert!(has(tool, id, &game));
            assert!(!has(tool, id, &other) && !has(tool, "nenhum", &game));
        }
    }

    #[test]
    fn knows_when_legendary_asks_for_a_verification() {
        for warning in [
            "WARNING: Some files are missing from the game installation, install may not match.",
            "WARNING: No .egstore folder, the game will have to be verified before it can be updated with legendary.",
        ] {
            assert!(needs_verify(&format!(
                "{warning}\nINFO: Game has been imported."
            )));
        }
        assert!(!needs_verify("INFO: Game has been imported."));
    }

    /// Uma cópia por loja pedida, com ids a partir de 1, todas na fila.
    fn queue(stores: &[Store]) -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        for (id, store) in (1..).zip(stores) {
            db.lock()
                .execute_batch(&format!(
                    "INSERT INTO accounts (id, store, external_id) VALUES ({id}, '{0}', '{id}');
                     INSERT INTO games (id, title, title_normalized) VALUES ({id}, 'j', 'j');
                     INSERT INTO copies (id, game_id, account_id, store, store_game_id)
                     VALUES ({id}, {id}, {id}, '{0}', '{id}');
                     INSERT INTO downloads (id, copy_id, target_dir, action)
                     VALUES ({id}, {id}, '', 'verify');",
                    store.as_str()
                ))
                .unwrap();
        }
        (dir, db)
    }

    #[test]
    fn the_queue_skips_a_held_copy() {
        let (_dir, db) = queue(&[Store::Epic, Store::Gog]);
        let conn = db.lock();
        let first = |held: &[i64]| {
            let held = held.iter().copied().collect();
            next(&conn, &held).unwrap().map(|job| job.copy_id)
        };
        assert_eq!(first(&[]), Some(1));
        assert_eq!(first(&[1]), Some(2));
        assert_eq!(first(&[1, 2]), None);
    }

    #[test]
    fn only_a_running_download_of_the_store_counts() {
        let (_dir, db) = queue(&[Store::Epic]);
        let conn = db.lock();
        // Só na fila.
        assert!(!downloading(&conn, Store::Epic).unwrap());
        conn.execute("UPDATE downloads SET state = 'running'", [])
            .unwrap();
        assert!(downloading(&conn, Store::Epic).unwrap());
        assert!(!downloading(&conn, Store::Amazon).unwrap());
    }

    #[test]
    fn builds_the_right_commands() {
        let job = Job {
            id: 1,
            copy_id: 1,
            action: Action::Install,
            dir: "D:\\J".into(),
        };
        assert_eq!(
            arguments(Tool::Legendary, &job, "abc", "a.json", "")[..3],
            ["-y", "install", "abc"]
        );
        let gog = arguments(Tool::Gogdl, &job, "7", "a.json", "en-US");
        assert_eq!(gog[2], "download");
        assert!(gog.join(" ").contains("--lang en-US"));
        assert_eq!(arguments(Tool::Nile, &job, "x", "a.json", "")[0], "install");
    }
}
