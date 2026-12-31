//! O `estado.json` e o instalador para voltar à develop.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::local_build;

pub const RETURN_FILE: &str = "Voltar para a develop.exe";
pub const INSTALLER: &str = "instalador.exe";
const STATE: &str = "estado.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Saved {
    /// A build da pasta que já foi instalada.
    pub folder_build: Option<String>,
    #[serde(rename = "return")]
    pub back: Option<Return>,
    pub pending: Option<Pending>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Return {
    pub commit: String,
    pub sha256: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Pending {
    pub number: u32,
    pub title: String,
    pub run_id: u64,
    pub requested_at: u64,
    pub ready: bool,
    pub commit: Option<String>,
    /// Pedido feito pelo app, que não se instala sozinho.
    pub auto: bool,
}

/// Ilegível ou ausente vale como vazio.
pub fn load(root: &Path) -> Saved {
    std::fs::read(root.join(STATE))
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

pub fn save(root: &Path, saved: &Saved) -> Result<()> {
    let text = serde_json::to_vec(saved).map_err(std::io::Error::from)?;
    write(&root.join(STATE), &text)
}

/// Grava ao lado e só então troca: nada fica pela metade.
pub fn write(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("parcial");
    std::fs::write(&partial, content)?;
    std::fs::rename(&partial, path)?;
    Ok(())
}

/// `commit` pode ser o SHA inteiro; o da build que roda é curto.
pub fn same_commit(commit: &str, running: &str) -> bool {
    !running.is_empty() && commit.starts_with(running)
}

/// O arquivo de volta existe e é o que foi anotado.
pub fn intact(folder: &Path, back: &Return) -> bool {
    std::fs::read(folder.join(RETURN_FILE))
        .is_ok_and(|bytes| local_build::sha256_hex(&bytes).eq_ignore_ascii_case(&back.sha256))
}

/// Garante o instalador da build que está rodando, juntando a da pasta se preciso.
pub fn ensure_return(root: &Path, folder: &Path, running: &str) -> Result<bool> {
    let mut saved = load(root);
    if let Some(back) = &saved.back
        && same_commit(&back.commit, running)
        && intact(folder, back)
    {
        return Ok(true);
    }
    let Some(build) =
        local_build::manifest(folder).filter(|build| same_commit(&build.build, running))
    else {
        return Ok(false);
    };
    let target = folder.join(RETURN_FILE);
    let partial = target.with_extension("parcial");
    if local_build::join(folder, &build, &partial).is_err() {
        let _ = std::fs::remove_file(&partial);
        return Ok(false);
    }
    std::fs::rename(&partial, &target)?;
    saved.back = Some(Return {
        commit: running.to_owned(),
        sha256: build.sha256.to_lowercase(),
    });
    save(root, &saved)?;
    Ok(true)
}
