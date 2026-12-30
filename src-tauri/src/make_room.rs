//! "Cabe aqui?": que jogos parados arquivar para uma instalação caber no disco.

use std::cmp::Reverse;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::error::Result;
use crate::library::Store;
use crate::play::Playing;
use crate::{install, installs, saves, sizes};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    drive: String,
    missing_bytes: i64,
    /// Do parado há mais tempo ao mais recente.
    candidates: Vec<Candidate>,
    /// Parados, mas sem saves achados: não são propostos.
    without_saves: Vec<String>,
    /// Os saves não cabem no disco que os guarda, e a cópia deles vem antes de desinstalar.
    saves_too_big: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    copy_id: i64,
    title: String,
    store: Store,
    size_bytes: i64,
    saves_bytes: i64,
    frees_bytes: i64,
    last_played: Option<String>,
    installed_at: Option<String>,
    chosen: bool,
}

/// A pasta onde a instalação vai ficar e quanto ela ainda precisa.
fn target(app: &AppHandle, copy: i64) -> Result<Option<(String, i64)>> {
    let Some(room) = sizes::room(app, copy)? else {
        return Ok(None);
    };
    let stopped: Option<(String, Option<i64>, Option<i64>)> = app
        .state::<Database>()
        .lock()
        .query_row(
            "SELECT target_dir, done_bytes, total_bytes FROM downloads
              WHERE copy_id = ?1 AND action = 'install' AND state IN ('failed', 'paused')",
            [copy],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    Ok(match stopped {
        Some((folder, done, total)) => {
            sizes::still_needed(room.disk_bytes, total, done).map(|need| (folder, need))
        }
        None => room
            .disk_bytes
            .or(room.download_bytes)
            .map(|need| (room.folder, need)),
    })
}

/// As cópias paradas que dá para arquivar, pelo que o banco sabe. A mais parada vem
/// primeiro.
fn idle(conn: &Connection, wanted: i64, open: &[i64]) -> Result<Vec<saves::Installed>> {
    let own: i64 = conn.query_row(
        "SELECT coalesce(g.group_id, 0) FROM copies c JOIN games g ON g.id = c.game_id
          WHERE c.id = ?1",
        [wanted],
        |row| row.get(0),
    )?;
    let mut busy = conn.prepare(
        "SELECT EXISTS (SELECT 1 FROM downloads
          WHERE copy_id = ?1 AND state IN ('queued', 'running', 'paused'))",
    )?;
    let mut list = Vec::new();
    for item in saves::installed(conn)? {
        if !item.idle
            || item.copy_id == wanted
            || item.game == own
            || open.contains(&item.copy_id)
            || busy.query_row([item.copy_id], |row| row.get(0))?
        {
            continue;
        }
        let removable = match item.store {
            Store::Steam | Store::Gog => true,
            // Instalado pelo programa da loja, a Arcádia não desinstala.
            Store::Epic | Store::Amazon => {
                installs::path(conn, item.store, &item.store_id)?.is_some()
            }
            Store::Itch | Store::Manual => false,
        };
        if removable {
            list.push(item);
        }
    }
    list.sort_by(|a, b| a.used_at.cmp(&b.used_at));
    Ok(list)
}

/// A pasta está lá e a desinstalação a aceita.
fn folder_accepted(item: &saves::Installed) -> bool {
    let dir = Path::new(&item.path);
    dir.is_dir() && (item.store != Store::Gog || install::is_gog_game(dir, &item.store_id))
}

/// O que o disco ganha. Os saves guardados continuam ocupando o disco deles.
fn gain(size: i64, saves: i64, same_disk: bool) -> i64 {
    if same_disk {
        (size - saves).max(0)
    } else {
        size
    }
}

/// O menor número de jogos que cobre o que falta e, entre os conjuntos desse tamanho,
/// o dos parados há mais tempo. `gains` vem do mais parado ao mais recente. Vazio se
/// nem todos juntos cobrem.
fn choose(gains: &[i64], missing: i64) -> Vec<usize> {
    // O máximo que `count` jogos de `from` em diante liberam.
    let best = |from: usize, count: usize| -> i64 {
        let mut rest = gains[from..].to_vec();
        rest.sort_unstable_by_key(|gain| Reverse(*gain));
        rest.iter().take(count).sum()
    };
    let Some(count) = (1..=gains.len()).find(|&count| best(0, count) >= missing) else {
        return Vec::new();
    };
    let mut chosen = Vec::new();
    let mut left = missing;
    for (index, &gain) in gains.iter().enumerate() {
        let more = count - chosen.len();
        if more == 0 {
            break;
        }
        // Entra se, com os maiores que vêm depois, ainda dá para fechar a conta.
        if gain + best(index + 1, more - 1) >= left {
            chosen.push(index);
            left -= gain;
        }
    }
    chosen
}

/// Quanto ocupa um arquivo ou uma pasta.
fn bytes(path: &Path) -> i64 {
    if path.is_dir() {
        saves::size_of(path)
    } else {
        std::fs::metadata(path).map_or(0, |m| m.len() as i64)
    }
}

/// `None` se a instalação cabe ou não dá para saber.
pub async fn plan(app: &AppHandle, copy: i64) -> Result<Option<Plan>> {
    let handle = app.clone();
    let found = tauri::async_runtime::spawn_blocking(move || -> Result<_> {
        let Some((folder, need)) = target(&handle, copy)? else {
            return Ok(None);
        };
        let Some(missing) = sizes::missing(&folder, need) else {
            return Ok(None);
        };
        let Some(drive) = sizes::drive_of(&folder).map(|drive| drive.path) else {
            return Ok(None);
        };
        let db = handle.state::<Database>();
        let open = handle.state::<Playing>().open();
        let list = idle(&db.lock(), copy, &open)?;
        let mut here = Vec::new();
        for item in list {
            let there = sizes::drive_of(&item.path).is_some_and(|d| d.path == drive);
            if !there || !folder_accepted(&item) {
                continue;
            }
            let size = saves::measured(&db, &item)?;
            if size > 0 {
                here.push((item, size));
            }
        }
        Ok(Some((drive, missing, here)))
    })
    .await??;
    let Some((drive, missing, here)) = found else {
        return Ok(None);
    };
    let mut plan = Plan {
        drive,
        missing_bytes: missing,
        candidates: Vec::new(),
        without_saves: Vec::new(),
        saves_too_big: Vec::new(),
    };
    if here.is_empty() {
        return Ok(Some(plan));
    }
    let manifest = saves::manifest(app).await?;
    let app = app.clone();
    let plan = tauri::async_runtime::spawn_blocking(move || -> Result<Plan> {
        let data = app.path().app_data_dir()?.display().to_string();
        let kept_on = sizes::drive_of(&data);
        let same_disk = kept_on.as_ref().is_some_and(|d| d.path == plan.drive);
        let free = kept_on.map(|d| d.free_bytes as i64);
        for (item, size) in here {
            let copy = saves::copy(&app.state::<Database>().lock(), item.copy_id)?;
            // Os mesmos caminhos que `saves::archive` guarda.
            let found: Vec<_> = saves::locations_in(&app, &manifest, &copy, false)
                .unwrap_or_default()
                .iter()
                .flat_map(|pattern| saves::expand(pattern))
                .collect();
            if found.is_empty() {
                plan.without_saves.push(item.title);
                continue;
            }
            let kept: i64 = found.iter().map(|path| bytes(path)).sum();
            if free.is_some_and(|free| kept > free) {
                plan.saves_too_big.push(item.title);
                continue;
            }
            plan.candidates.push(Candidate {
                copy_id: item.copy_id,
                title: item.title,
                store: item.store,
                size_bytes: size,
                saves_bytes: kept,
                frees_bytes: gain(size, kept, same_disk),
                last_played: item.last_played,
                installed_at: item.installed_at,
                chosen: false,
            });
        }
        let gains: Vec<i64> = plan.candidates.iter().map(|c| c.frees_bytes).collect();
        for index in choose(&gains, plan.missing_bytes) {
            plan.candidates[index].chosen = true;
        }
        Ok(plan)
    })
    .await??;
    Ok(Some(plan))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grouping;

    #[test]
    fn prefers_one_big_game_over_two_small_ones() {
        assert_eq!(choose(&[3, 3, 10], 5), [2]);
    }

    #[test]
    fn breaks_ties_with_the_most_idle() {
        assert_eq!(choose(&[10, 10], 5), [0]);
    }

    #[test]
    fn keeps_the_most_idle_pair_that_covers() {
        assert_eq!(choose(&[4, 4, 4, 6], 10), [0, 3]);
        assert_eq!(choose(&[5, 6, 7], 11), [0, 1]);
    }

    #[test]
    fn chooses_nothing_when_all_are_not_enough() {
        assert!(choose(&[2, 3], 6).is_empty());
        assert!(choose(&[], 1).is_empty());
    }

    #[test]
    fn discounts_saves_kept_on_the_same_disk() {
        assert_eq!(gain(10, 3, true), 7);
        assert_eq!(gain(10, 3, false), 10);
        assert_eq!(gain(2, 3, true), 0);
    }

    #[test]
    fn leaves_out_a_gog_folder_that_cannot_be_uninstalled() {
        let dir = tempfile::tempdir().unwrap();
        let mut item = saves::Installed {
            copy_id: 1,
            title: "Jogo".into(),
            store: Store::Gog,
            store_id: "7".into(),
            path: dir.path().display().to_string(),
            size_bytes: None,
            last_played: None,
            installed_at: None,
            idle: true,
            used_at: None,
            game: 1,
        };
        assert!(!folder_accepted(&item));
        std::fs::write(dir.path().join("goggame-7.info"), "{}").unwrap();
        assert!(folder_accepted(&item));
        item.store = Store::Steam;
        item.store_id = "8".into();
        assert!(folder_accepted(&item));
        item.path = dir.path().join("sumiu").display().to_string();
        assert!(!folder_accepted(&item));
    }

    #[test]
    fn filters_what_the_database_rules_out() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let mut conn = db.lock();
        conn.execute_batch(
            "INSERT INTO accounts (id, store, external_id) VALUES (1, 'gog', 'a'), (2, 'epic', 'b');
             INSERT INTO games (id, title, title_normalized) VALUES
                 (1, 'Wanted', 'wanted'), (2, 'Old', 'old'), (3, 'Older', 'older'),
                 (4, 'Outside', 'outside'), (5, 'Downloading', 'downloading'),
                 (6, 'Recent', 'recent'), (7, 'Undated', 'undated'), (8, 'Open', 'open'),
                 (9, 'Reinstalled', 'reinstalled');
             INSERT INTO copies (id, game_id, account_id, store, store_game_id, installed,
                                 install_path, installed_at) VALUES
                 (1, 1, 2, 'epic', 'w', 0, NULL, NULL),
                 (10, 1, 1, 'gog', 'w', 1, '/w', datetime('now', '-200 days')),
                 (2, 2, 1, 'gog', 'o', 1, '/o', datetime('now', '-100 days')),
                 (3, 3, 2, 'epic', 'p', 1, '/p', datetime('now', '-300 days')),
                 (4, 4, 2, 'epic', 'q', 1, '/q', datetime('now', '-300 days')),
                 (5, 5, 1, 'gog', 'd', 1, '/d', datetime('now', '-300 days')),
                 (6, 6, 1, 'gog', 'r', 1, '/r', datetime('now', '-10 days')),
                 (7, 7, 1, 'gog', 'u', 1, '/u', NULL),
                 (8, 8, 1, 'gog', 'n', 1, '/n', datetime('now', '-300 days')),
                 (9, 9, 1, 'gog', 'i', 1, '/i', datetime('now', '-5 days'));
             -- Jogado há muito tempo: vale a data mais recente, seja qual for.
             UPDATE copies SET last_played_at = datetime('now', '-300 days') WHERE id = 9;
             UPDATE copies SET last_played_at = datetime('now', '-400 days') WHERE id = 2;
             INSERT INTO installs (store, store_game_id, path) VALUES ('epic', 'p', '/p');
             INSERT INTO downloads (copy_id, target_dir, action, state)
                 VALUES (5, '', 'update', 'paused');",
        )
        .unwrap();
        let tx = conn.transaction().unwrap();
        grouping::regroup(&tx).unwrap();
        tx.commit().unwrap();
        let found: Vec<i64> = idle(&conn, 1, &[8])
            .unwrap()
            .iter()
            .map(|item| item.copy_id)
            .collect();
        assert_eq!(found, [3, 2]);
    }
}
