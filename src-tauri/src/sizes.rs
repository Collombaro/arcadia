//! Quanto um jogo ocupa e se ele cabe no disco, antes de instalar.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::error::Result;
use crate::install;
use crate::library::Store;
use crate::session::{self, Session};
use crate::tools::Tool;
use crate::{lang, settings};

const TIMEOUT: Duration = Duration::from_secs(60);

/// O lugar onde um jogo seria instalado.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub folder: String,
    /// Como `C:\`. `None` se a pasta fica num disco que não está ligado.
    pub drive: Option<String>,
    pub free_bytes: Option<i64>,
    pub download_bytes: Option<i64>,
    pub disk_bytes: Option<i64>,
}

/// O disco de uma pasta que talvez ainda não exista.
pub fn drive_of(folder: &str) -> Option<install::Drive> {
    let lower = |text: &str| text.replace('\\', "/").to_lowercase();
    let folder = lower(folder);
    install::drives()
        .into_iter()
        .filter(|drive| folder.starts_with(&lower(&drive.path)))
        .max_by_key(|drive| drive.path.len())
}

pub fn room(app: &AppHandle, copy: i64) -> Result<Option<Room>> {
    let db = app.state::<Database>();
    let (store, download_bytes, disk_bytes) = known(&db.lock(), copy)?;
    // As outras lojas escolhem a pasta no programa delas.
    let Some(store) = store.filter(|store| install::tool_of(*store).is_ok()) else {
        return Ok(None);
    };
    let folder = install::folder(app, store)?.display().to_string();
    let drive = drive_of(&folder);
    Ok(Some(Room {
        free_bytes: drive.as_ref().map(|drive| drive.free_bytes as i64),
        drive: drive.map(|drive| drive.path),
        folder,
        download_bytes,
        disk_bytes,
    }))
}

fn known(conn: &Connection, copy: i64) -> Result<(Option<Store>, Option<i64>, Option<i64>)> {
    Ok(conn.query_row(
        "SELECT store, download_bytes, disk_bytes FROM copies WHERE id = ?1",
        [copy],
        |row| {
            let store: String = row.get(0)?;
            Ok((Store::parse(&store), row.get(1)?, row.get(2)?))
        },
    )?)
}

/// Pergunta à loja o tamanho do jogo e guarda. `true` se descobriu algo novo. Não
/// espera por um download em andamento na mesma loja: aí fica para depois.
pub async fn look_up(app: &AppHandle, copy: i64) -> Result<bool> {
    let db = app.state::<Database>();
    let found: Option<(String, String)> = {
        let conn = db.lock();
        let mut stmt = conn.prepare(
            // Um jogo muda de tamanho com as atualizações; uma falha espera menos.
            "SELECT store, store_game_id FROM copies
              WHERE id = ?1 AND NOT installed
                AND (sizes_at IS NULL
                     OR sizes_at < datetime('now', iif(disk_bytes IS NULL AND download_bytes IS NULL,
                                                       '-1 hour', '-14 days')))",
        )?;
        let mut rows = stmt.query([copy])?;
        match rows.next()? {
            Some(row) => Some((row.get(0)?, row.get(1)?)),
            None => None,
        }
    };
    let Some((store, id)) = found else {
        return Ok(false);
    };
    let Some(tool) = Store::parse(&store).and_then(|store| install::tool_of(store).ok()) else {
        return Ok(false);
    };
    let dir = tool.config_dir(app)?;
    let Some(session) = Session::try_open(tool, dir.clone())? else {
        return Ok(false);
    };
    let auth = dir.join(session::GOGDL_AUTH);
    let auth = auth.to_string_lossy();
    let args: Vec<&str> = match tool {
        Tool::Legendary => vec!["info", &id, "--json"],
        Tool::Gogdl => vec![
            "--auth-config-path",
            &auth,
            "info",
            &id,
            "--platform",
            "windows",
        ],
        Tool::Nile => vec!["install", &id, "--info", "--json"],
    };
    let output = tool.run(app, &args, TIMEOUT).await;
    session.close()?;
    let sizes = match output {
        Ok(output) if output.success => parse(tool, &output.stdout, lang::tag()),
        // Sem tamanho a pessoa ainda instala: não é um erro para mostrar.
        _ => Sizes::default(),
    };
    db.lock().execute(
        "UPDATE copies SET download_bytes = ?2, disk_bytes = ?3, sizes_at = datetime('now')
          WHERE id = ?1",
        (copy, sizes.download, sizes.disk),
    )?;
    Ok(sizes != Sizes::default())
}

#[derive(Debug, Default, PartialEq)]
struct Sizes {
    download: Option<i64>,
    disk: Option<i64>,
}

fn parse(tool: Tool, output: &str, language: &str) -> Sizes {
    let json: serde_json::Value = serde_json::from_str(output.trim()).unwrap_or_default();
    let positive = |value: &serde_json::Value| value.as_i64().filter(|bytes| *bytes > 0);
    match tool {
        Tool::Legendary => Sizes {
            download: positive(&json["manifest"]["download_size"]),
            disk: positive(&json["manifest"]["disk_size"]),
        },
        Tool::Nile => {
            // Ele não comprime: o que baixa é o que fica no disco.
            let size = positive(&json["download_size"]);
            Sizes {
                download: size,
                disk: size,
            }
        }
        Tool::Gogdl => {
            // O jogo e as DLCs da pessoa: a parte comum e a do idioma que será baixado.
            let none = Vec::new();
            let parts = std::iter::once(&json)
                .chain(json["dlcs"].as_array().unwrap_or(&none))
                .filter_map(|item| item["size"].as_object());
            let (mut download, mut disk) = (0, 0);
            for sizes in parts {
                let available: Vec<String> =
                    sizes.keys().filter(|tag| *tag != "*").cloned().collect();
                let chosen = install::closest_language(&available, language);
                for tag in std::iter::once("*").chain(chosen.as_deref()) {
                    let size = sizes.get(tag);
                    let read = |key: &str| size.and_then(|s| s[key].as_i64()).unwrap_or(0);
                    download += read("download_size");
                    disk += read("disk_size");
                }
            }
            Sizes {
                download: (download > 0).then_some(download),
                disk: (disk > 0).then_some(disk),
            }
        }
    }
}

/// Quanto um download parado ainda vai ocupar. `done` e `total` contam o que se baixa,
/// que a loja comprime: a parte que já veio vale para o tamanho no disco em proporção.
pub fn still_needed(disk: Option<i64>, total: Option<i64>, done: Option<i64>) -> Option<i64> {
    let done = done.unwrap_or(0).max(0);
    match (disk, total.filter(|total| *total > 0)) {
        (Some(disk), Some(total)) => {
            let written = i128::from(disk) * i128::from(done.min(total)) / i128::from(total);
            Some(disk - written as i64)
        }
        (None, Some(total)) => Some((total - done).max(0)),
        // Sem o total não dá para saber quanto já está no disco.
        (disk, None) => disk,
    }
}

/// Quanto falta no disco de `folder` para `needed` bytes. `None` quando cabe ou
/// não dá para saber.
pub fn missing(folder: &str, needed: i64) -> Option<i64> {
    let free = drive_of(folder)?.free_bytes as i64;
    (needed > free).then_some(needed - free)
}

/// A pasta de instalação num disco escolhido pela pessoa.
pub fn folder_on(drive: &str, store: Store) -> String {
    let base = Path::new(drive).join("Games").join("Arcadia");
    base.join(store.to_string()).display().to_string()
}

/// Lembra o disco escolhido, para o próximo jogo não perguntar de novo.
pub fn remember(conn: &Connection, store: Store, folder: &str) -> Result<()> {
    settings::set_install_dir(conn, store, folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_download_counts_in_disk_bytes() {
        // 50 baixados de 100, e o jogo ocupa 200: metade já está no disco.
        assert_eq!(still_needed(Some(200), Some(100), Some(50)), Some(100));
        assert_eq!(still_needed(Some(200), Some(100), Some(150)), Some(0));
        assert_eq!(still_needed(Some(200), Some(100), None), Some(200));
        assert_eq!(still_needed(None, Some(100), Some(40)), Some(60));
        assert_eq!(still_needed(Some(200), None, Some(50)), Some(200));
        assert_eq!(still_needed(None, None, Some(50)), None);
    }

    #[test]
    fn reads_the_size_each_store_reports() {
        let epic = r#"{"manifest":{"disk_size":900,"download_size":400}}"#;
        let sizes = parse(Tool::Legendary, epic, "pt-BR");
        assert_eq!((sizes.download, sizes.disk), (Some(400), Some(900)));

        let gog = r#"{"size":{"*":{"download_size":10,"disk_size":20},
                              "en-US":{"download_size":1,"disk_size":2},
                              "de-DE":{"download_size":100,"disk_size":100}},
                      "dlcs":[{"size":{"*":{"download_size":3,"disk_size":4}}}]}"#;
        let sizes = parse(Tool::Gogdl, gog, "pt-BR");
        assert_eq!((sizes.download, sizes.disk), (Some(14), Some(26)));

        let amazon = parse(Tool::Nile, r#"{"download_size": 7}"#, "pt-BR");
        assert_eq!((amazon.download, amazon.disk), (Some(7), Some(7)));
        assert_eq!(parse(Tool::Nile, "erro", "pt-BR"), Sizes::default());
    }
}
