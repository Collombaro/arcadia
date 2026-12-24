//! Cofre sem DRM: os instaladores offline da GOG guardados numa pasta da pessoa
//! (um HD ou o NAS), conferidos e atualizados quando sai versão nova.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use md5::{Digest, Md5};
use reqwest::{StatusCode, header};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Url};

use crate::db::Database;
use crate::error::{Error, Result};
use crate::logs;
use crate::saves::file_name;
use crate::settings;
use crate::stores::{HTTP, gog};

const EVENT: &str = "offline-changed";
const INDEX: &str = "arcadia.json";
const SITE: &str = "https://embed.gog.com";
/// De quantos em quantos bytes a tela é avisada.
const REPORT_EVERY: u64 = 4 << 20;

fn action(message: impl Into<String>) -> Error {
    Error::Action(message.into())
}

#[derive(Deserialize)]
struct Details {
    #[serde(default)]
    downloads: Vec<(String, Platforms)>,
    #[serde(default)]
    dlcs: Vec<Details>,
}

#[derive(Deserialize)]
struct Platforms {
    #[serde(default)]
    windows: Vec<Listed>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Listed {
    manual_url: String,
    name: String,
    version: Option<String>,
    size: Option<String>,
}

/// Instaladores do Windows, em português quando existir, do jogo e das DLCs.
fn installers(details: &Details, into: &mut Vec<Listed>) {
    let chosen = ["portugu", "english"]
        .iter()
        .find_map(|wanted| {
            details
                .downloads
                .iter()
                .find(|(language, _)| language.to_lowercase().contains(wanted))
        })
        .or(details.downloads.first());
    if let Some((_, platforms)) = chosen {
        // Uma correção só serve para quem tem o instalador antigo.
        let patch = |item: &&Listed| {
            let file = item.manual_url.rsplit('/').next().unwrap_or("");
            !file.to_lowercase().contains("patch") && !item.name.to_lowercase().contains("patch")
        };
        into.extend(platforms.windows.iter().filter(patch).cloned());
    }
    for dlc in &details.dlcs {
        installers(dlc, into);
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Saved {
    manual_url: String,
    file: String,
    version: Option<String>,
    size: Option<String>,
    bytes: u64,
    md5: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    title: String,
    files: Vec<Saved>,
}

fn read_index(dir: &Path) -> Index {
    std::fs::read(dir.join(INDEX))
        .ok()
        .and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default()
}

fn write_index(dir: &Path, index: &Index) -> Result<()> {
    std::fs::write(dir.join(INDEX), serde_json::json!(index).to_string())?;
    Ok(())
}

/// O instalador mudou na GOG?
fn outdated(saved: &Saved, listed: &Listed) -> bool {
    saved.version != listed.version || saved.size != listed.size
}

#[derive(Default, Clone, Serialize)]
pub struct Job {
    title: Option<String>,
    file: usize,
    files: usize,
    done: u64,
    total: u64,
    message: Option<String>,
    error: Option<String>,
}

impl Job {
    /// Há um download ou uma conferência em andamento.
    pub fn running(&self) -> bool {
        self.title.is_some()
    }
}

#[derive(Default)]
pub struct OfflineState(Mutex<Job>);

/// A pessoa pediu para parar. O que já veio fica, e continua dali na próxima vez.
static STOP: AtomicBool = AtomicBool::new(false);
const STOPPED: &str = "Parado. O que já baixou fica guardado e continua dali.";

pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

/// Apaga os instaladores guardados de um jogo e devolve quanto o disco ganhou.
pub fn delete(app: &AppHandle, copy: i64) -> Result<u64> {
    if job(&app.state::<OfflineState>()).title.is_some() {
        return Err(action("Espere o trabalho atual do cofre terminar."));
    }
    let db = app.state::<Database>();
    let conn = db.lock();
    let root = settings::vault_dir(&conn)?.ok_or_else(|| action("Escolha a pasta do cofre."))?;
    let (_, store_id, title) = gog_copies(&conn)?
        .into_iter()
        .find(|(id, ..)| *id == copy)
        .ok_or_else(|| action("o jogo não está mais na biblioteca"))?;
    let freed = delete_from(&game_dir(Path::new(&root), &title, &store_id))?;
    let _ = app.emit(EVENT, ());
    Ok(freed)
}

/// Só o que o índice diz que a Arcádia guardou, e os pedaços pela metade.
fn delete_from(dir: &Path) -> Result<u64> {
    let mut freed = 0;
    let known: Vec<String> = read_index(dir).files.into_iter().map(|f| f.file).collect();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if known.contains(&name) || name.ends_with(".part") || name == INDEX {
            freed += entry.metadata().map_or(0, |m| m.len());
            std::fs::remove_file(entry.path())?;
        }
    }
    // Com algo da pessoa dentro, a pasta fica.
    let _ = std::fs::remove_dir(dir);
    Ok(freed)
}

fn update(app: &AppHandle, change: impl FnOnce(&mut Job)) {
    let state = app.state::<OfflineState>();
    change(&mut state.0.lock().unwrap_or_else(|e| e.into_inner()));
    let _ = app.emit(EVENT, ());
}

pub fn job(state: &OfflineState) -> Job {
    state.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    copy_id: i64,
    title: String,
    /// Arquivos já guardados e quanto ocupam.
    files: usize,
    bytes: u64,
}

#[derive(Serialize)]
pub struct Vaulted {
    folder: Option<String>,
    games: Vec<Entry>,
}

fn gog_copies(conn: &Connection) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.store_game_id, g.title FROM copies c JOIN games g ON g.id = c.game_id
          WHERE c.store = 'gog' AND g.hidden = 0 ORDER BY g.title COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn game_dir(root: &Path, title: &str, store_id: &str) -> PathBuf {
    root.join(format!("{} [{}]", file_name(title), file_name(store_id)))
}

pub fn list(conn: &Connection) -> Result<Vaulted> {
    let folder = settings::vault_dir(conn)?;
    let games = gog_copies(conn)?
        .into_iter()
        .map(|(copy_id, store_id, title)| {
            let index = folder
                .as_ref()
                .map(|root| read_index(&game_dir(Path::new(root), &title, &store_id)))
                .unwrap_or_default();
            Entry {
                copy_id,
                title,
                files: index.files.len(),
                bytes: index.files.iter().map(|f| f.bytes).sum(),
            }
        })
        .collect();
    Ok(Vaulted { folder, games })
}

fn hash(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Md5::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A GOG publica a soma de cada instalador ao lado dele, em `<arquivo>.xml`.
async fn checksum(url: &Url) -> Option<String> {
    let mut xml = url.clone();
    xml.set_path(&format!("{}.xml", url.path()));
    let text = HTTP
        .get(xml)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    let sum = text.split_once("md5=\"")?.1.split('"').next()?;
    (sum.len() == 32).then(|| sum.to_lowercase())
}

/// Baixa um instalador, continuando de onde parou, e confere o que chegou.
async fn fetch(app: &AppHandle, token: &str, listed: &Listed, dir: &Path) -> Result<Saved> {
    let url = format!("{SITE}{}", listed.manual_url);
    // O primeiro pedido só descobre o endereço final e o nome do arquivo.
    let head = HTTP
        .get(&url)
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?;
    let target = head.url().clone();
    let name = target
        .path_segments()
        .and_then(|mut parts| parts.next_back())
        .map(percent_decode)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| action("a GOG não informou o nome do instalador"))?;
    let path = dir.join(file_name(&name));
    let part = dir.join(format!("{}.part", file_name(&name)));
    let have = std::fs::metadata(&part).map_or(0, |m| m.len());
    let mut response = if have == 0 {
        head
    } else {
        HTTP.get(target.clone())
            .header(header::RANGE, format!("bytes={have}-"))
            .send()
            .await?
            .error_for_status()?
    };
    let resumed = response.status() == StatusCode::PARTIAL_CONTENT;
    let mut done = if resumed { have } else { 0 };
    let total = response.content_length().map(|n| n + done);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(&part)?;
    update(app, |job| {
        (job.done, job.total) = (done, total.unwrap_or(0))
    });
    let mut reported = done;
    while let Some(chunk) = response.chunk().await? {
        file.write_all(&chunk)?;
        done += chunk.len() as u64;
        if STOP.load(Ordering::Relaxed) {
            file.flush()?;
            return Err(action(STOPPED));
        }
        if done - reported >= REPORT_EVERY {
            reported = done;
            update(app, |job| job.done = done);
        }
    }
    file.flush()?;
    drop(file);
    if total.is_some_and(|total| total != done) {
        return Err(action(format!("{name} veio incompleto. Tente de novo.")));
    }
    let md5 = checksum(&target).await;
    if let Some(expected) = &md5 {
        let check = part.clone();
        let actual = tauri::async_runtime::spawn_blocking(move || hash(&check))
            .await
            .map_err(|e| action(e.to_string()))??;
        if actual != *expected {
            std::fs::remove_file(&part)?;
            return Err(action(format!(
                "{name} veio corrompido e foi descartado. Tente de novo."
            )));
        }
    }
    std::fs::rename(&part, &path)?;
    Ok(Saved {
        manual_url: listed.manual_url.clone(),
        file: file_name(&name),
        version: listed.version.clone(),
        size: listed.size.clone(),
        bytes: done,
        md5,
    })
}

/// Guarda o que falta ou mudou de um jogo. Devolve quantos arquivos baixou.
async fn keep(app: &AppHandle, root: &Path, store_id: &str, title: &str) -> Result<usize> {
    let token = gog::token(app).await?;
    let details: Details = HTTP
        .get(format!("{SITE}/account/gameDetails/{store_id}.json"))
        .bearer_auth(&token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let mut listed = Vec::new();
    installers(&details, &mut listed);
    if listed.is_empty() {
        return Err(action(format!(
            "A GOG não oferece instalador de Windows para {title}."
        )));
    }
    let dir = game_dir(root, title, store_id);
    std::fs::create_dir_all(&dir)?;
    let mut index = read_index(&dir);
    index.title = title.to_owned();
    let mut saved: HashMap<String, Saved> = index
        .files
        .drain(..)
        .map(|f| (f.manual_url.clone(), f))
        .collect();
    let mut count = 0;
    for (n, item) in listed.iter().enumerate() {
        let current = saved
            .get(&item.manual_url)
            .filter(|f| !outdated(f, item) && dir.join(&f.file).is_file())
            .cloned();
        let file = match current {
            Some(file) => file,
            None => {
                update(app, |job| {
                    job.title = Some(format!("{title}: {}", item.name));
                    (job.file, job.files) = (n + 1, listed.len());
                });
                // O token vence em uma hora; um jogo grande passa disso.
                let token = gog::token(app).await?;
                let fresh = fetch(app, &token, item, &dir).await?;
                count += 1;
                // A versão antiga só sai depois que a nova está conferida.
                if let Some(old) = saved.remove(&item.manual_url)
                    && old.file != fresh.file
                {
                    // O índice fica numa pasta que outras pessoas podem alterar, como a de um NAS.
                    let _ = std::fs::remove_file(dir.join(file_name(&old.file)));
                }
                fresh
            }
        };
        saved.remove(&item.manual_url);
        index.files.push(file);
        // Gravado a cada arquivo, para uma interrupção não perder o que já veio.
        write_index(&dir, &index)?;
    }
    Ok(count)
}

/// Confere os arquivos guardados contra as somas anotadas.
fn verify(dir: &Path) -> (usize, Vec<String>) {
    let index = read_index(dir);
    let mut bad = Vec::new();
    for file in &index.files {
        let path = dir.join(&file.file);
        let good = std::fs::metadata(&path).is_ok_and(|m| m.len() == file.bytes)
            && file
                .md5
                .as_ref()
                .is_none_or(|sum| hash(&path).is_ok_and(|actual| actual == *sum));
        if !good {
            bad.push(file.file.clone());
        }
    }
    (index.files.len(), bad)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Task {
    /// Baixar um jogo.
    Save,
    /// Procurar versões novas de tudo que já está guardado.
    Update,
    /// Conferir os arquivos no disco.
    Verify,
}

async fn work(app: &AppHandle, task: Task, copy: Option<i64>) -> Result<String> {
    let (root, copies) = {
        let db = app.state::<Database>();
        let conn = db.lock();
        let root =
            settings::vault_dir(&conn)?.ok_or_else(|| action("Escolha a pasta do cofre."))?;
        (PathBuf::from(root), gog_copies(&conn)?)
    };
    let wanted = copies
        .into_iter()
        .filter(|(id, store_id, title)| match task {
            Task::Save => copy == Some(*id),
            Task::Update | Task::Verify => game_dir(&root, title, store_id).join(INDEX).is_file(),
        });
    let (mut files, mut bad) = (0, Vec::new());
    for (_, store_id, title) in wanted {
        match task {
            Task::Save | Task::Update => files += keep(app, &root, &store_id, &title).await?,
            Task::Verify => {
                update(app, |job| job.title = Some(format!("Conferindo {title}")));
                let dir = game_dir(&root, &title, &store_id);
                let (checked, broken) = tauri::async_runtime::spawn_blocking(move || verify(&dir))
                    .await
                    .map_err(|e| action(e.to_string()))?;
                files += checked;
                bad.extend(broken);
            }
        }
    }
    Ok(match task {
        Task::Verify if bad.is_empty() => format!("{files} arquivos conferidos, todos certos."),
        Task::Verify => format!("Com problema: {}. Baixe o jogo de novo.", bad.join(", ")),
        _ if files == 0 => "Já está tudo em dia.".into(),
        _ => format!("{files} arquivos guardados."),
    })
}

/// Roda em segundo plano, um trabalho por vez.
pub fn start(app: &AppHandle, task: Task, copy: Option<i64>) -> Result<()> {
    {
        let state = app.state::<OfflineState>();
        let mut job = state.0.lock().unwrap_or_else(|e| e.into_inner());
        if job.title.is_some() {
            return Err(action("Espere o trabalho atual do cofre terminar."));
        }
        STOP.store(false, Ordering::Relaxed);
        *job = Job {
            title: Some("Começando".into()),
            ..Job::default()
        };
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = work(&app, task, copy).await;
        let stopped = STOP.load(Ordering::Relaxed);
        let result = match result {
            Err(_) if stopped => Ok(STOPPED.to_owned()),
            result => result,
        };
        if let Err(e) = &result {
            logs::error("cofre de instaladores", &e.to_string());
        }
        update(&app, |job| {
            *job = Job::default();
            match result {
                Ok(message) => job.message = Some(message),
                Err(e) => job.error = Some(e.to_string()),
            }
        });
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_windows_installers_in_portuguese_and_checks_files() {
        let details: Details = serde_json::from_str(
            r#"{"downloads":[["English",{"windows":[{"manualUrl":"/en","name":"A","version":"1","size":"1 MB"}]}],
                 ["português do Brasil",{"windows":[{"manualUrl":"/pt","name":"A","version":"1","size":"1 MB"},
                     {"manualUrl":"/downloads/jogo/pt1patch1","name":"A (1.0 para 1.1)","version":"1.1","size":"1 MB"}]}]],
                "dlcs":[{"downloads":[["English",{"windows":[{"manualUrl":"/dlc","name":"B","version":null,"size":null}]}]]}]}"#,
        )
        .unwrap();
        let mut list = Vec::new();
        installers(&details, &mut list);
        let urls: Vec<_> = list.iter().map(|l| l.manual_url.as_str()).collect();
        assert_eq!(urls, ["/pt", "/dlc"]);
        assert_eq!(percent_decode("setup%20a%2B1.exe%"), "setup a+1.exe%");

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.exe"), "abc").unwrap();
        let file = Saved {
            manual_url: "/pt".into(),
            file: "a.exe".into(),
            version: Some("1".into()),
            size: Some("1 MB".into()),
            bytes: 3,
            md5: Some("900150983cd24fb0d6963f7d28e17f72".into()),
        };
        assert!(!outdated(&file, &list[0]));
        std::fs::write(dir.path().join("meu.txt"), "x").unwrap();
        write_index(
            dir.path(),
            &Index {
                title: "A".into(),
                files: vec![file],
            },
        )
        .unwrap();
        assert_eq!(verify(dir.path()), (1, vec![]));
        std::fs::write(dir.path().join("a.exe"), "abd").unwrap();
        assert_eq!(verify(dir.path()).1, ["a.exe"]);
        delete_from(dir.path()).unwrap();
        assert!(dir.path().join("meu.txt").is_file() && !dir.path().join("a.exe").exists());
    }
}
