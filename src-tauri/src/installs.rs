//! Registro do que a Arcádia instalou.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};
use tauri::{AppHandle, Manager, WebviewWindow, WindowEvent};

use crate::db::Database;
use crate::error::Result;
use crate::library::{self, Installed, InstalledMap, Store};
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

/// Confere em cada loja o que está instalado, só pelos arquivos deste computador.
fn refresh(app: &AppHandle) -> Result<()> {
    let db = app.state::<Database>();
    let mut changed = false;
    for store in Store::ALL.into_iter().filter(|s| *s != Store::Manual) {
        if library::account(&db.lock(), store)?.is_none() {
            continue;
        }
        let mut found = stores::installed(store)?;
        let conn = db.lock();
        merge(&conn, store, &mut found)?;
        changed |= library::update_installed(&conn, store, &found)?;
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
