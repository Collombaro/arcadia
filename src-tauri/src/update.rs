//! Atualização pelo app. A versão nova vem da última release no GitHub, e só é
//! instalada com a assinatura da chave do mantenedor (`plugins.updater` em
//! `tauri.conf.json`).

use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::{RwLock, RwLockReadGuard};

use crate::db::Database;
use crate::error::{Error, Result};
use crate::{demo, local_build, offline, play, pr_builds, tools};

/// O que não pode ser cortado no meio segura a leitura; instalar pede a escrita.
static GATE: RwLock<()> = RwLock::const_new(());
/// Sem limite, uma conexão parada deixaria o aviso baixando para sempre.
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(600);
const CHECK_LIMIT: Duration = Duration::from_secs(30);

/// Segure o que isto devolve enquanto houver uma ferramenta de loja com o login no
/// disco ou um save sendo copiado ou trocado. Falha se a Arcádia já está instalando
/// a versão nova.
pub fn work() -> Result<RwLockReadGuard<'static, ()>> {
    GATE.try_read()
        .map_err(|_| Error::Action("A Arcádia está sendo atualizada.".into()))
}

#[derive(Serialize)]
pub struct Available {
    version: String,
    /// Build da Arcádia Teste, copiada para o PC.
    local: bool,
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
        .timeout(CHECK_LIMIT)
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

/// Só a Arcádia Teste olha a pasta de builds.
const TEST_BUILDS: bool = cfg!(feature = "clean");
const COMMIT: &str = env!("ARCADIA_COMMIT");

pub async fn check(app: &AppHandle) -> Result<Option<Available>> {
    if TEST_BUILDS {
        let found = waiting(app, &local_build::folder(app)?);
        return Ok(found.map(|build| Available {
            version: build.build,
            local: true,
        }));
    }
    Ok(find(app).await?.map(|update| Available {
        version: update.version,
        local: false,
    }))
}

fn waiting(app: &AppHandle, folder: &std::path::Path) -> Option<local_build::Build> {
    let installed = app.state::<pr_builds::Shared>().folder_build();
    local_build::waiting(folder, COMMIT, installed.as_deref())
}

/// Abre um instalador do PC e fecha o app, se nada impedir. Vale para a pasta de
/// builds, para a de um PR e para a volta.
pub fn install_with(app: &AppHandle, open: impl FnOnce() -> Result<()>) -> Result<()> {
    let _gate = GATE.try_write().map_err(|_| working())?;
    idle(app)?;
    open()?;
    tools::stop_all();
    app.exit(0);
    Ok(())
}

async fn install_local(app: &AppHandle) -> Result<()> {
    let folder = local_build::folder(app)?;
    let Some(build) = waiting(app, &folder) else {
        return Ok(());
    };
    let builds = app.state::<pr_builds::Shared>();
    builds.wait_app_request().await;
    install_with(app, || {
        builds.open_develop(|| local_build::start(&folder, &build))
    })
}

fn working() -> Error {
    Error::Action(
        "Espere a Arcádia terminar de sincronizar ou de copiar saves antes de atualizar.".into(),
    )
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

/// Quanto já baixou, em pontos percentuais, para avisar a interface só quando muda.
#[derive(Default)]
struct Progress {
    done: u64,
    /// O último aviso. `Some(None)`: já avisou que o tamanho é desconhecido.
    told: Option<Option<u64>>,
}

impl Progress {
    /// `Some` quando há o que avisar: a fração de 0 a 1, ou nada se o tamanho é
    /// desconhecido.
    fn add(&mut self, chunk: usize, total: Option<u64>) -> Option<Option<f64>> {
        self.done = self.done.saturating_add(chunk as u64);
        let percent = total
            .filter(|total| *total > 0)
            .map(|total| (self.done.saturating_mul(100) / total).min(100));
        if self.told == Some(percent) {
            return None;
        }
        self.told = Some(percent);
        Some(percent.map(|percent| percent as f64 / 100.0))
    }
}

/// Baixa, confere a assinatura e instala. No Windows o app fecha e o instalador o
/// abre de novo.
pub async fn install(app: &AppHandle) -> Result<()> {
    idle(app)?;
    if GATE.try_write().is_err() {
        return Err(working());
    }
    if TEST_BUILDS {
        return install_local(app).await;
    }
    let Some(mut update) = find(app).await? else {
        return Ok(());
    };
    update.timeout = Some(DOWNLOAD_LIMIT);
    let mut progress = Progress::default();
    let bytes = update
        .download(
            |chunk, total| {
                if let Some(fraction) = progress.add(chunk, total) {
                    let _ = app.emit("update-progress", fraction);
                }
            },
            || {},
        )
        .await
        .map_err(failed)?;
    // O download demora: algo pode ter começado no meio. Daqui até o app fechar,
    // nada novo começa.
    let _gate = GATE.try_write().map_err(|_| working())?;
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
    fn waits_for_what_is_using_logins_or_saves() {
        let doing = work().unwrap();
        assert!(GATE.try_write().is_err());
        drop(doing);
        let installing = GATE.try_write().unwrap();
        assert!(work().is_err());
        drop(installing);
    }

    #[test]
    fn reports_the_download_once_per_percent() {
        let mut progress = Progress::default();
        assert_eq!(progress.add(1, Some(1000)), Some(Some(0.0)));
        assert_eq!(progress.add(1, Some(1000)), None);
        assert_eq!(progress.add(8, Some(1000)), Some(Some(0.01)));
        assert_eq!(progress.add(5000, Some(1000)), Some(Some(1.0)));
        let mut unknown = Progress::default();
        assert_eq!(unknown.add(10, None), Some(None));
        assert_eq!(unknown.add(10, None), None);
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
