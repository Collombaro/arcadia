//! Abrir jogos, medir o tempo jogado e o "Onde parei?".

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::prelude::{BASE64_STANDARD, Engine};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::db::Database;
use crate::error::{Error, Fix, Result};
use crate::library::Store;
use crate::logs;
use crate::stores::epic;
use crate::tools::{Output, Tool};
use crate::{achievements, backup, discord, installs, scripts, shot, sync, window};

const POLL: Duration = Duration::from_secs(5);
/// A cada quantas consultas o status no Discord é conferido.
const SHARE_EVERY: u32 = 6;
/// Lojas e atualizações podem demorar a abrir o jogo.
const WAIT_FOR_START: u32 = 120;
/// Consultas seguidas sem processo até a sessão acabar (jogos reabrem janelas).
const GONE_AFTER: u32 = 3;
/// Uma consulta em cada doze tira um print: um por minuto.
const SHOT_EVERY: u32 = 12;
/// Quanto a sessão espera por um jogo fechado e aberto de novo.
const REOPEN: Duration = Duration::from_secs(120);
/// Sessões mais curtas que isto não perguntam onde a pessoa parou.
const ASK_AFTER_MINUTES: f64 = 5.0;
const EVENT: &str = "playing-changed";

/// Até onde vai o pedido para abrir um jogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// Falando com a loja. Outro clique não faz nada.
    Calling,
    /// A loja recebeu o pedido e o jogo ainda não apareceu.
    Waiting,
    Running,
}

#[derive(Debug, Clone, Copy)]
struct Play {
    phase: Phase,
    /// Segundos desde 1970: quando o jogo abriu ou o pedido foi feito.
    since: i64,
    /// Já há quem acompanhe esta cópia.
    watched: bool,
    /// Pedido repetido com a sessão ainda aberta, como quem fecha e abre de novo.
    again: Option<Instant>,
}

/// Cópias abrindo ou abertas, e quantas sessões fechadas ainda têm o que fazer.
#[derive(Default)]
pub struct Playing(Mutex<HashMap<i64, Play>>, AtomicUsize);

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl Playing {
    fn lock(&self) -> MutexGuard<'_, HashMap<i64, Play>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Os jogos abertos. Um que ainda está abrindo não conta: ele pode não abrir.
    pub fn open(&self) -> Vec<i64> {
        let list = self.lock();
        let open = list.iter().filter(|(_, play)| play.phase == Phase::Running);
        open.map(|(copy, _)| *copy).collect()
    }

    /// Há um jogo abrindo, aberto, ou fechado com o comando de depois ou a cópia
    /// dos saves por terminar.
    pub fn busy(&self) -> bool {
        !self.lock().is_empty() || self.1.load(Ordering::SeqCst) > 0
    }

    /// Anota um pedido novo. `None` se já há um em andamento; senão, diz se é o
    /// primeiro desta vez.
    fn call(&self, copy: i64) -> Option<bool> {
        let mut list = self.lock();
        match list.get_mut(&copy) {
            Some(play) if play.phase == Phase::Calling => None,
            Some(play) => {
                play.again = Some(Instant::now());
                Some(false)
            }
            None => {
                list.insert(
                    copy,
                    Play {
                        phase: Phase::Calling,
                        since: now(),
                        watched: false,
                        again: None,
                    },
                );
                Some(true)
            }
        }
    }

    fn set(&self, copy: i64, phase: Phase) {
        if let Some(play) = self.lock().get_mut(&copy) {
            play.phase = phase;
            play.since = now();
            if phase == Phase::Running {
                play.again = None;
            }
        }
    }

    /// `false` se alguém já acompanha.
    fn watch(&self, copy: i64) -> bool {
        let mut list = self.lock();
        let play = list.entry(copy).or_insert(Play {
            phase: Phase::Waiting,
            since: now(),
            watched: false,
            again: None,
        });
        if play.phase == Phase::Calling {
            play.phase = Phase::Waiting;
        }
        !std::mem::replace(&mut play.watched, true)
    }

    /// O pedido não deu certo. Quem já acompanhava continua.
    fn give_up(&self, copy: i64) {
        self.lock().retain(|id, play| *id != copy || play.watched);
    }

    fn end(&self, copy: i64) {
        self.lock().remove(&copy);
    }

    fn expected(&self, copy: i64) -> bool {
        self.lock()
            .get(&copy)
            .and_then(|play| play.again)
            .is_some_and(|at| at.elapsed() < REOPEN)
    }
}

/// Um jogo aberto ou abrindo, para as telas.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub copy_id: i64,
    /// Id do grupo na biblioteca.
    pub game: i64,
    pub store: Store,
    pub phase: Phase,
    pub since: i64,
}

pub fn now_playing(conn: &Connection, playing: &Playing) -> Result<Vec<NowPlaying>> {
    let list: Vec<(i64, Play)> = playing.lock().iter().map(|(id, p)| (*id, *p)).collect();
    let mut found = Vec::new();
    for (copy_id, play) in list {
        let place: Option<(i64, String)> = conn
            .query_row(
                "SELECT g.group_id, c.store FROM copies c JOIN games g ON g.id = c.game_id
                  WHERE c.id = ?1",
                [copy_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((game, store)) = place
            && let Some(store) = Store::parse(&store)
        {
            found.push(NowPlaying {
                copy_id,
                game,
                store,
                phase: play.phase,
                since: play.since,
            });
        }
    }
    Ok(found)
}

fn announce(app: &AppHandle) {
    let _ = app.emit(EVENT, ());
}

/// Como abrir uma cópia neste computador.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Copy {
    pub copy_id: i64,
    pub store: Store,
    pub version: String,
    pub installed: bool,
    /// Instalada, mas a pasta (ou o programa) não está onde estava.
    pub missing: bool,
    pub path: Option<String>,
    pub family: u32,
    pub warnings: Vec<&'static str>,
    /// Há saves arquivados de quando ela foi desinstalada.
    pub archived: bool,
}

struct Target {
    store: Store,
    id: String,
    path: Option<String>,
    /// Instalada pela Arcádia: abre pela CLI, não pelo programa da loja.
    managed: bool,
}

fn target(conn: &Connection, copy: i64) -> Result<Target> {
    let (store, id, path, installed): (String, String, Option<String>, bool) = conn.query_row(
        "SELECT store, store_game_id, install_path, installed FROM copies WHERE id = ?1",
        [copy],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let store = Store::parse(&store).ok_or_else(|| Error::Action("loja desconhecida".into()))?;
    if !installed {
        return Err(Error::Action("o jogo não está instalado".into()));
    }
    let managed = installs::path(conn, store, &id)?.is_some();
    Ok(Target {
        store,
        id,
        path,
        managed,
    })
}

/// Sinais de anti-cheat e de launcher de terceiros na pasta do jogo.
pub fn warnings(dir: &Path) -> Vec<&'static str> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        names.push(entry.file_name().to_string_lossy().to_lowercase());
        // Um nível abaixo basta: jogos da Unreal guardam tudo numa subpasta.
        for child in std::fs::read_dir(entry.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            names.push(child.file_name().to_string_lossy().to_lowercase());
        }
    }
    let has = |needles: &[&str]| {
        names
            .iter()
            .any(|name| needles.iter().any(|n| name.starts_with(n)))
    };
    let mut found = Vec::new();
    if has(&["easyanticheat", "battleye", "start_protected_game"]) {
        found.push("Usa anti-cheat");
    }
    if has(&["__installer"]) {
        found.push("Abre pelo app da EA");
    }
    if has(&["uplay_r1_loader", "upc_r1_loader", "uplay_install"]) {
        found.push("Abre pelo Ubisoft Connect");
    }
    if has(&["playgtav.exe", "launcherpatcher.exe", "socialclub"]) {
        found.push("Abre pelo launcher da Rockstar");
    }
    found
}

/// As cópias de um jogo, a preferida primeiro: instalada, a última jogada e, no
/// empate, a loja sem DRM.
pub fn copies(conn: &Connection, group: i64) -> Result<Vec<Copy>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.store, g.title, c.installed, c.install_path, c.family_copies
           FROM copies c JOIN games g ON g.id = c.game_id
           JOIN game_groups gr ON gr.id = g.group_id
          WHERE g.group_id = ?1 AND g.hidden = 0 AND g.kind <> 'extra'
          ORDER BY c.installed DESC, c.family_copies > 0, g.id IS gr.pinned_game_id DESC, g.kind = 'test',
                   (SELECT max(started_at) FROM play_sessions p WHERE p.copy_id = c.id)
                       DESC NULLS LAST,
                   c.last_played_at DESC NULLS LAST,
                   c.id IS gr.recommended_copy_id DESC, g.kind = 'main',
                   g.release_year DESC NULLS LAST,
                   CASE c.store WHEN 'gog' THEN 0 WHEN 'steam' THEN 1 ELSE 2 END, c.id",
    )?;
    let rows = stmt.query_map([group], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, bool>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, u32>(5)?,
        ))
    })?;
    let mut list = Vec::new();
    for row in rows {
        let (copy_id, store, version, installed, path, family) = row?;
        let Some(store) = Store::parse(&store) else {
            continue;
        };
        let path = path.filter(|_| installed);
        list.push(Copy {
            copy_id,
            store,
            version,
            installed,
            missing: match store {
                Store::Manual => !manual_program(conn, copy_id)?.is_some_and(|exe| exe.is_file()),
                _ => path
                    .as_deref()
                    .is_some_and(|path| !Path::new(path).is_dir()),
            },
            family,
            warnings: path
                .as_deref()
                .map(|path| warnings(Path::new(path)))
                .unwrap_or_default(),
            path,
            archived: false,
        });
    }
    Ok(list)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GogInfo {
    play_tasks: Vec<GogTask>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GogTask {
    #[serde(default)]
    is_primary: bool,
    path: Option<String>,
    working_dir: Option<String>,
    arguments: Option<String>,
}

/// Separa os argumentos, respeitando aspas.
fn split_arguments(text: &str) -> Vec<String> {
    let (mut list, mut current, mut quoted) = (Vec::new(), String::new(), false);
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if !current.is_empty() {
                    list.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        list.push(current);
    }
    list
}

/// O programa, os argumentos e a pasta que o `goggame-<id>.info` manda abrir.
pub(crate) fn gog_task(dir: &Path, id: &str) -> Result<(PathBuf, Vec<String>, PathBuf)> {
    let broken = || {
        Error::Fixable(
            "Não achei o programa deste jogo. Algum arquivo pode ter sido apagado.",
            Fix::Verify,
        )
    };
    let json = std::fs::read(dir.join(format!("goggame-{id}.info"))).map_err(|_| broken())?;
    let info: GogInfo = serde_json::from_slice(&json).map_err(|_| broken())?;
    let task = info
        .play_tasks
        .into_iter()
        .find(|task| task.is_primary && task.path.is_some())
        .ok_or_else(broken)?;
    let native = |path: &str| dir.join(path.replace('\\', std::path::MAIN_SEPARATOR_STR));
    let program = native(task.path.as_deref().ok_or_else(broken)?);
    let folder = match &task.working_dir {
        Some(folder) if !folder.is_empty() => native(folder),
        _ => dir.to_owned(),
    };
    Ok((
        program,
        split_arguments(task.arguments.as_deref().unwrap_or("")),
        folder,
    ))
}

fn open(app: &AppHandle, url: String) -> Result<()> {
    Ok(app.opener().open_url(url, None::<&str>)?)
}

/// O programa de um jogo avulso.
fn manual_program(conn: &Connection, copy: i64) -> Result<Option<PathBuf>> {
    let path: Option<String> = conn
        .query_row(
            "SELECT i.path FROM installs i JOIN copies c
                 ON c.store = i.store AND c.store_game_id = i.store_game_id
              WHERE c.id = ?1",
            [copy],
            |row| row.get(0),
        )
        .optional()?;
    Ok(path.map(PathBuf::from))
}

pub async fn launch(app: &AppHandle, copy: i64) -> Result<()> {
    // Até o pedido entrar em `Playing`, é isto que segura a atualização do app.
    let _work = crate::update::work()?;
    let target = target(&app.state::<Database>().lock(), copy)?;
    let folder = target.path.as_deref().map(PathBuf::from);
    // Já aberto, pela Arcádia ou por fora: duas cópias disputariam o mesmo save.
    if let Some(dir) = folder.clone() {
        let search = dir.clone();
        let pids = tauri::async_runtime::spawn_blocking(move || match System::new() {
            Ok(mut system) => running(&mut system, &search),
            Err(_) => Vec::new(),
        })
        .await?;
        if !pids.is_empty() {
            window::focus(&pids);
            track(app, copy, dir);
            return Ok(());
        }
    }
    let ours = target.managed || target.store == Store::Gog;
    if ours && target.store != Store::Manual && !folder.as_deref().is_some_and(Path::is_dir) {
        sync::announce(app);
        return Err(Error::Fixable(
            "A pasta deste jogo sumiu. Se ela fica em outro disco, ligue o disco e tente de novo.",
            Fix::Reinstall,
        ));
    }
    let playing = app.state::<Playing>();
    let Some(first) = playing.call(copy) else {
        return Ok(());
    };
    announce(app);
    if let Err(e) = call(app, copy, &target, first).await {
        playing.give_up(copy);
        announce(app);
        if first && let Err(e) = run_after(app, copy).await {
            logs::game_error(app, "comando depois do jogo", copy, &e.to_string());
        }
        return Err(e);
    }
    match folder {
        Some(path) => track(app, copy, path),
        // Sem pasta conhecida não há o que acompanhar.
        None => {
            playing.give_up(copy);
            announce(app);
        }
    }
    Ok(())
}

/// Pede à loja, ou ao programa do jogo, para abrir.
async fn call(app: &AppHandle, copy: i64, target: &Target, first: bool) -> Result<()> {
    let id = &target.id;
    if first {
        let plan = scripts::plan(&app.state::<Database>().lock(), copy)?;
        tauri::async_runtime::spawn_blocking(move || scripts::before(&plan)).await??;
    }
    match target.store {
        Store::Steam => open(app, format!("steam://rungameid/{id}")),
        Store::Gog => {
            let dir = target
                .path
                .as_deref()
                .ok_or_else(|| Error::Action("sem pasta de instalação".into()))?;
            let (program, arguments, folder) = gog_task(Path::new(dir), id)?;
            std::process::Command::new(program)
                .args(arguments)
                .current_dir(folder)
                .spawn()?;
            Ok(())
        }
        Store::Epic if target.managed => {
            match call_tool(app, Tool::Legendary, copy, target, &["launch", id]).await {
                // O jogo está no PC: sem internet, ele abre sem falar com a Epic.
                Err(Error::Offline) => {
                    let args = ["launch", id, "--offline"];
                    call_tool(app, Tool::Legendary, copy, target, &args).await
                }
                result => result,
            }
        }
        Store::Epic => {
            let game = id.clone();
            let url = tauri::async_runtime::spawn_blocking(move || epic::launch_url(&game)).await?;
            open(app, url)
        }
        Store::Amazon if target.managed => {
            call_tool(app, Tool::Nile, copy, target, &["launch", id]).await
        }
        Store::Amazon => open(app, format!("amazon-games://play/{id}")),
        // O app da itch confirma antes de abrir.
        Store::Itch => open(app, format!("itch://install?game_id={id}&launch")),
        Store::Manual => {
            let exe = manual_program(&app.state::<Database>().lock(), copy)?
                .filter(|exe| exe.is_file())
                .ok_or(Error::Fixable(
                    "O programa deste jogo não está mais no lugar.",
                    Fix::Program,
                ))?;
            let folder = exe.parent().unwrap_or(Path::new("."));
            std::process::Command::new(&exe)
                .current_dir(folder)
                .spawn()?;
            Ok(())
        }
    }
}

/// Abre pela CLI e espera o jogo aparecer, ou o motivo de não ter aberto.
async fn call_tool(
    app: &AppHandle,
    tool: Tool,
    copy: i64,
    target: &Target,
    args: &[&str],
) -> Result<()> {
    let dir = PathBuf::from(target.path.as_deref().unwrap_or_default());
    let mut system = System::new().map_err(|e| Error::Action(e.to_string()))?;
    let output = tool
        .launch(app, args, || !running(&mut system, &dir).is_empty())
        .await?;
    match output.and_then(|output| refusal(tool, &output)) {
        Some((line, error)) => {
            logs::game_error(app, tool.name(), copy, &line);
            Err(error)
        }
        // Um jogo que abre pelo programa de outra empresa sai da CLI na hora.
        None => Ok(()),
    }
}

/// O que impediu a CLI de abrir o jogo. O Nile sai como se tivesse dado certo.
fn refusal(tool: Tool, output: &Output) -> Option<(String, Error)> {
    let wrong = |line: &&str| ["ERROR", "CRITICAL"].iter().any(|word| line.contains(word));
    let line = output.stderr.lines().rev().find(wrong);
    if output.success && line.is_none() {
        return None;
    }
    let line = line.or(output.stderr.lines().last()).unwrap_or("").trim();
    if line.contains("Game is out of date") {
        let error = Error::Fixable(
            "Este jogo tem uma atualização, e a Epic só o abre atualizado.",
            Fix::Update,
        );
        return Some((line.to_owned(), error));
    }
    let cause = output.stderr.lines().find_map(|line| tool.diagnose(line));
    let error = cause.unwrap_or(Error::Fixable(
        "O jogo não abriu. Verificar os arquivos costuma resolver.",
        Fix::Verify,
    ));
    Some((line.to_owned(), error))
}

/// Processos cujo executável está dentro da pasta do jogo.
fn running(system: &mut System, dir: &Path) -> Vec<u32> {
    let refresh = ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh);
    let lower = |path: &Path| path.to_string_lossy().replace('\\', "/").to_lowercase();
    let prefix = format!("{}/", lower(dir).trim_end_matches('/'));
    system
        .processes()
        .iter()
        .filter(|(_, p)| p.exe().is_some_and(|exe| lower(exe).starts_with(&prefix)))
        .map(|(pid, _)| pid.as_u32())
        .collect()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Ended {
    group_id: i64,
    /// A versão jogada: é nela que a nota fica.
    version_id: i64,
    title: String,
}

fn track(app: &AppHandle, copy: i64, dir: PathBuf) {
    if !app.state::<Playing>().watch(copy) {
        return announce(app);
    }
    announce(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let played = watch(&app, copy, &dir).await.unwrap_or_else(|e| {
            logs::game_error(&app, "sessão de jogo", copy, &e.to_string());
            false
        });
        // Conta antes de tirar o jogo da lista: não pode haver um instante livre no meio.
        app.state::<Playing>().1.fetch_add(1, Ordering::SeqCst);
        app.state::<Playing>().end(copy);
        announce(&app);
        sync::announce(&app);
        // O comando de depois roda mesmo se o jogo não abriu: ele pode desfazer o
        // que o de antes fez.
        if let Err(e) = run_after(&app, copy).await {
            logs::game_error(&app, "comando depois do jogo", copy, &e.to_string());
        }
        if played && let Err(e) = backup::after_session(&app, copy).await {
            logs::game_error(&app, "cópia dos saves", copy, &e.to_string());
        }
        app.state::<Playing>().1.fetch_sub(1, Ordering::SeqCst);
        if played {
            match achievements::after_session(&app, copy).await {
                Ok(()) => sync::announce(&app),
                Err(e) => logs::game_error(&app, "conquistas", copy, &e.to_string()),
            }
        }
    });
}

/// O status no Discord. Sem ele a sessão segue igual.
async fn presence(app: &AppHandle, copy: i64, since: i64, shown: &mut Option<discord::Presence>) {
    let title: rusqlite::Result<String> = app.state::<Database>().lock().query_row(
        "SELECT gr.title FROM copies c JOIN games g ON g.id = c.game_id
           JOIN game_groups gr ON gr.id = g.group_id WHERE c.id = ?1",
        [copy],
        |row| row.get(0),
    );
    if let Ok(title) = title {
        discord::keep(shown, &title, since).await;
    }
}

async fn run_after(app: &AppHandle, copy: i64) -> Result<()> {
    let plan = scripts::plan(&app.state::<Database>().lock(), copy)?;
    tauri::async_runtime::spawn_blocking(move || scripts::after(&plan)).await?
}

/// Acompanha até o jogo fechar. `false` se ele não chegou a abrir.
async fn watch(app: &AppHandle, copy: i64, dir: &Path) -> Result<bool> {
    let mut system = System::new().map_err(|e| Error::Action(e.to_string()))?;
    let mut waited = 0;
    while running(&mut system, dir).is_empty() {
        waited += 1;
        if waited > WAIT_FOR_START {
            return Ok(false);
        }
        tokio::time::sleep(POLL).await;
    }
    let db = app.state::<Database>();
    let session = start_session(&db.lock(), copy)?;
    let playing = app.state::<Playing>();
    playing.set(copy, Phase::Running);
    announce(app);
    sync::announce(app);
    let started = now();
    // Guardado até o jogo fechar: ao ser solto, o Discord apaga o status.
    let (mut shown, mut beat) = (None, 0u32);
    let shots = app.path().app_data_dir()?.join("prints");
    let (mut gone, mut ticks) = (0, 0u32);
    while gone < GONE_AFTER || playing.expected(copy) {
        // A opção vale também com o jogo aberto, ligada ou desligada.
        let wanted = crate::settings::load(&db.lock())?.discord_status;
        if !wanted {
            (shown, beat) = (None, 0);
        } else {
            // De tempos em tempos: o Discord pode ser aberto ou reaberto durante o jogo.
            if beat.is_multiple_of(SHARE_EVERY) {
                presence(app, copy, started, &mut shown).await;
            }
            beat += 1;
        }
        tokio::time::sleep(POLL).await;
        let pids = running(&mut system, dir);
        if pids.is_empty() {
            gone += 1;
            continue;
        }
        if gone > 0 {
            gone = 0;
            playing.set(copy, Phase::Running);
            announce(app);
        }
        ticks += 1;
        // O fim anda junto: se a Arcádia fechar, a sessão não se perde.
        touch_session(&db.lock(), session)?;
        // Cedo o bastante para sessões curtas e depois a cada minuto.
        if ticks % SHOT_EVERY == 6 && crate::settings::screenshots(&db.lock())? {
            std::fs::create_dir_all(&shots)?;
            let file = shots.join(format!("copia-{copy}.jpg"));
            if shot::capture(&pids, &file) {
                db.lock().execute(
                    "UPDATE play_sessions SET shot = ?2 WHERE id = ?1",
                    (session, file.to_string_lossy()),
                )?;
            }
        }
    }
    let ended = db
        .lock()
        .query_row(
            "SELECT gr.id, g.id, gr.title FROM play_sessions p
               JOIN copies c ON c.id = p.copy_id JOIN games g ON g.id = c.game_id
               JOIN game_groups gr ON gr.id = g.group_id
              WHERE p.id = ?1 AND gr.no_note = 0
                AND (julianday(p.ended_at) - julianday(p.started_at)) * 1440 >= ?2",
            (session, ASK_AFTER_MINUTES),
            |row| {
                Ok(Ended {
                    group_id: row.get(0)?,
                    version_id: row.get(1)?,
                    title: row.get(2)?,
                })
            },
        )
        .optional()?;
    if let Some(ended) = ended {
        app.emit("session-ended", ended)?;
    }
    Ok(true)
}

fn start_session(conn: &Connection, copy: i64) -> Result<i64> {
    conn.execute(
        "INSERT INTO play_sessions (copy_id, started_at, ended_at)
         VALUES (?1, datetime('now'), datetime('now'))",
        [copy],
    )?;
    Ok(conn.last_insert_rowid())
}

fn touch_session(conn: &Connection, session: i64) -> Result<()> {
    conn.execute(
        "UPDATE play_sessions SET ended_at = datetime('now') WHERE id = ?1",
        [session],
    )?;
    Ok(())
}

pub fn add_note(conn: &Connection, version: i64, note: &str) -> Result<()> {
    let note = note.trim();
    if !note.is_empty() {
        conn.execute(
            "INSERT INTO notes (game_id, note) VALUES (?1, ?2)",
            (version, note),
        )?;
    }
    Ok(())
}

/// Sem texto, a nota é apagada.
pub fn edit_note(conn: &Connection, id: i64, note: &str) -> Result<()> {
    let note = note.trim();
    if note.is_empty() {
        conn.execute("DELETE FROM notes WHERE id = ?1", [id])?;
    } else {
        conn.execute("UPDATE notes SET note = ?2 WHERE id = ?1", (id, note))?;
    }
    Ok(())
}

/// Apaga os prints do jogo, também do disco.
pub fn delete_shot(conn: &Connection, group: i64) -> Result<()> {
    const COPIES: &str = "copy_id IN (SELECT c.id FROM copies c JOIN games g ON g.id = c.game_id
                                       WHERE g.group_id = ?1)";
    let files: Vec<String> = conn
        .prepare(&format!(
            "SELECT DISTINCT shot FROM play_sessions WHERE shot IS NOT NULL AND {COPIES}"
        ))?
        .query_map([group], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for file in files {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    conn.execute(
        &format!("UPDATE play_sessions SET shot = NULL WHERE {COPIES}"),
        [group],
    )?;
    Ok(())
}

pub fn skip_notes(conn: &Connection, group: i64, skip: bool) -> Result<()> {
    conn.execute(
        "UPDATE game_groups SET no_note = ?2 WHERE id = ?1",
        (group, skip),
    )?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Note {
    pub id: i64,
    pub at: String,
    pub note: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Memory {
    /// O print mais recente, como `data:`.
    pub shot: Option<String>,
    /// As notas, da mais nova para a mais antiga.
    pub notes: Vec<Note>,
    pub skip: bool,
}

pub fn memory(conn: &Connection, group: i64) -> Result<Memory> {
    const SESSIONS: &str = "FROM play_sessions p JOIN copies c ON c.id = p.copy_id
        JOIN games g ON g.id = c.game_id WHERE g.group_id = ?1";
    let mut stmt = conn.prepare(
        "SELECT n.id, n.at, n.note FROM notes n JOIN games g ON g.id = n.game_id
          WHERE g.group_id = ?1 ORDER BY n.at DESC, n.id DESC LIMIT 20",
    )?;
    let notes = stmt
        .query_map([group], |row| {
            Ok(Note {
                id: row.get(0)?,
                at: row.get(1)?,
                note: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let file: Option<String> = conn
        .query_row(
            &format!(
                "SELECT p.shot {SESSIONS} AND p.shot IS NOT NULL ORDER BY p.started_at DESC LIMIT 1"
            ),
            [group],
            |row| row.get(0),
        )
        .optional()?;
    let shot = file
        .and_then(|file| std::fs::read(file).ok())
        .map(|bytes| format!("data:image/jpeg;base64,{}", BASE64_STANDARD.encode(bytes)));
    let skip = conn
        .query_row(
            "SELECT no_note FROM game_groups WHERE id = ?1",
            [group],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_default();
    Ok(Memory { shot, notes, skip })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_still_opening_counts_as_busy() {
        let playing = Playing::default();
        assert!(!playing.busy());
        playing.call(1);
        assert!(playing.busy() && playing.open().is_empty());
        playing.end(1);
        assert!(!playing.busy());
        // Jogo fechado com os saves ainda sendo copiados.
        playing.1.fetch_add(1, Ordering::SeqCst);
        assert!(playing.busy());
    }

    #[test]
    fn reads_the_gog_play_task() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("goggame-7.info"),
            r#"{"playTasks":[{"path":"manual.pdf"},
                {"isPrimary":true,"path":"bin\\jogo.exe","workingDir":"bin","arguments":"-a \"b c\""}]}"#,
        )
        .unwrap();
        let (program, arguments, folder) = gog_task(dir.path(), "7").unwrap();
        assert_eq!(program, dir.path().join("bin").join("jogo.exe"));
        assert_eq!(arguments, ["-a", "b c"]);
        assert_eq!(folder, dir.path().join("bin"));
        assert!(gog_task(dir.path(), "8").is_err());
    }

    #[test]
    fn finds_anticheat_and_third_party_launchers() {
        let dir = tempfile::tempdir().unwrap();
        assert!(warnings(dir.path()).is_empty());
        std::fs::create_dir_all(dir.path().join("Game/EasyAntiCheat")).unwrap();
        std::fs::create_dir(dir.path().join("__Installer")).unwrap();
        assert_eq!(
            warnings(dir.path()),
            ["Usa anti-cheat", "Abre pelo app da EA"]
        );
    }
}
