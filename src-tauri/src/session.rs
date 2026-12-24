//! Login das CLIs. Elas guardam os tokens em arquivos na própria pasta, então a
//! Arcádia só deixa esses arquivos no disco enquanto a CLI roda: antes vêm do
//! cofre do sistema, depois voltam para ele e são apagados.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base64::prelude::{BASE64_STANDARD, Engine};
use tauri::AppHandle;
use tokio::sync::{Mutex, MutexGuard, RwLockReadGuard};

use crate::credentials::{self, SystemVault, Vault};
use crate::error::{Error, Result};
use crate::tools::Tool;

/// Caminho relativo à pasta da CLI e conteúdo.
type Files = BTreeMap<String, Vec<u8>>;

/// Uma chamada com login por CLI de cada vez: elas renovam e regravam o token.
static LOCKS: [Mutex<()>; 3] = [const { Mutex::const_new(()) }; 3];

pub const GOGDL_AUTH: &str = "auth.json";
pub const LEGENDARY_USER: &str = "user.json";
pub const NILE_USER: &str = "nile/current_user.json";

fn key(tool: Tool) -> String {
    format!("session.{}", tool.name())
}

fn secret_paths(tool: Tool, dir: &Path) -> Result<Vec<String>> {
    let mut paths = match tool {
        Tool::Legendary => vec![LEGENDARY_USER.to_owned()],
        Tool::Gogdl => vec![GOGDL_AUTH.to_owned()],
        Tool::Nile => vec![NILE_USER.to_owned()],
    };
    // O Nile cifra os tokens, mas com o id do usuário, que fica ao lado.
    if tool == Tool::Nile && dir.join("nile").is_dir() {
        for entry in std::fs::read_dir(dir.join("nile"))? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if name.ends_with(".enc") {
                paths.push(format!("nile/{name}"));
            }
        }
    }
    paths.retain(|path| dir.join(path).is_file());
    Ok(paths)
}

fn load(vault: &impl Vault, tool: Tool) -> Result<Files> {
    let Some(text) = credentials::load(vault, &key(tool))? else {
        return Ok(Files::new());
    };
    let encoded: BTreeMap<String, String> =
        serde_json::from_str(&text).map_err(|_| Error::CorruptCredential)?;
    encoded
        .into_iter()
        .map(|(path, data)| {
            let data = BASE64_STANDARD
                .decode(data)
                .map_err(|_| Error::CorruptCredential)?;
            Ok((path, data))
        })
        .collect()
}

/// Leva os arquivos de login para o cofre e apaga do disco, mesmo se o cofre falhar.
fn store(vault: &impl Vault, tool: Tool, dir: &Path) -> Result<()> {
    let mut files = Files::new();
    for path in secret_paths(tool, dir)? {
        files.insert(path.clone(), std::fs::read(dir.join(&path))?);
    }
    if files.is_empty() {
        return Ok(());
    }
    let encoded: BTreeMap<_, _> = files
        .iter()
        .map(|(path, data)| (path, BASE64_STANDARD.encode(data)))
        .collect();
    let saved = credentials::save(vault, &key(tool), &serde_json::json!(encoded).to_string());
    for path in files.keys() {
        std::fs::remove_file(dir.join(path))?;
    }
    saved
}

fn unpack(vault: &impl Vault, tool: Tool, dir: &Path) -> Result<()> {
    // Sobras de uma execução interrompida são mais novas que o cofre.
    store(vault, tool, dir)?;
    for (path, data) in load(vault, tool)? {
        let path = dir.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, data)?;
    }
    Ok(())
}

pub struct Session {
    tool: Tool,
    dir: PathBuf,
    open: bool,
    _lock: MutexGuard<'static, ()>,
    /// Só solta depois que o login saiu do disco.
    _work: RwLockReadGuard<'static, ()>,
}

impl Session {
    pub async fn open(tool: Tool, dir: PathBuf) -> Result<Self> {
        Self::unlock(tool, dir, LOCKS[tool as usize].lock().await)
    }

    /// `None` se a CLI estiver ocupada, como num download.
    pub fn try_open(tool: Tool, dir: PathBuf) -> Result<Option<Self>> {
        match LOCKS[tool as usize].try_lock() {
            Ok(lock) => Self::unlock(tool, dir, lock).map(Some),
            Err(_) => Ok(None),
        }
    }

    fn unlock(tool: Tool, dir: PathBuf, lock: MutexGuard<'static, ()>) -> Result<Self> {
        // Criada antes de desempacotar, para limpar o que sair pela metade.
        let session = Self {
            tool,
            dir,
            open: true,
            _lock: lock,
            _work: crate::update::work()?,
        };
        unpack(&SystemVault, tool, &session.dir)?;
        Ok(session)
    }

    pub fn close(mut self) -> Result<()> {
        self.open = false;
        store(&SystemVault, self.tool, &self.dir)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.open {
            let _ = store(&SystemVault, self.tool, &self.dir);
        }
    }
}

/// Lê um arquivo de login direto do cofre.
pub fn read(tool: Tool, path: &str) -> Result<Option<Vec<u8>>> {
    Ok(load(&SystemVault, tool)?.remove(path))
}

/// Esquece o login e o que a CLI guardou da biblioteca dessa conta.
pub async fn clear(app: &AppHandle, tool: Tool) -> Result<()> {
    let dir = tool.config_dir(app)?;
    let _lock = LOCKS[tool as usize].lock().await;
    let mut paths = secret_paths(tool, &dir)?;
    if tool == Tool::Nile {
        paths.extend(["nile/library.json".into(), "nile/syncpoint.raw".into()]);
    }
    for path in paths {
        match std::fs::remove_file(dir.join(path)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    credentials::delete(&SystemVault, &key(tool))
}

/// Ao abrir o app: guarda logins que ficaram no disco se ele fechou no meio de
/// uma chamada.
pub fn recover(app: &AppHandle) {
    for tool in Tool::ALL {
        if let Ok(dir) = tool.config_dir(app) {
            let _ = store(&SystemVault, tool, &dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::tests::MemoryVault;

    #[test]
    fn keeps_logins_in_the_vault() {
        let dir = tempfile::tempdir().unwrap();
        let (vault, dir) = (MemoryVault::default(), dir.path());
        let token = vec![0xff; 6000];
        std::fs::create_dir(dir.join("nile")).unwrap();
        std::fs::write(dir.join(NILE_USER), "{}").unwrap();
        std::fs::write(dir.join("nile/abc.enc"), &token).unwrap();
        std::fs::write(dir.join("nile/library.json"), "[]").unwrap();

        store(&vault, Tool::Nile, dir).unwrap();
        assert!(!dir.join("nile/abc.enc").exists() && !dir.join(NILE_USER).exists());
        assert!(dir.join("nile/library.json").exists());

        unpack(&vault, Tool::Nile, dir).unwrap();
        assert_eq!(std::fs::read(dir.join("nile/abc.enc")).unwrap(), token);

        // O token renovado, ainda no disco, vence o do cofre.
        std::fs::write(dir.join("nile/abc.enc"), "novo").unwrap();
        unpack(&vault, Tool::Nile, dir).unwrap();
        assert_eq!(std::fs::read(dir.join("nile/abc.enc")).unwrap(), b"novo");

        assert!(load(&vault, Tool::Legendary).unwrap().is_empty());
        unpack(&vault, Tool::Legendary, dir).unwrap();
        assert!(!dir.join(LEGENDARY_USER).exists());
    }
}
