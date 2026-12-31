//! Jogos da conta que já estão nas pastas da Arcádia e ela não conhece. Procurar só
//! lê o disco deste computador: nada usa rede ou CLI, e nada muda sem a pessoa pedir.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::error::{Error, Result};
use crate::library::Store;
use crate::tools::Tool;
use crate::{demo, install, installs, logs, play, settings, sizes, sync};

/// As lojas em que a Arcádia instala.
const STORES: [Store; 3] = [Store::Gog, Store::Epic, Store::Amazon];

/// Uma adoção por vez.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub copy_id: i64,
    pub title: String,
    pub store: Store,
    pub path: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Used {
    pub path: String,
    /// A verificação dos arquivos entrou na fila.
    pub verifying: bool,
}

struct Candidate {
    copy_id: i64,
    store: Store,
    id: String,
    title: String,
    /// Pode ser oferecida. As outras só contam para saber se há ambiguidade.
    offerable: bool,
}

/// O que o banco sabe e importa para a procura.
struct Known {
    candidates: Vec<Candidate>,
    /// Pastas de jogos instalados e de downloads.
    used: Vec<String>,
    ignored: HashSet<(i64, String)>,
}

/// Um caminho para comparar: sem diferenciar maiúsculas nem o tipo de barra.
fn key(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// Todas as cópias das lojas conectadas: a de uma desconectada não existe mais.
fn known(conn: &Connection) -> Result<Known> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.store, c.store_game_id, g.title,
                NOT c.installed AND NOT EXISTS (
                    SELECT 1 FROM downloads d WHERE d.copy_id = c.id
                       AND d.state IN ('queued', 'running', 'paused', 'failed'))
           FROM copies c JOIN accounts a ON a.id = c.account_id JOIN games g ON g.id = c.game_id
          WHERE c.store IN ('gog', 'epic', 'amazon')",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, bool>(4)?,
        ))
    })?;
    let mut candidates = Vec::new();
    for row in rows {
        let (copy_id, store, id, title, offerable) = row?;
        if let Some(store) = Store::parse(&store) {
            candidates.push(Candidate {
                copy_id,
                store,
                id,
                title,
                offerable,
            });
        }
    }
    let used = conn
        .prepare(
            "SELECT install_path FROM copies WHERE installed AND install_path IS NOT NULL
             UNION SELECT created_dir FROM downloads WHERE created_dir IS NOT NULL",
        )?
        .query_map([], |row| row.get::<_, String>(0))?
        .map(|path| path.map(|path| key(&path)))
        .collect::<rusqlite::Result<_>>()?;
    let ignored = settings::ignored_found(conn)?.into_iter().collect();
    Ok(Known {
        candidates,
        used,
        ignored,
    })
}

/// Um id da loja que vira nome de arquivo não pode sair da pasta.
fn file_name(id: &str) -> bool {
    !id.is_empty() && !id.contains(['/', '\\', ':']) && id != "." && id != ".."
}

/// As filhas diretas. Um atalho (symlink ou junction) não é uma pasta aqui.
fn children(dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
}

/// O nome de pasta que a Epic usa para o jogo, pelo que o Legendary guardou.
fn epic_folder(metadata: &Path, id: &str) -> Option<String> {
    if !file_name(id) {
        return None;
    }
    let json = std::fs::read(metadata.join(format!("{id}.json"))).ok()?;
    let json: serde_json::Value = serde_json::from_slice(&json).ok()?;
    json["metadata"]["customAttributes"]["FolderName"]["value"]
        .as_str()
        .filter(|name| !name.is_empty())
        .map(str::to_lowercase)
}

/// O programa principal do jogo da GOG existe, e dentro da pasta dele.
fn gog_playable(folder: &Path, id: &str) -> bool {
    let Ok((program, ..)) = play::gog_task(folder, id) else {
        return false;
    };
    match (program.canonicalize(), folder.canonicalize()) {
        (Ok(program), Ok(folder)) => program.is_file() && program.starts_with(folder),
        _ => false,
    }
}

/// `folders` são as pastas de jogos de cada loja; `metadata`, a do Legendary.
fn detect(known: &Known, folders: &[(Store, PathBuf)], metadata: &Path) -> Vec<Found> {
    let epic: HashMap<i64, String> = known
        .candidates
        .iter()
        .filter(|copy| copy.store == Store::Epic)
        .filter_map(|copy| Some((copy.copy_id, epic_folder(metadata, &copy.id)?)))
        .collect();
    let mut seen = HashSet::new();
    let mut matches = Vec::new();
    for (store, base) in folders {
        if !seen.insert((store.as_str(), key(&base.to_string_lossy()))) {
            continue;
        }
        for folder in children(base) {
            let path = folder.display().to_string();
            let here = key(&path);
            let inside = format!("{here}/");
            if known
                .used
                .iter()
                .any(|used| *used == here || used.starts_with(&inside))
            {
                continue;
            }
            let Some(name) = folder.file_name().map(|name| name.to_string_lossy()) else {
                continue;
            };
            for copy in known.candidates.iter().filter(|copy| copy.store == *store) {
                let same = match copy.store {
                    Store::Gog => file_name(&copy.id) && install::is_gog_game(&folder, &copy.id),
                    Store::Epic => epic.get(&copy.copy_id) == Some(&name.to_lowercase()),
                    Store::Amazon => {
                        let title = install::plain(&copy.title);
                        !title.is_empty() && install::plain(&name) == title
                    }
                    _ => false,
                };
                if same {
                    matches.push((copy, folder.clone(), path.clone()));
                }
            }
        }
    }
    // Com duas cópias para a mesma pasta, ou o contrário, não dá para escolher.
    let mut per_copy: HashMap<i64, usize> = HashMap::new();
    let mut per_folder: HashMap<String, usize> = HashMap::new();
    for (copy, _, path) in &matches {
        *per_copy.entry(copy.copy_id).or_default() += 1;
        *per_folder.entry(key(path)).or_default() += 1;
    }
    let mut found: Vec<Found> = matches
        .into_iter()
        .filter(|(copy, folder, path)| {
            copy.offerable
                && per_copy.get(&copy.copy_id) == Some(&1)
                && per_folder.get(&key(path)) == Some(&1)
                && !known.ignored.contains(&(copy.copy_id, path.clone()))
                && (copy.store != Store::Gog || gog_playable(folder, &copy.id))
        })
        .map(|(copy, _, path)| Found {
            copy_id: copy.copy_id,
            title: copy.title.clone(),
            store: copy.store,
            path,
        })
        .collect();
    found.sort_by(|a, b| a.title.cmp(&b.title));
    found
}

pub fn list(app: &AppHandle) -> Result<Vec<Found>> {
    let db = app.state::<Database>();
    if demo::requested() {
        return demo::found(&db.lock());
    }
    let drives = install::drives();
    let mut folders = Vec::new();
    for store in STORES {
        folders.push((store, install::folder(app, store)?));
        for drive in &drives {
            folders.push((store, sizes::folder_on(&drive.path, store).into()));
        }
    }
    let metadata = Tool::Legendary.config_dir(app)?.join("metadata");
    // O banco fica livre enquanto o disco é lido.
    let known = known(&db.lock())?;
    Ok(detect(&known, &folders, &metadata))
}

/// A pasta é procurada de novo aqui: nenhum caminho vem da tela.
fn find(app: &AppHandle, copy: i64) -> Result<Found> {
    list(app)?
        .into_iter()
        .find(|found| found.copy_id == copy)
        .ok_or_else(|| Error::Action("a pasta deste jogo não está mais disponível".into()))
}

pub async fn adopt(app: &AppHandle, copy: i64) -> Result<Used> {
    let _turn = TURN.lock().await;
    let found = find(app, copy)?;
    if demo::requested() {
        // Só o banco do exemplo muda.
        let db = app.state::<Database>();
        let conn = db.lock();
        let id: String = conn.query_row(
            "SELECT store_game_id FROM copies WHERE id = ?1",
            [copy],
            |row| row.get(0),
        )?;
        installs::set(&conn, found.store, &id, Some(&found.path))?;
        drop(conn);
        sync::announce(app);
        return Ok(Used {
            path: found.path,
            verifying: false,
        });
    }
    let verify = install::adopt_folder(app, copy, Path::new(&found.path)).await?;
    // O jogo já foi adotado: sem a verificação na fila, a adoção continua valendo.
    let verifying = verify && {
        // Antes de pôr na fila, que acorda quem a executa.
        install::hold(copy);
        install::enqueue(app, copy, install::Action::Verify, None)
            .inspect_err(|e| {
                install::unhold(copy);
                logs::game_error(app, "verificar jogo adotado", copy, &e.to_string());
            })
            .is_ok()
    };
    Ok(Used {
        path: found.path,
        verifying,
    })
}

pub fn ignore(app: &AppHandle, copy: i64) -> Result<()> {
    let found = find(app, copy)?;
    settings::ignore_found(&app.state::<Database>().lock(), copy, &found.path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library;

    struct Setup {
        dir: tempfile::TempDir,
        db: Database,
    }

    impl Setup {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let db = Database::open(&dir.path().join("t.db")).unwrap();
            for (account, store) in [(1, "gog"), (2, "epic"), (3, "amazon")] {
                db.lock()
                    .execute(
                        "INSERT INTO accounts (id, store, external_id) VALUES (?1, ?2, 'x')",
                        (account, store),
                    )
                    .unwrap();
            }
            std::fs::create_dir(dir.path().join("metadata")).unwrap();
            Self { dir, db }
        }

        fn copy(&self, copy: i64, store: Store, id: &str, title: &str) {
            let conn = self.db.lock();
            conn.execute(
                "INSERT INTO games (id, title, title_normalized) VALUES (?1, ?2, ?2)",
                (copy, title),
            )
            .unwrap();
            conn.execute(
                "INSERT INTO copies (id, game_id, account_id, store, store_game_id)
                 SELECT ?1, ?1, id, store, ?3 FROM accounts WHERE store = ?2",
                (copy, store.as_str(), id),
            )
            .unwrap();
        }

        fn base(&self, store: Store) -> PathBuf {
            self.dir.path().join(store.as_str())
        }

        fn folder(&self, store: Store, name: &str) -> PathBuf {
            let folder = self.base(store).join(name);
            std::fs::create_dir_all(&folder).unwrap();
            folder
        }

        fn gog(&self, name: &str, id: &str) -> PathBuf {
            let folder = self.folder(Store::Gog, name);
            std::fs::write(folder.join("jogo.exe"), "").unwrap();
            info(&folder, id, "jogo.exe");
            folder
        }

        fn epic(&self, id: &str, folder: &str) {
            let json = serde_json::json!(
                {"metadata": {"customAttributes": {"FolderName": {"value": folder}}}}
            );
            let file = self.dir.path().join(format!("metadata/{id}.json"));
            std::fs::write(file, json.to_string()).unwrap();
        }

        fn run(&self, sql: &str) {
            self.db.lock().execute_batch(sql).unwrap();
        }

        /// As cópias oferecidas, em ordem.
        fn offered(&self) -> Vec<i64> {
            // Repetida, a pasta conta uma vez só.
            let folders: Vec<_> = STORES
                .into_iter()
                .chain(STORES)
                .map(|store| (store, self.base(store)))
                .collect();
            let known = known(&self.db.lock()).unwrap();
            let mut ids: Vec<i64> = detect(&known, &folders, &self.dir.path().join("metadata"))
                .iter()
                .map(|found| found.copy_id)
                .collect();
            ids.sort();
            ids
        }
    }

    fn info(folder: &Path, id: &str, program: &str) {
        let json = serde_json::json!({"playTasks": [{"isPrimary": true, "path": program}]});
        std::fs::write(folder.join(format!("goggame-{id}.info")), json.to_string()).unwrap();
    }

    /// Um jogo de cada loja, pronto para ser oferecido.
    fn three_games() -> Setup {
        let setup = Setup::new();
        setup.copy(1, Store::Gog, "7", "Um");
        setup.copy(2, Store::Epic, "abc", "Dois");
        setup.copy(3, Store::Amazon, "amz", "Três™: O Jogo");
        setup.gog("qualquer", "7");
        setup.epic("abc", "PastaDois");
        setup.folder(Store::Epic, "pastadois");
        setup.folder(Store::Amazon, "tres o jogo");
        setup
    }

    #[test]
    fn finds_a_game_of_each_store() {
        assert_eq!(three_games().offered(), [1, 2, 3]);
    }

    #[test]
    fn epic_is_not_matched_by_title_or_bad_json() {
        let setup = Setup::new();
        setup.copy(1, Store::Epic, "semjson", "Um");
        setup.copy(2, Store::Epic, "ruim", "Dois");
        setup.folder(Store::Epic, "Um");
        setup.folder(Store::Epic, "Dois");
        std::fs::write(setup.dir.path().join("metadata/ruim.json"), "{").unwrap();
        assert!(setup.offered().is_empty());
    }

    #[test]
    fn an_empty_amazon_title_matches_nothing() {
        let setup = Setup::new();
        setup.copy(1, Store::Amazon, "a", "™");
        setup.folder(Store::Amazon, "---");
        assert!(setup.offered().is_empty());
    }

    #[test]
    fn gog_needs_the_program_inside_the_folder() {
        let setup = Setup::new();
        setup.copy(1, Store::Gog, "1", "Sem programa");
        setup.copy(2, Store::Gog, "2", "Fora");
        info(&setup.folder(Store::Gog, "a"), "1", "falta.exe");
        std::fs::write(setup.base(Store::Gog).join("fora.exe"), "").unwrap();
        info(&setup.folder(Store::Gog, "b"), "2", "..\\fora.exe");
        assert!(setup.offered().is_empty());
    }

    #[test]
    fn ambiguous_matches_are_not_offered() {
        let setup = Setup::new();
        // Duas pastas para a mesma cópia.
        setup.copy(1, Store::Gog, "7", "Um");
        setup.gog("a", "7");
        setup.gog("b", "7");
        // Duas cópias para a mesma pasta.
        setup.copy(2, Store::Amazon, "x", "Dois");
        setup.copy(3, Store::Amazon, "y", "Dois®");
        setup.folder(Store::Amazon, "Dois");
        assert!(setup.offered().is_empty());
    }

    #[test]
    fn ignored_pairs_stay_out() {
        let setup = three_games();
        let path = setup.base(Store::Amazon).join("tres o jogo");
        let path = path.display().to_string();
        settings::ignore_found(&setup.db.lock(), 3, &path).unwrap();
        settings::ignore_found(&setup.db.lock(), 2, "outra pasta").unwrap();
        assert_eq!(setup.offered(), [1, 2]);
    }

    #[test]
    fn installed_and_pending_copies_stay_out() {
        let setup = three_games();
        setup.run("UPDATE copies SET installed = 1, install_path = '/outro' WHERE id = 1");
        setup.run("INSERT INTO downloads (copy_id, target_dir, state) VALUES (2, '', 'failed')");
        setup.run("INSERT INTO downloads (copy_id, target_dir, state) VALUES (3, '', 'paused')");
        assert!(setup.offered().is_empty());
        for state in ["queued", "running"] {
            setup.run(&format!(
                "UPDATE downloads SET state = '{state}' WHERE copy_id = 2"
            ));
            assert!(setup.offered().is_empty());
        }
        setup.run("UPDATE downloads SET state = 'cancelled'");
        assert_eq!(setup.offered(), [2, 3]);
    }

    #[test]
    fn a_copy_that_cannot_be_offered_still_makes_it_ambiguous() {
        for blocked in [
            "INSERT INTO downloads (copy_id, target_dir, state) VALUES (2, '', 'queued')",
            "UPDATE copies SET installed = 1, install_path = '/outro' WHERE id = 2",
        ] {
            let setup = Setup::new();
            setup.copy(1, Store::Amazon, "x", "Dois");
            setup.copy(2, Store::Amazon, "y", "Dois®");
            setup.folder(Store::Amazon, "Dois");
            setup.run(blocked);
            assert!(setup.offered().is_empty());
        }
    }

    #[test]
    fn folders_of_other_copies_stay_out() {
        let setup = three_games();
        setup.copy(4, Store::Gog, "9", "Quatro");
        let used = setup.base(Store::Amazon).join("tres o jogo/jogo.exe");
        setup
            .db
            .lock()
            .execute(
                "UPDATE copies SET installed = 1, install_path = ?1 WHERE id = 4",
                [used.display().to_string().to_uppercase()],
            )
            .unwrap();
        let created = setup.base(Store::Epic).join("pastadois");
        setup
            .db
            .lock()
            .execute(
                "INSERT INTO downloads (copy_id, target_dir, state, created_dir)
                 VALUES (4, '', 'done', ?1)",
                [created.display().to_string()],
            )
            .unwrap();
        assert_eq!(setup.offered(), [1]);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let setup = Setup::new();
        setup.copy(1, Store::Amazon, "a", "Jogo");
        let real = setup.dir.path().join("Jogo");
        std::fs::create_dir(&real).unwrap();
        std::fs::create_dir(setup.base(Store::Amazon)).unwrap();
        std::os::unix::fs::symlink(&real, setup.base(Store::Amazon).join("Jogo")).unwrap();
        assert!(setup.offered().is_empty());
    }

    #[test]
    fn a_disconnected_store_offers_nothing() {
        let setup = three_games();
        library::remove_account(&mut setup.db.lock(), Store::Epic).unwrap();
        assert_eq!(setup.offered(), [1, 3]);
    }
}
