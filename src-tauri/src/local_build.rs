//! Builds da Arcádia Teste. Em vez do GitHub, ela procura numa pasta da Área de
//! Trabalho um instalador em partes, posto ali pelo mantenedor. Nada vai pela rede,
//! e as outras Arcádias nunca olham essa pasta.

use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};

use crate::error::{Error, Result};

pub const FOLDER: &str = "Arcadia-Teste-builds";
const MANIFEST: &str = "build.json";
/// Atualização sem perguntas, que abre o app de novo.
const INSTALLER_FLAGS: [&str; 3] = ["/P", "/R", "/UPDATE"];

#[derive(Deserialize)]
pub struct Build {
    /// O commit de onde a build saiu.
    pub build: String,
    sha256: String,
    parts: Vec<String>,
}

pub fn folder(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().desktop_dir()?.join(FOLDER))
}

/// A build da pasta, se for outra que não a que está rodando.
pub fn waiting(folder: &Path, running: &str) -> Option<Build> {
    let text = std::fs::read_to_string(folder.join(MANIFEST)).ok()?;
    let build: Build = serde_json::from_str(&text).ok()?;
    (!build.build.is_empty() && build.build != running).then_some(build)
}

/// Junta as partes em `target` e confere o resultado.
fn join(folder: &Path, build: &Build, target: &Path) -> Result<()> {
    let broken = || {
        Error::Action(
            "A build de teste está incompleta ou estragada. Peça para copiar de novo.".into(),
        )
    };
    let mut file = File::create(target)?;
    for part in &build.parts {
        // Só nomes de arquivo: nada de fora da pasta.
        let mut pieces = Path::new(part).components();
        if !matches!(
            (pieces.next(), pieces.next()),
            (Some(Component::Normal(_)), None)
        ) {
            return Err(broken());
        }
        let mut source = File::open(folder.join(part)).map_err(|_| broken())?;
        io::copy(&mut source, &mut file)?;
    }
    drop(file);
    let found: String = Sha256::digest(std::fs::read(target)?)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !found.eq_ignore_ascii_case(&build.sha256) {
        return Err(broken());
    }
    Ok(())
}

/// Monta o instalador e o abre. Quem chama fecha o app em seguida.
pub fn start(folder: &Path, build: &Build) -> Result<()> {
    let installer = std::env::temp_dir().join("arcadia-teste-build.exe");
    join(folder, build, &installer)?;
    Command::new(installer).args(INSTALLER_FLAGS).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, build: &str, sha256: &str, parts: &[&str]) {
        let manifest = serde_json::json!({"build": build, "sha256": sha256, "parts": parts});
        std::fs::write(folder.join(MANIFEST), manifest.to_string()).unwrap();
    }

    /// SHA-256 de "abcdef".
    const ABCDEF: &str = "bef57ec7f53a6d40beb640a780a639c83bc29ac8a9816f1fc6c5c6dcd93c4721";

    #[test]
    fn offers_only_another_build() {
        let dir = tempfile::tempdir().unwrap();
        assert!(waiting(dir.path(), "aaa").is_none());
        write(dir.path(), "aaa", ABCDEF, &[]);
        assert!(waiting(dir.path(), "aaa").is_none());
        assert_eq!(waiting(dir.path(), "bbb").unwrap().build, "aaa");
    }

    #[test]
    fn joins_the_parts_and_refuses_what_does_not_match() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("setup.exe");
        std::fs::write(dir.path().join("1"), "abc").unwrap();
        std::fs::write(dir.path().join("2"), "def").unwrap();
        write(dir.path(), "aaa", ABCDEF, &["1", "2"]);
        let build = waiting(dir.path(), "").unwrap();
        join(dir.path(), &build, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"abcdef");
        for parts in [&["2", "1"][..], &["1", "3"], &["../1", "2"]] {
            write(dir.path(), "aaa", ABCDEF, parts);
            let build = waiting(dir.path(), "").unwrap();
            assert!(join(dir.path(), &build, &target).is_err(), "{parts:?}");
        }
    }
}
