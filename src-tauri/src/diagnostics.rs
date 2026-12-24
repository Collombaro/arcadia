//! `arcadia --diagnostico <arquivo.json>`: confere banco, CLIs e cofre sem abrir
//! a janela. Serve para testar a instalação e para anexar em relatos de erro.

use std::path::PathBuf;

use futures_util::future::join_all;
use serde_json::json;
use tauri::{AppHandle, Manager};

use crate::credentials::{self, SystemVault};
use crate::db::{self, Database};
use crate::library::Store;
use crate::stores;
use crate::tools::Tool;

pub fn requested_output() -> Option<PathBuf> {
    let mut args = std::env::args_os().skip(1);
    if !crate::demo::DEV_TOOLS {
        return None;
    }
    args.find(|arg| arg == "--diagnostico")?;
    Some(
        args.next()
            .map_or_else(|| PathBuf::from("arcadia-diagnostico.json"), PathBuf::from),
    )
}

/// Devolve o código de saída do processo.
pub async fn run(app: &AppHandle, output: PathBuf) -> i32 {
    let tools = join_all(Tool::ALL.map(|tool| tool.status(app))).await;
    let vault = tauri::async_runtime::spawn_blocking(|| credentials::self_test(&SystemVault))
        .await
        .map_err(|e| e.to_string())
        .and_then(|result| result.map_err(|e| e.to_string()));
    let schema = db::schema_version(&app.state::<Database>().lock()).map_err(|e| e.to_string());

    let installed: serde_json::Map<_, _> = Store::ALL
        .into_iter()
        .map(|store| {
            let found = match stores::installed(store) {
                Ok(games) => json!(games.len()),
                Err(e) => json!({ "error": e.to_string() }),
            };
            (store.as_str().to_owned(), found)
        })
        .collect();

    let ok = tools.iter().all(|t| t.ok()) && vault.is_ok() && schema.is_ok();
    let report = json!({
        "ok": ok,
        "version": crate::report::version(app),
        "os": std::env::consts::OS,
        "database": match schema {
            Ok(version) => json!({ "schemaVersion": version }),
            Err(e) => json!({ "error": e }),
        },
        "tools": tools,
        "installedGames": installed,
        "steamAccountFound": stores::steam::root()
            .is_some_and(|root| stores::steam::local_account(&root).is_some()),
        "credentials": match vault {
            Ok(()) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
    });
    match std::fs::write(&output, format!("{report:#}\n")) {
        Ok(()) if ok => 0,
        Ok(()) => 1,
        Err(e) => {
            eprintln!("não foi possível gravar {}: {e}", output.display());
            2
        }
    }
}
