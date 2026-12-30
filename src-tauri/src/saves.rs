//! Onde cada jogo guarda o progresso, pelo manifesto do Ludusavi, e o que se faz
//! com isso: arquivar antes de desinstalar, restaurar e levar o save de uma loja
//! para outra. Nada é apagado nem sobrescrito sem cópia antes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::error::{Error, Result};
use crate::library::{Store, normalize_title};
use crate::stores::{self, HTTP};
use crate::{install, logs, sync};

const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";
const MANIFEST_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Jogo parado há mais que isso é candidato a arquivar.
const IDLE_DAYS: i64 = 90;

fn action(message: impl Into<String>) -> Error {
    Error::Action(message.into())
}

#[derive(Debug, Deserialize)]
struct Entry {
    #[serde(default)]
    files: BTreeMap<String, Rule>,
}

#[derive(Debug, Default, Deserialize)]
struct Rule {
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    when: Vec<When>,
}

#[derive(Debug, Deserialize)]
struct When {
    os: Option<String>,
    store: Option<String>,
}

/// O manifesto tem 17 MB: só o trecho do jogo pedido é interpretado.
fn find<'a>(manifest: &'a str, store: Store, id: &str, title: &str) -> Option<&'a str> {
    let mut starts: Vec<usize> = vec![0];
    starts.extend(manifest.match_indices('\n').filter_map(|(i, _)| {
        let next = manifest.as_bytes().get(i + 1)?;
        (!matches!(next, b' ' | b'\n' | b'\r')).then_some(i + 1)
    }));
    starts.push(manifest.len());
    let blocks = || starts.windows(2).map(|w| &manifest[w[0]..w[1]]);
    let by_id = match store {
        Store::Steam => Some(format!("\n  steam:\n    id: {id}\n")),
        Store::Gog => Some(format!("\n  gog:\n    id: {id}\n")),
        Store::Epic | Store::Amazon | Store::Itch | Store::Manual => None,
    };
    if let Some(needle) = by_id
        && let Some(block) = blocks().find(|block| block.contains(&needle))
    {
        return Some(block);
    }
    let wanted = normalize_title(title);
    blocks().find(|block| {
        let name = block.lines().next().unwrap_or("").trim_end_matches(':');
        normalize_title(name.trim_matches(['"', '\''])) == wanted
    })
}

/// Pastas do computador que o manifesto cita.
struct Places {
    base: PathBuf,
    root: PathBuf,
    vars: Vec<(&'static str, PathBuf)>,
}

fn places(app: &AppHandle, store: Store, base: &Path) -> Result<Places> {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let home = app.path().home_dir()?;
    let mut vars = vec![
        ("<home>", home.clone()),
        ("<winDocuments>", app.path().document_dir()?),
    ];
    for (key, name) in [
        ("<winAppData>", "APPDATA"),
        ("<winLocalAppData>", "LOCALAPPDATA"),
        ("<winPublic>", "PUBLIC"),
        ("<winProgramData>", "ProgramData"),
        ("<winDir>", "WINDIR"),
        ("<osUserName>", "USERNAME"),
    ] {
        if let Some(path) = env(name) {
            vars.push((key, path));
        }
    }
    let parent = base.parent().unwrap_or(base).to_owned();
    let root = match store {
        Store::Steam => stores::steam::root().unwrap_or(parent),
        _ => parent,
    };
    Ok(Places {
        base: base.to_owned(),
        root,
        vars,
    })
}

/// O caminho com as variáveis trocadas, ainda podendo ter `*`.
fn fill(pattern: &str, places: &Places) -> Option<String> {
    let mut path = pattern
        .replace("<base>", &places.base.to_string_lossy())
        .replace("<root>", &places.root.to_string_lossy())
        .replace("<game>", &places.base.file_name()?.to_string_lossy())
        .replace("<storeUserId>", "*");
    for (key, value) in &places.vars {
        path = path.replace(key, &value.to_string_lossy());
    }
    // Variável que não existe aqui, como as do Linux.
    (!path.contains('<')).then(|| path.replace('\\', "/"))
}

fn matches(pattern: &str, name: &str) -> bool {
    let (pattern, name) = (pattern.to_lowercase(), name.to_lowercase());
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<_> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

/// Caminhos que existem e batem com o padrão.
pub(crate) fn expand(pattern: &str) -> Vec<PathBuf> {
    if !pattern.contains('*') {
        let path = PathBuf::from(pattern);
        return if path.exists() { vec![path] } else { vec![] };
    }
    let mut found = vec![PathBuf::new()];
    for (index, part) in pattern.split('/').enumerate() {
        if part.contains('*') {
            found = found
                .iter()
                .flat_map(|dir| {
                    std::fs::read_dir(dir)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter(|e| matches(part, &e.file_name().to_string_lossy()))
                        .map(|e| e.path())
                })
                .collect();
        } else {
            for path in &mut found {
                // "" no começo é a raiz; "C:" precisa da barra para ser o disco.
                match (index, part) {
                    (0, "") => path.push("/"),
                    (0, drive) if drive.ends_with(':') => path.push(format!("{drive}/")),
                    _ => path.push(part),
                }
            }
        }
    }
    found.retain(|path| path.exists());
    found
}

fn store_tag(store: Store) -> &'static str {
    match store {
        Store::Steam => "steam",
        Store::Gog => "gog",
        Store::Epic => "epic",
        Store::Amazon => "prime",
        // O manifesto não distingue: vale o que não depende de loja.
        Store::Itch | Store::Manual => "",
    }
}

/// Padrões que valem para a loja, no Windows. `saves_only` deixa de fora a
/// configuração.
fn patterns(block: &str, store: Store, saves_only: bool) -> Result<Vec<String>> {
    let parsed: BTreeMap<String, Entry> = serde_yaml_ng::from_str(block)
        .map_err(|_| action("A lista de pastas de saves mudou de formato. Atualize a Arcádia."))?;
    Ok(parsed
        .into_values()
        .flat_map(|entry| entry.files)
        .filter(|(_, rule)| {
            let kind = |name: &str| rule.tags.iter().any(|t| t == name);
            let wanted = kind("save") || (!saves_only && (kind("config") || rule.tags.is_empty()));
            let here = rule.when.is_empty()
                || rule.when.iter().any(|w| {
                    w.os.as_deref().is_none_or(|os| os == "windows")
                        && w.store.as_deref().is_none_or(|s| s == store_tag(store))
                });
            wanted && here
        })
        .map(|(pattern, _)| pattern)
        .collect())
}

pub(crate) async fn manifest(app: &AppHandle) -> Result<String> {
    let file = app.path().app_data_dir()?.join("ludusavi.yaml");
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .is_ok_and(|at| {
            SystemTime::now()
                .duration_since(at)
                .is_ok_and(|age| age < MANIFEST_AGE)
        });
    if !fresh {
        let downloaded = async {
            let response = HTTP
                .get(MANIFEST_URL)
                .timeout(Duration::from_secs(300))
                .send()
                .await?
                .error_for_status()?;
            Ok::<_, Error>(response.bytes().await?)
        }
        .await;
        match downloaded {
            Ok(bytes) => std::fs::write(&file, bytes)?,
            // Sem internet, a cópia antiga ainda serve.
            Err(e) if !file.is_file() => return Err(e),
            Err(_) => {}
        }
    }
    Ok(std::fs::read_to_string(file)?)
}

pub(crate) struct Copy {
    pub store: Store,
    pub id: String,
    pub title: String,
    pub group: String,
    pub base: PathBuf,
}

pub(crate) fn copy(conn: &Connection, id: i64) -> Result<Copy> {
    let (store, store_id, title, group, path): (String, String, String, String, Option<String>) =
        conn.query_row(
            "SELECT c.store, c.store_game_id, g.title, gr.title, c.install_path
               FROM copies c JOIN games g ON g.id = c.game_id
               JOIN game_groups gr ON gr.id = g.group_id WHERE c.id = ?1",
            [id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )?;
    Ok(Copy {
        store: Store::parse(&store).ok_or_else(|| action("loja desconhecida"))?,
        id: store_id,
        title,
        group,
        base: path
            .ok_or_else(|| action("o jogo precisa estar instalado"))?
            .into(),
    })
}

/// Os padrões preenchidos do jogo de uma cópia.
pub(crate) async fn locations(
    app: &AppHandle,
    copy: &Copy,
    saves_only: bool,
) -> Result<Vec<String>> {
    let manifest = manifest(app).await?;
    locations_in(app, &manifest, copy, saves_only)
}

/// O mesmo, com o manifesto já lido: para quem olha várias cópias de uma vez.
pub(crate) fn locations_in(
    app: &AppHandle,
    manifest: &str,
    copy: &Copy,
    saves_only: bool,
) -> Result<Vec<String>> {
    let block = find(manifest, copy.store, &copy.id, &copy.title)
        .ok_or_else(|| action("Não sei onde este jogo guarda os saves."))?;
    let places = places(app, copy.store, &copy.base)?;
    Ok(patterns(block, copy.store, saves_only)?
        .iter()
        .filter_map(|pattern| fill(pattern, &places))
        .collect())
}

/// Copia arquivo ou pasta.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(from, to)?;
    }
    Ok(())
}

/// Nome de pasta aceito pelo Windows.
pub(crate) fn file_name(text: &str) -> String {
    let clean: String = text
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_end_matches('.').to_owned();
    if clean.is_empty() {
        "jogo".into()
    } else {
        clean
    }
}

pub(crate) fn stamp() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn archive_dir(app: &AppHandle, copy: &Copy) -> Result<PathBuf> {
    Ok(app
        .path()
        .app_data_dir()?
        .join("arquivo")
        .join(file_name(&copy.group))
        .join(format!("{}-{}", copy.store.as_str(), file_name(&copy.id))))
}

/// Quando os saves deste jogo foram arquivados e quanto ocupam, se foram.
pub(crate) fn archived(app: &AppHandle, copy: &Copy) -> Result<Option<(u64, i64)>> {
    let dir = archive_dir(app, copy)?;
    let at = std::fs::metadata(dir.join("index.json")).and_then(|m| m.modified());
    Ok(at.ok().map(|at| {
        let at = at.duration_since(SystemTime::UNIX_EPOCH);
        (at.map_or(0, |d| d.as_secs()), size_of(&dir))
    }))
}

pub fn has_archive(app: &AppHandle, copy_id: i64) -> bool {
    let copy = copy(&app.state::<Database>().lock(), copy_id);
    copy.is_ok_and(|copy| archived(app, &copy).is_ok_and(|found| found.is_some()))
}

#[derive(Serialize, Deserialize)]
struct Kept {
    folder: String,
    original: PathBuf,
}

/// Guarda cada caminho numa subpasta numerada e anota de onde veio.
pub(crate) fn keep(paths: &[PathBuf], into: &Path) -> Result<()> {
    let mut index = Vec::new();
    for (n, path) in paths.iter().enumerate() {
        let folder = n.to_string();
        let name = path.file_name().unwrap_or_default();
        copy_tree(path, &into.join(&folder).join(name))?;
        index.push(Kept {
            folder,
            original: path.clone(),
        });
    }
    std::fs::create_dir_all(into)?;
    std::fs::write(
        into.join("index.json"),
        serde_json::json!(index).to_string(),
    )?;
    Ok(())
}

/// Devolve cada item ao lugar. O que já estiver lá é guardado antes. Com `exact`,
/// os arquivos criados depois da cópia saem, para o jogo não carregar um deles.
pub(crate) fn put_back(from: &Path, backup: &Path, exact: bool) -> Result<usize> {
    let json = std::fs::read(from.join("index.json"))
        .map_err(|_| action("não há nada arquivado para este jogo"))?;
    let index: Vec<Kept> = serde_json::from_slice(&json)
        .map_err(|_| action("o arquivo deste jogo está incompleto"))?;
    let existing: Vec<PathBuf> = index
        .iter()
        .filter(|k| k.original.exists())
        .map(|k| k.original.clone())
        .collect();
    if !existing.is_empty() {
        keep(&existing, backup)?;
    }
    for kept in &index {
        let name = kept.original.file_name().unwrap_or_default();
        if exact && kept.original.is_dir() && from.join(&kept.folder).join(name).is_dir() {
            std::fs::remove_dir_all(&kept.original)?;
        }
        copy_tree(&from.join(&kept.folder).join(name), &kept.original)?;
    }
    Ok(index.len())
}

fn mods(base: &Path) -> Vec<String> {
    std::fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().eq_ignore_ascii_case("mods"))
        .flat_map(|e| std::fs::read_dir(e.path()).into_iter().flatten().flatten())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Guarda em `dir` sem gravar por cima do que já havia: o arquivo anterior vai antes
/// para uma pasta nova em `backups`, e volta se guardar o novo falhar.
fn keep_archive(paths: &[PathBuf], dir: &Path, backups: &Path) -> Result<()> {
    let mut old = None;
    if dir.exists() {
        std::fs::create_dir_all(backups)?;
        // O nome não bate com o de `restore` e `bridge`, nem com o de outro no mesmo segundo.
        let at = stamp();
        let mut to = backups.join(format!("{at}-arquivo"));
        let mut n = 1;
        while to.exists() {
            n += 1;
            to = backups.join(format!("{at}-arquivo-{n}"));
        }
        std::fs::rename(dir, &to)?;
        old = Some(to);
    }
    let kept = keep(paths, dir);
    if kept.is_err() {
        // O que ficou pela metade sai; o anterior volta ao lugar.
        let undone = match std::fs::remove_dir_all(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => old.map_or(Ok(()), |old| std::fs::rename(old, dir)),
        };
        if let Err(e) = undone {
            logs::error("devolver o arquivo anterior", &e.to_string());
        }
    }
    kept
}

/// Guarda saves, configurações e a lista de mods, e só então desinstala. Devolve
/// quanto o disco ganhou.
pub async fn archive(app: &AppHandle, copy_id: i64) -> Result<Option<i64>> {
    let _work = crate::update::work()?;
    let db = app.state::<Database>();
    let copy = copy(&db.lock(), copy_id)?;
    let found: Vec<PathBuf> = locations(app, &copy, false)
        .await?
        .iter()
        .flat_map(|pattern| expand(pattern))
        .collect();
    if found.is_empty() {
        return Err(action(
            "Não achei saves deste jogo, e nada foi desinstalado. Se não há o que guardar, use Desinstalar.",
        ));
    }
    let dir = archive_dir(app, &copy)?;
    let backups = app.path().app_data_dir()?.join("backups");
    keep_archive(&found, &dir, &backups)?;
    let mods = mods(&copy.base);
    if !mods.is_empty() {
        std::fs::write(dir.join("mods.txt"), mods.join("\n"))?;
    }
    let freed = install::uninstall(app, copy_id).await?;
    sync::announce(app);
    Ok(freed)
}

pub fn restore(app: &AppHandle, copy_id: i64) -> Result<String> {
    let _work = crate::update::work()?;
    let copy = copy(&app.state::<Database>().lock(), copy_id)?;
    let dir = archive_dir(app, &copy)?;
    let backup = app
        .path()
        .app_data_dir()?
        .join("backups")
        .join(stamp().to_string());
    put_back(&dir, &backup, false)?;
    let mods = std::fs::read_to_string(dir.join("mods.txt")).ok();
    Ok(match mods {
        Some(list) => format!(
            "Saves e configurações de volta. Mods que você tinha: {}",
            list.replace('\n', ", ")
        ),
        None => "Saves e configurações de volta.".into(),
    })
}

/// A pasta de save de uma cópia, quando é uma só.
fn single(patterns: &[String], existing: bool) -> Result<PathBuf> {
    let mut found: Vec<PathBuf> = patterns.iter().flat_map(|p| expand(p)).collect();
    if found.is_empty() && !existing {
        found = patterns
            .iter()
            .filter(|p| !p.contains('*'))
            .map(PathBuf::from)
            .collect();
    }
    found.sort();
    found.dedup();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(action(if existing {
            "não achei save na cópia de origem"
        } else {
            "abra o jogo uma vez na cópia de destino para a pasta de save existir"
        })),
        _ => Err(action(
            "este jogo salva em mais de um lugar e eu não sei qual vai onde",
        )),
    }
}

/// Leva o save de uma cópia para outra, guardando antes o que havia no destino.
pub async fn bridge(app: &AppHandle, from: i64, to: i64) -> Result<String> {
    let _work = crate::update::work()?;
    let db = app.state::<Database>();
    let (from, to) = {
        let conn = db.lock();
        (copy(&conn, from)?, copy(&conn, to)?)
    };
    let source = single(&locations(app, &from, true).await?, true)?;
    let target = single(&locations(app, &to, true).await?, false)?;
    if source == target {
        return Ok("As duas cópias já usam o mesmo save.".into());
    }
    let mut message = format!("Save copiado da {} para a {}.", from.store, to.store);
    if target.exists() {
        let backup = app
            .path()
            .app_data_dir()?
            .join("backups")
            .join(stamp().to_string());
        keep(std::slice::from_ref(&target), &backup)?;
        message = format!("{message} O save anterior está em {}.", backup.display());
    }
    copy_tree(&source, &target)?;
    Ok(format!(
        "{message} Abra o jogo para conferir: lojas diferentes podem usar formatos diferentes."
    ))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeTest {
    title: String,
    from: String,
    to: String,
    works: bool,
}

/// A pessoa abriu o jogo e diz se o save levado funcionou.
pub fn mark_bridge(conn: &Connection, from: i64, to: i64, works: bool) -> Result<()> {
    conn.execute(
        "INSERT INTO bridge_tests (title, from_store, to_store, works)
         SELECT gr.title, a.store, b.store, ?3
           FROM copies a JOIN games g ON g.id = a.game_id
                JOIN game_groups gr ON gr.id = g.group_id, copies b
          WHERE a.id = ?1 AND b.id = ?2
         ON CONFLICT (title, from_store, to_store) DO UPDATE SET works = excluded.works",
        (from, to, works),
    )?;
    Ok(())
}

pub fn bridge_tests(conn: &Connection) -> Result<Vec<BridgeTest>> {
    let mut stmt =
        conn.prepare("SELECT title, from_store, to_store, works FROM bridge_tests ORDER BY title")?;
    let rows = stmt.query_map([], |row| {
        Ok(BridgeTest {
            title: row.get(0)?,
            from: row.get(1)?,
            to: row.get(2)?,
            works: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Disk {
    pub copy_id: i64,
    /// Id do grupo na biblioteca.
    pub game: i64,
    pub title: String,
    pub store: Store,
    pub path: String,
    pub size_bytes: i64,
    pub last_played: Option<String>,
    /// Quando foi instalado, se a Arcádia viu.
    pub installed_at: Option<String>,
    /// Sem uso há meses, contando da última partida ou da instalação.
    pub idle: bool,
}

pub(crate) fn size_of(dir: &Path) -> i64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(m) if m.is_dir() => size_of(&entry.path()),
            Ok(m) => m.len() as i64,
            Err(_) => 0,
        })
        .sum()
}

/// Uma cópia instalada, como está no banco.
pub(crate) struct Installed {
    pub copy_id: i64,
    pub title: String,
    pub store: Store,
    pub store_id: String,
    pub path: String,
    pub size_bytes: Option<i64>,
    pub last_played: Option<String>,
    pub installed_at: Option<String>,
    pub idle: bool,
    /// O que veio por último, a partida ou a instalação: é daí que se conta o tempo parado.
    pub used_at: Option<String>,
    /// Id do grupo na biblioteca.
    pub game: i64,
}

pub(crate) fn installed(conn: &Connection) -> Result<Vec<Installed>> {
    let mut stmt = conn.prepare(
        // Só a Steam informa a última vez. As datas são todas `AAAA-MM-DD HH:MM:SS` em
        // UTC, que se comparam como texto.
        "SELECT c.id, g.title, c.store, c.install_path, c.size_bytes, last, c.installed_at,
                used < datetime('now', ?1), coalesce(g.group_id, 0), used, c.store_game_id
           -- `max(a, b)` é vazio quando um dos dois é: cada lado cobre a falta do outro.
           FROM (SELECT c.*, max(coalesce(c.last, c.installed_at),
                                 coalesce(c.installed_at, c.last)) AS used
                   FROM (SELECT c.*, (SELECT max(at) FROM (
                                SELECT c.last_played_at AS at UNION ALL
                                SELECT max(started_at) FROM play_sessions p WHERE p.copy_id = c.id)
                            ) AS last FROM copies c) c) c
           JOIN games g ON g.id = c.game_id
          WHERE c.installed AND c.install_path IS NOT NULL",
    )?;
    let rows = stmt.query_map([format!("-{IDLE_DAYS} days")], |row| {
        Ok((
            row.get::<_, String>(2)?,
            Installed {
                copy_id: row.get(0)?,
                title: row.get(1)?,
                store: Store::Steam,
                path: row.get(3)?,
                size_bytes: row.get(4)?,
                last_played: row.get(5)?,
                installed_at: row.get(6)?,
                // Sem nenhuma data não dá para dizer que está parado.
                idle: row.get::<_, Option<bool>>(7)?.unwrap_or(false),
                game: row.get(8)?,
                used_at: row.get(9)?,
                store_id: row.get(10)?,
            },
        ))
    })?;
    let mut list = Vec::new();
    for row in rows {
        let (store, mut item) = row?;
        if let Some(store) = Store::parse(&store) {
            item.store = store;
            list.push(item);
        }
    }
    Ok(list)
}

/// O tamanho já sabido ou, na falta dele, o da pasta.
pub(crate) fn measured(db: &Database, item: &Installed) -> Result<i64> {
    match item.size_bytes {
        Some(size) if size > 0 => Ok(size),
        // Medido uma vez; a próxima sincronização pode trazer o número da loja.
        _ => {
            let size = size_of(Path::new(&item.path));
            db.lock().execute(
                "UPDATE copies SET size_bytes = ?2 WHERE id = ?1",
                (item.copy_id, size),
            )?;
            Ok(size)
        }
    }
}

/// Jogos instalados, do maior para o menor.
pub fn disk(app: &AppHandle) -> Result<Vec<Disk>> {
    let db = app.state::<Database>();
    let rows = installed(&db.lock())?;
    let mut list = Vec::new();
    for item in rows {
        let size_bytes = measured(&db, &item)?;
        list.push(Disk {
            copy_id: item.copy_id,
            game: item.game,
            title: item.title,
            store: item.store,
            path: item.path,
            size_bytes,
            last_played: item.last_played,
            installed_at: item.installed_at,
            idle: item.idle,
        });
    }
    list.sort_by_key(|d| std::cmp::Reverse(d.size_bytes));
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "Outro:\n  files: {}\nPortal 2:\n  files:\n    \"<base>/save\":\n      tags:\n        - save\n      when:\n        - store: steam\n    \"<base>/cfg\":\n      tags:\n        - config\n    \"<xdgData>/x\":\n      tags:\n        - save\n      when:\n        - os: linux\n  steam:\n    id: 620\n\"Zed: Zero\":\n  files: {}\n";

    #[test]
    fn finds_the_game_and_filters_by_store() {
        let block = find(MANIFEST, Store::Steam, "620", "outro nome").unwrap();
        assert!(block.starts_with("Portal 2:"));
        assert!(find(MANIFEST, Store::Epic, "x", "portal 2").is_some());
        assert!(find(MANIFEST, Store::Epic, "x", "Zed Zero").is_some());
        assert!(find(MANIFEST, Store::Epic, "x", "Nada").is_none());
        assert_eq!(
            patterns(block, Store::Steam, true).unwrap(),
            ["<base>/save"]
        );
        assert_eq!(patterns(block, Store::Steam, false).unwrap().len(), 2);
        assert!(patterns(block, Store::Gog, true).unwrap().is_empty());
    }

    #[test]
    fn expands_wildcards_and_restores_with_backup() {
        assert!(matches("save*.dat", "Save01.DAT"));
        assert!(!matches("save*.dat", "save.txt"));
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("jogo/123/save");
        std::fs::create_dir_all(&save).unwrap();
        std::fs::write(save.join("a.sav"), "antigo").unwrap();
        let pattern = format!("{}/jogo/*/save", dir.path().display()).replace('\\', "/");
        assert_eq!(expand(&pattern), std::slice::from_ref(&save));

        let (archive, backup) = (dir.path().join("arq"), dir.path().join("bkp"));
        keep(std::slice::from_ref(&save), &archive).unwrap();
        std::fs::write(save.join("a.sav"), "novo").unwrap();
        assert_eq!(put_back(&archive, &backup, false).unwrap(), 1);
        assert_eq!(
            std::fs::read_to_string(save.join("a.sav")).unwrap(),
            "antigo"
        );
        assert_eq!(
            std::fs::read_to_string(backup.join("0/save/a.sav")).unwrap(),
            "novo"
        );
        assert_eq!(file_name("A: B?"), "A  B");
    }

    #[test]
    fn archiving_again_keeps_the_previous_archive() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("save.dat");
        let (archive, backups) = (dir.path().join("arquivo"), dir.path().join("backups"));
        let read = |from: &Path| std::fs::read_to_string(from.join("0/save.dat")).unwrap();
        for text in ["um", "dois", "tres"] {
            std::fs::write(&save, text).unwrap();
            keep_archive(std::slice::from_ref(&save), &archive, &backups).unwrap();
        }
        assert_eq!(read(&archive), "tres");
        // Os dois anteriores, mesmo arquivados no mesmo segundo.
        let mut old: Vec<String> = std::fs::read_dir(&backups)
            .unwrap()
            .map(|entry| read(&entry.unwrap().path()))
            .collect();
        old.sort();
        assert_eq!(old, ["dois", "um"]);
    }

    #[test]
    fn a_failed_archive_leaves_the_previous_one() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("save.dat");
        let (archive, backups) = (dir.path().join("arquivo"), dir.path().join("backups"));
        std::fs::write(&save, "antigo").unwrap();
        keep_archive(std::slice::from_ref(&save), &archive, &backups).unwrap();
        std::fs::write(&save, "novo").unwrap();
        let paths = [save, dir.path().join("sumiu.dat")];
        assert!(keep_archive(&paths, &archive, &backups).is_err());
        let kept = std::fs::read_to_string(archive.join("0/save.dat")).unwrap();
        assert_eq!(kept, "antigo");
        assert_eq!(std::fs::read_dir(&backups).unwrap().count(), 0);
    }
}
