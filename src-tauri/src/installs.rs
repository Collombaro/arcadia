//! Registro do que a Arcádia instalou.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};
use tauri::{AppHandle, Manager, WebviewWindow, WindowEvent};

use crate::db::Database;
use crate::error::Result;
use crate::library::{self, Installed, InstalledMap, Store};
use crate::stores::{ListState, Reading};
use crate::sync::SyncState;
use crate::{logs, stores, sync};

pub fn path(conn: &Connection, store: Store, id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT path FROM installs WHERE store = ?1 AND store_game_id = ?2",
            (store.as_str(), id),
            |row| row.get(0),
        )
        .optional()?)
}

/// Marca como instalado (ou não) nas cópias e no registro.
pub fn set(conn: &Connection, store: Store, id: &str, at: Option<&str>) -> Result<()> {
    match at {
        Some(path) => conn.execute(
            "INSERT INTO installs (store, store_game_id, path) VALUES (?1, ?2, ?3)
             ON CONFLICT (store, store_game_id) DO UPDATE SET path = excluded.path",
            (store.as_str(), id, path),
        )?,
        None => conn.execute(
            "DELETE FROM installs WHERE store = ?1 AND store_game_id = ?2",
            (store.as_str(), id),
        )?,
    };
    conn.execute(
        "UPDATE copies SET installed = ?3 IS NOT NULL, install_path = ?3
          WHERE store = ?1 AND store_game_id = ?2",
        (store.as_str(), id, at),
    )?;
    Ok(())
}

/// Junta o registro ao que as lojas informam. Uma pasta que sumiu continua valendo: o
/// disco pode estar desligado, e a página do jogo oferece as saídas.
pub fn merge(conn: &Connection, store: Store, found: &mut InstalledMap) -> Result<()> {
    let mut stmt = conn.prepare("SELECT store_game_id, path FROM installs WHERE store = ?1")?;
    let rows = stmt.query_map([store.as_str()], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (id, path) = row?;
        found.entry(id).or_insert(Installed {
            path,
            ..Installed::default()
        });
    }
    // Instalados pelo programa da loja, num disco que está desligado.
    let mut stmt = conn.prepare(
        "SELECT store_game_id, install_path, version, size_bytes FROM copies
          WHERE store = ?1 AND installed AND install_path IS NOT NULL",
    )?;
    let rows = stmt.query_map([store.as_str()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            Installed {
                path: row.get(1)?,
                version: row.get(2)?,
                size_bytes: row.get(3)?,
            },
        ))
    })?;
    for row in rows {
        let (id, copy) = row?;
        if unplugged(&copy.path) {
            found.entry(id).or_insert(copy);
        }
    }
    Ok(())
}

/// O disco inteiro sumiu, como um externo desligado. O que estava nele não foi
/// desinstalado.
pub fn unplugged(path: &str) -> bool {
    Path::new(path)
        .ancestors()
        .last()
        .is_some_and(|root| root.has_root() && !root.exists())
}

/// Uma lista que falta vira quebrada quando há prova de que sumiu: um jogo que a loja
/// instalou (não a Arcádia) e cuja pasta continua lá.
fn promote(conn: &Connection, store: Store, state: ListState) -> Result<ListState> {
    if !matches!(state, ListState::Missing(_)) {
        return Ok(state);
    }
    let mut stmt = conn.prepare(
        "SELECT install_path FROM copies c
          WHERE store = ?1 AND installed AND install_path IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM installs i
                             WHERE i.store = c.store AND i.store_game_id = c.store_game_id)",
    )?;
    let paths = stmt
        .query_map([store.as_str()], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(if paths.iter().any(|path| Path::new(path).is_dir()) {
        ListState::Broken("a lista sumiu e há jogo instalado pela loja")
    } else {
        state
    })
}

/// Sem uma leitura boa, o que já estava instalado e ainda tem a pasta continua assim.
fn keep(conn: &Connection, store: Store, found: &mut InstalledMap) -> Result<()> {
    let mut stmt = conn.prepare(
        "SELECT store_game_id, install_path, version, size_bytes FROM copies
          WHERE store = ?1 AND installed AND install_path IS NOT NULL",
    )?;
    let rows = stmt.query_map([store.as_str()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            Installed {
                path: row.get(1)?,
                version: row.get(2)?,
                size_bytes: row.get(3)?,
            },
        ))
    })?;
    for row in rows {
        let (id, copy) = row?;
        if Path::new(&copy.path).is_dir() {
            found.entry(id).or_insert(copy);
        }
    }
    Ok(())
}

/// Junta à leitura o registro e o que já se sabia. Devolve também a situação final.
pub fn reconcile(
    conn: &Connection,
    store: Store,
    reading: Reading,
) -> Result<(InstalledMap, ListState)> {
    let state = promote(conn, store, reading.state)?;
    let mut found = reading.games;
    merge(conn, store, &mut found)?;
    if state != ListState::Ok {
        keep(conn, store, &mut found)?;
    }
    Ok((found, state))
}

/// Confere em cada loja o que está instalado, só pelos arquivos deste computador.
fn refresh(app: &AppHandle) -> Result<()> {
    let db = app.state::<Database>();
    let mut changed = false;
    for store in Store::ALL.into_iter().filter(|s| *s != Store::Manual) {
        if library::account(&db.lock(), store)?.is_none() {
            continue;
        }
        let reading = stores::read(store);
        let conn = db.lock();
        // Pode ter sido desconectada durante a leitura.
        if library::account(&conn, store)?.is_none() {
            continue;
        }
        let (found, state) = reconcile(&conn, store, reading)?;
        changed |= app.state::<SyncState>().record(store, &state);
        if state != ListState::Busy {
            changed |= library::update_installed(&conn, store, &found)?;
        }
    }
    if changed {
        sync::announce(app);
    }
    Ok(())
}

const PAUSE: Duration = Duration::from_secs(15);

/// Ao voltar para a Arcádia, o que foi instalado ou apagado por fora já aparece.
pub fn watch(app: &AppHandle, window: &WebviewWindow) {
    let app = app.clone();
    let last = Mutex::new(Instant::now());
    window.on_window_event(move |event| {
        if !matches!(event, WindowEvent::Focused(true)) {
            return;
        }
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        if last.elapsed() < PAUSE {
            return;
        }
        *last = Instant::now();
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(e) = refresh(&app) {
                logs::error("jogos instalados", &e.to_string());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::library::Imported;

    fn seeded(folder: &Path) -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        {
            let conn = db.lock();
            conn.execute_batch(
                "INSERT INTO accounts (id, store, external_id) VALUES (1,'epic','a');
                 INSERT INTO games (id, title, title_normalized) VALUES (1,'A','a'),(2,'B','b');",
            )
            .unwrap();
            for (game, id, path) in [(1, "a", folder.to_owned()), (2, "b", folder.join("sumiu"))] {
                conn.execute(
                    "INSERT INTO copies (game_id, account_id, store, store_game_id, installed,
                                         install_path, version)
                     VALUES (?1, 1, 'epic', ?2, 1, ?3, '1.0')",
                    (game, id, path.to_string_lossy()),
                )
                .unwrap();
            }
        }
        (dir, db)
    }

    fn installed(conn: &Connection) -> Vec<String> {
        conn.prepare("SELECT store_game_id FROM copies WHERE installed ORDER BY 1")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn reading(state: ListState) -> Reading {
        Reading {
            games: InstalledMap::new(),
            state,
        }
    }

    #[test]
    fn a_bad_list_does_not_uninstall_what_is_still_there() {
        for state in [
            ListState::Broken("x"),
            ListState::Missing("x"),
            ListState::Busy,
            ListState::Ok,
        ] {
            let folder = tempfile::tempdir().unwrap();
            let expected: &[&str] = match state {
                ListState::Ok => &[],
                _ => &["a"],
            };
            let games = ["a", "b"].map(|id| Imported {
                store_game_id: id.into(),
                title: id.to_uppercase(),
                ..Imported::default()
            });

            let (_dir, db) = seeded(folder.path());
            let conn = db.lock();
            let (found, _) = reconcile(&conn, Store::Epic, reading(state.clone())).unwrap();
            library::update_installed(&conn, Store::Epic, &found).unwrap();
            assert_eq!(installed(&conn), expected, "{state:?}");
            drop(conn);

            let (_dir, db) = seeded(folder.path());
            let mut conn = db.lock();
            let (found, _) = reconcile(&conn, Store::Epic, reading(state.clone())).unwrap();
            library::import(&mut conn, Store::Epic, 1, &games, &found).unwrap();
            assert_eq!(installed(&conn), expected, "{state:?}");
        }
    }

    #[test]
    fn a_missing_list_is_broken_when_the_store_had_installed_something() {
        let folder = tempfile::tempdir().unwrap();
        let (_dir, db) = seeded(folder.path());
        let conn = db.lock();
        let state = |conn: &Connection| {
            let missing = reading(ListState::Missing("x"));
            reconcile(conn, Store::Epic, missing).unwrap().1
        };
        assert!(matches!(state(&conn), ListState::Broken(_)));
        // O que a Arcádia instalou não prova nada sobre a lista da loja.
        set(
            &conn,
            Store::Epic,
            "a",
            Some(&folder.path().to_string_lossy()),
        )
        .unwrap();
        assert_eq!(state(&conn), ListState::Missing("x"));
    }
}
