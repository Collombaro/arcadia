//! Atualização pelo app. A versão nova vem da última release no GitHub, e só é
//! instalada com a assinatura da chave do mantenedor (`plugins.updater` em
//! `tauri.conf.json`).

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::db::Database;
use crate::error::{Error, Result};
use crate::{demo, offline, play, tools};

#[derive(Serialize)]
pub struct Available {
    version: String,
}

/// Só a versão publicada se atualiza. A Arcádia Dev, a Teste, o exemplo e as
/// compilações de desenvolvimento virariam a versão do usuário.
fn enabled() -> bool {
    !(cfg!(any(feature = "dev", feature = "clean", debug_assertions)) || demo::requested())
}

async fn find(app: &AppHandle) -> Result<Option<Update>> {
    if !enabled() {
        return Ok(None);
    }
    let handle = app.clone();
    let updater = app
        .updater_builder()
        // O instalador fecha a Arcádia: as ferramentas das lojas saem junto.
        .on_before_exit(move || {
            tools::stop_all();
            handle.cleanup_before_exit();
        })
        .build()
        .map_err(failed)?;
    updater.check().await.map_err(failed)
}

fn failed(e: tauri_plugin_updater::Error) -> Error {
    crate::logs::error("atualização", &e.to_string());
    Error::Action(
        "Não foi possível atualizar a Arcádia. Confira a internet e tente de novo.".into(),
    )
}

pub async fn check(app: &AppHandle) -> Result<Option<Available>> {
    Ok(find(app).await?.map(|update| Available {
        version: update.version,
    }))
}

/// Instalar fecha a Arcádia: com um jogo aberto a sessão se perderia, e um download
/// seria cortado no meio.
fn refuse(playing: bool, downloading: bool) -> Result<()> {
    let message = if playing {
        "Feche o jogo e espere a cópia dos saves antes de atualizar a Arcádia."
    } else if downloading {
        "Espere o download terminar, ou pause, antes de atualizar a Arcádia."
    } else {
        return Ok(());
    };
    Err(Error::Action(message.into()))
}

fn idle(app: &AppHandle) -> Result<()> {
    let playing = app.state::<play::Playing>().busy();
    let queued: bool = app.state::<Database>().lock().query_row(
        "SELECT EXISTS(SELECT 1 FROM downloads WHERE state = 'running')",
        [],
        |row| row.get(0),
    )?;
    let vault = offline::job(&app.state::<offline::OfflineState>()).running();
    refuse(playing, queued || vault)
}

/// Baixa, confere a assinatura e instala. No Windows o app fecha e o instalador o
/// abre de novo.
pub async fn install(app: &AppHandle) -> Result<()> {
    idle(app)?;
    let Some(update) = find(app).await? else {
        return Ok(());
    };
    let bytes = update.download(|_, _| {}, || {}).await.map_err(failed)?;
    // O download demora: um jogo pode ter sido aberto no meio.
    idle(app)?;
    update.install(bytes).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sem a chave pública nenhuma versão nova seria aceita por quem instalar esta.
    #[test]
    fn has_the_key_that_checks_updates() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &conf["plugins"]["updater"];
        assert!(!updater["pubkey"].as_str().unwrap().is_empty());
        assert_eq!(updater["requireSignedVersion"], true);
    }

    #[test]
    fn waits_for_games_and_downloads() {
        assert!(refuse(false, false).is_ok());
        assert!(
            refuse(true, false)
                .unwrap_err()
                .to_string()
                .contains("jogo")
        );
        assert!(
            refuse(false, true)
                .unwrap_err()
                .to_string()
                .contains("download")
        );
    }
}
