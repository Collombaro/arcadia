//! A Steam baixa pelo programa dela. Aqui a Arcádia lê os arquivos que ela deixa no
//! disco, para mostrar o andamento e saber quando o jogo ficou pronto.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension};
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::error::Result;
use crate::library::{self, Store};
use crate::stores::steam::{self, Manifest};
use crate::stores::{ListState, Reading};
use crate::{install, installs, logs, sync};

const BUSY: Duration = Duration::from_secs(2);
const IDLE: Duration = Duration::from_secs(10);
/// Acima disto a pasta não diz mais nada: a Steam pode ter reservado o espaço todo.
const FULL: f64 = 0.98;

pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last_error = String::new();
        loop {
            let handle = app.clone();
            let result = tauri::async_runtime::spawn_blocking(move || check(&handle)).await;
            let busy = match result.map_err(Into::into).and_then(|busy| busy) {
                Ok(busy) => busy,
                Err(e) => {
                    // O mesmo erro a cada volta encheria o registro.
                    let error = e.to_string();
                    if error != last_error {
                        logs::error("downloads da Steam", &error);
                        last_error = error;
                    }
                    false
                }
            };
            tokio::time::sleep(if busy { BUSY } else { IDLE }).await;
        }
    });
}

/// Diz se há algum download em andamento.
fn check(app: &AppHandle) -> Result<bool> {
    let Some(root) = steam::root() else {
        return Ok(false);
    };
    let db = app.state::<Database>();
    if library::account(&db.lock(), Store::Steam)?.is_none() {
        return Ok(false);
    }
    let (games, state) = steam::scan(&root);
    let progress: Vec<f64> = games.iter().map(progress).collect();
    let conn = db.lock();
    let changed = follow(&conn, &games, &progress)?;
    let library = mark_installed(&conn, games, state)?;
    let busy = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM downloads d JOIN copies c ON c.id = d.copy_id
                         WHERE c.store = 'steam' AND d.state IN ('queued', 'running'))",
        [],
        |row| row.get(0),
    )?;
    drop(conn);
    if changed {
        install::announce(app);
    }
    if library {
        sync::announce(app);
    }
    Ok(busy)
}

/// Marca o que está instalado; com a lista ruim, preserva o que já estava. A situação
/// da lista fica para quem a registra: a sincronização e a volta à janela.
fn mark_installed(conn: &Connection, games: Vec<Manifest>, state: ListState) -> Result<bool> {
    let reading = Reading {
        games: steam::installed(games),
        state,
    };
    let (installed, _) = installs::reconcile(conn, Store::Steam, reading)?;
    library::update_installed(conn, Store::Steam, &installed)
}

fn folder_size(path: &Path) -> u64 {
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(data) if data.is_dir() => folder_size(&entry.path()),
            Ok(data) => data.len(),
            Err(_) => 0,
        })
        .sum()
}

/// De 0 a 1; 0 quando não dá para saber. A Steam só anota quanto baixou ao começar e
/// ao parar, e no meio do caminho o que cresce é a pasta.
fn progress(game: &Manifest) -> f64 {
    if !game.is_downloading() {
        return 0.0;
    }
    let part = |done: u64, total: u64| match total {
        0 => 0.0,
        total => (done as f64 / total as f64).clamp(0.0, 1.0),
    };
    let noted = part(game.downloaded, game.to_download);
    let folder = part(folder_size(&game.downloading), game.to_stage);
    if folder < FULL {
        noted.max(folder)
    } else {
        noted
    }
}

/// Leva o estado dos arquivos da Steam para a lista de downloads. Diz se mudou.
fn follow(conn: &Connection, games: &[Manifest], progress: &[f64]) -> Result<bool> {
    let mut changed = 0;
    let mut active = HashSet::new();
    for (game, progress) in games.iter().zip(progress) {
        let copy: Option<i64> = conn
            .prepare_cached("SELECT id FROM copies WHERE store = 'steam' AND store_game_id = ?1")?
            .query_row([&game.id], |row| row.get(0))
            .optional()?;
        let Some(copy) = copy else {
            continue;
        };
        let open: Option<i64> = conn
            .prepare_cached(
                "SELECT id FROM downloads
                  WHERE copy_id = ?1 AND state IN ('queued', 'running', 'paused')",
            )?
            .query_row([copy], |row| row.get(0))
            .optional()?;
        if !game.is_downloading() && !game.is_paused() {
            // Pedida e ainda não começada: a Steam pode estar esperando a vez.
            if game.is_installed() {
                changed += conn.execute(
                    "UPDATE downloads SET state = 'done', progress = 1 WHERE id = ?1",
                    [open],
                )?;
            } else {
                active.insert(copy);
            }
            continue;
        }
        active.insert(copy);
        let state = if game.is_paused() {
            "paused"
        } else {
            "running"
        };
        changed += match open {
            Some(id) => conn.execute(
                "UPDATE downloads SET state = ?2, progress = ?3, target_dir = ?4
                  WHERE id = ?1 AND (state <> ?2 OR abs(progress - ?3) >= 0.005)",
                (id, state, progress, &game.installed.path),
            )?,
            None => conn.execute(
                "INSERT INTO downloads (copy_id, target_dir, action, state, progress)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (
                    copy,
                    &game.installed.path,
                    if game.is_installed() {
                        "update"
                    } else {
                        "install"
                    },
                    state,
                    progress,
                ),
            )?,
        };
    }
    // Sumiu da Steam, ou a pessoa não confirmou a instalação na janela dela.
    let gone: Vec<(i64, i64)> = conn
        .prepare_cached(
            "SELECT d.id, d.copy_id FROM downloads d JOIN copies c ON c.id = d.copy_id
              WHERE c.store = 'steam'
                AND (d.state IN ('running', 'paused')
                     OR (d.state = 'queued' AND d.created_at < datetime('now', '-10 minutes')))",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, copy) in gone {
        if !active.contains(&copy) {
            changed += conn.execute("DELETE FROM downloads WHERE id = ?1", [id])?;
        }
    }
    Ok(changed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Imported, Installed, InstalledMap};

    fn manifest(flags: u32) -> Manifest {
        Manifest {
            id: "10".into(),
            flags,
            installed: Installed {
                path: "D:\\Jogo".into(),
                ..Installed::default()
            },
            downloading: "nao-existe".into(),
            downloaded: 0,
            to_download: 100,
            to_stage: 200,
        }
    }

    #[test]
    fn follows_a_steam_download_until_it_is_ready() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = &mut *db.lock();
        library::save_account(conn, Store::Steam, "a", None).unwrap();
        let account = library::account(conn, Store::Steam).unwrap().unwrap();
        let game = Imported {
            store_game_id: "10".into(),
            title: "Balatro".into(),
            ..Imported::default()
        };
        let none = InstalledMap::new();
        library::import(conn, Store::Steam, account.id, &[game], &none).unwrap();
        let shown = |conn: &Connection| -> Vec<(String, String, f64)> {
            install::list(conn)
                .unwrap()
                .into_iter()
                .map(|d| (d.action, d.state, d.progress))
                .collect()
        };
        let row = |state: &str, progress| vec![("install".to_owned(), state.to_owned(), progress)];

        // Pedido pela Arcádia; a Steam ainda não começou.
        install::wait_for_steam(conn, 1).unwrap();
        install::wait_for_steam(conn, 1).unwrap();
        assert!(!follow(conn, &[], &[]).unwrap());
        assert_eq!(shown(conn), row("queued", 0.0));

        assert!(follow(conn, &[manifest(1026)], &[0.25]).unwrap());
        assert_eq!(shown(conn), row("running", 0.25));
        assert!(!follow(conn, &[manifest(1026)], &[0.251]).unwrap());
        assert!(follow(conn, &[manifest(514)], &[0.3]).unwrap());
        assert_eq!(shown(conn), row("paused", 0.3));

        let ready = manifest(4);
        let installed = InstalledMap::from([("10".to_owned(), ready.installed.clone())]);
        assert!(follow(conn, &[ready], &[0.0]).unwrap());
        assert!(library::update_installed(conn, Store::Steam, &installed).unwrap());
        assert_eq!(shown(conn), row("done", 1.0));
        assert!(!library::update_installed(conn, Store::Steam, &installed).unwrap());
        let game = library::game(conn, 1, None).unwrap().unwrap();
        assert!(game.copies[0].installed);

        // Uma atualização que começou sozinha aparece, e some se for desinstalado.
        assert!(follow(conn, &[manifest(1030)], &[0.5]).unwrap());
        assert_eq!(shown(conn)[0].0, "update");
        assert!(follow(conn, &[], &[]).unwrap());
        assert!(shown(conn).iter().all(|(action, _, _)| action != "update"));
        // Pedido que a pessoa não confirmou na Steam.
        install::wait_for_steam(conn, 1).unwrap();
        conn.execute(
            "UPDATE downloads SET created_at = datetime('now', '-1 hour') WHERE state = 'queued'",
            [],
        )
        .unwrap();
        assert!(follow(conn, &[], &[]).unwrap());
    }

    #[test]
    fn a_bad_steam_list_keeps_what_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = &mut *db.lock();
        library::save_account(conn, Store::Steam, "a", None).unwrap();
        let account = library::account(conn, Store::Steam).unwrap().unwrap();
        let game = Imported {
            store_game_id: "10".into(),
            title: "Balatro".into(),
            ..Imported::default()
        };
        let here = InstalledMap::from([(
            "10".to_owned(),
            Installed {
                path: dir.path().display().to_string(),
                ..Installed::default()
            },
        )]);
        library::import(conn, Store::Steam, account.id, &[game], &here).unwrap();
        let apps = dir.path().join("steamapps");
        std::fs::create_dir(&apps).unwrap();
        let mark = |conn: &Connection| {
            let (games, state) = steam::scan(dir.path());
            mark_installed(conn, games, state).unwrap()
        };

        // Sem o libraryfolders.vdf, e depois com um manifesto ilegível.
        assert!(!mark(conn));
        std::fs::write(apps.join("appmanifest_10.acf"), "lixo").unwrap();
        assert!(!mark(conn));
        // Com a lista boa e sem o jogo, desmarca como sempre.
        std::fs::remove_file(apps.join("appmanifest_10.acf")).unwrap();
        std::fs::write(apps.join("libraryfolders.vdf"), "\"libraryfolders\" { }").unwrap();
        assert!(mark(conn));
    }

    #[test]
    fn measures_the_folder_while_steam_downloads() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("dentro")).unwrap();
        std::fs::write(dir.path().join("dentro/a"), [0; 50]).unwrap();
        let mut game = manifest(1026);
        assert_eq!(progress(&game), 0.0);
        game.downloading = dir.path().to_owned();
        assert_eq!(progress(&game), 0.25);
        // Espaço reservado de uma vez não é download pronto.
        std::fs::write(dir.path().join("b"), [0; 150]).unwrap();
        assert_eq!(progress(&game), 0.0);
        game.flags = 4;
        assert_eq!(progress(&game), 0.0);
    }
}
