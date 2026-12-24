//! Cópia dos saves cada vez que um jogo fecha. Guarda as últimas de cada cópia do
//! jogo e pula quando nada mudou.

use std::path::{Path, PathBuf};

use md5::{Digest, Md5};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::error::{Error, Result};
use crate::saves::{self, expand, file_name, keep, put_back, size_of, stamp};
use crate::{settings, update};

/// Quantas cópias ficam de cada jogo.
const KEEP: usize = 5;
/// Acima disso a cópia automática não é feita: disco cheio incomoda mais.
const AUTOMATIC_LIMIT: i64 = 500 << 20;
const HASH: &str = "hash.txt";

#[derive(Debug, PartialEq, Serialize)]
pub struct Backup {
    /// Segundos desde 1970: também é o nome da pasta.
    pub id: u64,
    pub bytes: i64,
    /// Guardada ao arquivar o jogo, com as configurações.
    pub archived: bool,
}

fn action(message: impl Into<String>) -> Error {
    Error::Action(message.into())
}

fn root(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_data_dir()?.join("saves-automaticos"))
}

fn folder(root: &Path, copy: &saves::Copy) -> PathBuf {
    root.join(file_name(&copy.group)).join(format!(
        "{}-{}",
        copy.store.as_str(),
        file_name(&copy.id)
    ))
}

/// Resumo do nome e do conteúdo de tudo o que há nos caminhos.
fn digest(paths: &[PathBuf]) -> Result<String> {
    fn add(hash: &mut Md5, path: &Path) -> Result<()> {
        hash.update(path.to_string_lossy().as_bytes());
        if path.is_dir() {
            let mut children = std::fs::read_dir(path)?
                .map(|entry| entry.map(|e| e.path()))
                .collect::<std::io::Result<Vec<_>>>()?;
            children.sort();
            for child in children {
                add(hash, &child)?;
            }
        } else {
            let mut file = std::fs::File::open(path)?;
            hash.update(file.metadata()?.len().to_le_bytes());
            std::io::copy(&mut file, &mut Writer(hash))?;
        }
        Ok(())
    }
    struct Writer<'a>(&'a mut Md5);
    impl std::io::Write for Writer<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut hash = Md5::new();
    for path in paths {
        add(&mut hash, path)?;
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Da mais nova para a mais antiga. Pastas pela metade não têm número no nome.
fn list_in(dir: &Path) -> Vec<Backup> {
    let mut found: Vec<Backup> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_str()?.parse().ok()?;
            Some(Backup {
                id,
                bytes: size_of(&entry.path()),
                archived: false,
            })
        })
        .collect();
    found.sort_by_key(|backup| std::cmp::Reverse(backup.id));
    found
}

/// Guarda os caminhos em `dir/<now>`. `false` quando a última cópia já é igual.
fn store(paths: &[PathBuf], dir: &Path, now: u64) -> Result<bool> {
    let hash = digest(paths)?;
    let newest = list_in(dir).into_iter().next();
    if let Some(last) = &newest
        && std::fs::read_to_string(dir.join(last.id.to_string()).join(HASH))
            .is_ok_and(|old| old == hash)
    {
        return Ok(false);
    }
    // Só ganha o nome definitivo depois de completa.
    let partial = dir.join("incompleta");
    if partial.exists() {
        std::fs::remove_dir_all(&partial)?;
    }
    keep(paths, &partial)?;
    std::fs::write(partial.join(HASH), hash)?;
    let id = newest.map_or(now, |last| now.max(last.id + 1));
    std::fs::rename(&partial, dir.join(id.to_string()))?;
    for old in list_in(dir).into_iter().skip(KEEP) {
        std::fs::remove_dir_all(dir.join(old.id.to_string()))?;
    }
    Ok(true)
}

/// `false` quando nada mudou desde a última cópia.
async fn make(app: &AppHandle, copy_id: i64, automatic: bool) -> Result<bool> {
    let _work = update::work()?;
    let copy = saves::copy(&app.state::<Database>().lock(), copy_id)?;
    let patterns = saves::locations(app, &copy, true).await?;
    let dir = folder(&root(app)?, &copy);
    tauri::async_runtime::spawn_blocking(move || {
        let mut paths: Vec<PathBuf> = patterns.iter().flat_map(|p| expand(p)).collect();
        paths.sort();
        paths.dedup();
        if paths.is_empty() {
            // Um jogo recém-aberto pode ainda não ter salvo: sozinho, não é erro.
            if automatic {
                return Ok(false);
            }
            return Err(action("não achei saves deste jogo neste PC"));
        }
        let bytes: i64 = paths.iter().map(|path| size_of(path)).sum();
        if automatic && bytes > AUTOMATIC_LIMIT {
            return Err(action(format!(
                "os saves ocupam {} MB, demais para a cópia automática",
                bytes >> 20
            )));
        }
        store(&paths, &dir, stamp())
    })
    .await?
}

/// Ao fechar um jogo. O chamador só registra a falha: não há o que a pessoa faça.
pub async fn after_session(app: &AppHandle, copy_id: i64) -> Result<()> {
    if settings::backups(&app.state::<Database>().lock())? {
        make(app, copy_id, true).await?;
    }
    Ok(())
}

pub async fn now(app: &AppHandle, copy_id: i64) -> Result<String> {
    Ok(if make(app, copy_id, false).await? {
        "Saves guardados.".into()
    } else {
        "Os saves não mudaram desde a última cópia.".into()
    })
}

pub fn list(app: &AppHandle, copy_id: i64) -> Result<Vec<Backup>> {
    let copy = saves::copy(&app.state::<Database>().lock(), copy_id)?;
    let mut found = list_in(&folder(&root(app)?, &copy));
    if let Some((id, bytes)) = saves::archived(app, &copy)? {
        found.push(Backup {
            id,
            bytes,
            archived: true,
        });
        found.sort_by_key(|backup| std::cmp::Reverse(backup.id));
    }
    Ok(found)
}

/// Volta os saves a uma das cópias. Os atuais são guardados antes, em `backups`.
pub async fn restore(app: &AppHandle, copy_id: i64, id: u64) -> Result<String> {
    let _work = update::work()?;
    let copy = saves::copy(&app.state::<Database>().lock(), copy_id)?;
    let from = folder(&root(app)?, &copy).join(id.to_string());
    let current = app
        .path()
        .app_data_dir()?
        .join("backups")
        .join(stamp().to_string());
    let count =
        tauri::async_runtime::spawn_blocking(move || put_back(&from, &current, true)).await??;
    Ok(format!(
        "{count} {} de volta. Os saves que estavam no lugar foram guardados na pasta de dados.",
        if count == 1 { "item" } else { "itens" }
    ))
}

/// Quanto todas as cópias automáticas ocupam.
pub fn size(app: &AppHandle) -> Result<i64> {
    Ok(size_of(&root(app)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_equal_saves_and_keeps_the_last_ones() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("jogo/save");
        std::fs::create_dir_all(&save).unwrap();
        let paths = [save.clone()];
        let into = dir.path().join("copias");
        for n in 0..7 {
            std::fs::write(save.join("a.sav"), n.to_string()).unwrap();
            assert!(store(&paths, &into, 100).unwrap());
            assert!(!store(&paths, &into, 100).unwrap());
        }
        let ids: Vec<u64> = list_in(&into).iter().map(|b| b.id).collect();
        assert_eq!(ids, [106, 105, 104, 103, 102]);

        // O arquivo criado depois da cópia não pode sobrar.
        std::fs::write(save.join("b.sav"), "novo").unwrap();
        let current = dir.path().join("atual");
        put_back(&into.join("103"), &current, true).unwrap();
        assert_eq!(std::fs::read_to_string(save.join("a.sav")).unwrap(), "3");
        assert!(!save.join("b.sav").exists());
        assert!(current.join("0/save/b.sav").is_file());
    }

    #[test]
    fn notices_a_renamed_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), "x").unwrap();
        let paths = [dir.path().to_owned()];
        let before = digest(&paths).unwrap();
        std::fs::rename(dir.path().join("a"), dir.path().join("b")).unwrap();
        assert_ne!(before, digest(&paths).unwrap());
    }
}
