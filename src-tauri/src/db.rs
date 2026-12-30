//! Abertura do SQLite e migrações.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::Connection;

use crate::error::{Error, Result};

/// A posição na lista é a versão do banco (`user_version`). Nunca edite uma
/// migração já publicada: acrescente outra no fim.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_artes.sql"),
    include_str!("../migrations/0003_importacao.sql"),
    include_str!("../migrations/0004_capas_steam.sql"),
    include_str!("../migrations/0005_versoes.sql"),
    include_str!("../migrations/0006_metadados.sql"),
    include_str!("../migrations/0007_jogar.sql"),
    include_str!("../migrations/0008_v2.sql"),
    include_str!("../migrations/0009_lojas.sql"),
    include_str!("../migrations/0010_familia.sql"),
    include_str!("../migrations/0011_consertos.sql"),
    include_str!("../migrations/0012_igdb_v2.sql"),
    include_str!("../migrations/0013_avaliacao.sql"),
    include_str!("../migrations/0014_pasta_reusada.sql"),
    include_str!("../migrations/0015_importar.sql"),
    include_str!("../migrations/0016_mods.sql"),
];
pub const SUPPORTED: u32 = MIGRATIONS.len() as u32;

/// O SHA-256 de cada migração, em ordem, para saber se um banco ainda serve.
pub fn migration_hashes() -> Vec<String> {
    MIGRATIONS
        .iter()
        // O fim de linha muda com a máquina que compilou.
        .map(|sql| crate::local_build::sha256_hex(sql.replace("\r\n", "\n").as_bytes()))
        .collect()
}

pub struct Database {
    conn: Mutex<Connection>,
    pub path: PathBuf,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Desligadas durante a migração: refazer uma tabela apagaria em cascata
        // as linhas que apontam para ela.
        conn.pragma_update(None, "foreign_keys", false)?;
        // Uma versão nova pode mudar o banco, e as antigas não abrem o que ela gravou.
        // Sem a cópia a Arcádia abre assim mesmo: cada migração é uma transação.
        if let Err(e) = keep_before_migrating(&conn, path) {
            crate::logs::error("cópia do banco antes de atualizar", &e.to_string());
        }
        migrate(&mut conn)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: path.to_owned(),
        })
    }

    /// Apaga o banco que estiver no caminho e começa outro.
    pub fn open_fresh(path: &Path) -> Result<Self> {
        for suffix in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Self::open(path)
    }

    /// Um pânico em outro comando não deixa a conexão inválida: a transação
    /// aberta por ele é desfeita quando sai de escopo.
    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub fn schema_version(conn: &Connection) -> Result<u32> {
    Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

/// Pasta, ao lado do banco, com as cópias de antes de cada atualização.
const COPIES: &str = "copias";
/// Quantas cópias ficam.
const KEEP_COPIES: usize = 3;

/// Se o banco é de uma versão anterior, guarda como ele está em
/// `copias/arcadia-v<versão do banco>.db`. Banco novo ou já atualizado não gera cópia.
fn keep_before_migrating(conn: &Connection, path: &Path) -> Result<()> {
    let current = schema_version(conn)?;
    if current == 0 || current >= SUPPORTED {
        return Ok(());
    }
    let dir = path.with_file_name(COPIES);
    std::fs::create_dir_all(&dir)?;
    let copy = dir.join(format!("arcadia-v{current}.db"));
    // Grava ao lado e só então troca: uma cópia pela metade não apaga a anterior.
    let partial = copy.with_extension("parcial");
    let _ = std::fs::remove_file(&partial);
    // Diferente de copiar o arquivo, `VACUUM INTO` inclui o que ainda está no WAL.
    conn.execute("VACUUM INTO ?1", [partial.to_string_lossy()])?;
    std::fs::rename(&partial, &copy)?;

    let mut copies: Vec<(u32, PathBuf)> = std::fs::read_dir(&dir)?
        .filter_map(|entry| {
            let file = entry.ok()?.path();
            let name = file.file_name()?.to_str()?;
            let version = name.strip_prefix("arcadia-v")?.strip_suffix(".db")?;
            Some((version.parse().ok()?, file))
        })
        .collect();
    copies.sort();
    let old = copies.len().saturating_sub(KEEP_COPIES);
    for (_, file) in copies.into_iter().take(old) {
        std::fs::remove_file(file)?;
    }
    Ok(())
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let current = schema_version(conn)?;
    if current > SUPPORTED {
        return Err(Error::DatabaseTooNew {
            found: current,
            supported: SUPPORTED,
        });
    }
    for (version, sql) in (1..).zip(MIGRATIONS).skip(current as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um banco parado numa versão anterior do esquema, com um dado dentro.
    fn old_database(path: &Path, version: u32) {
        let mut conn = Connection::open(path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        for (number, sql) in (1..=version).zip(MIGRATIONS) {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            tx.pragma_update(None, "user_version", number).unwrap();
            tx.commit().unwrap();
        }
        conn.execute_batch("CREATE TABLE marca (texto TEXT); INSERT INTO marca VALUES ('antes')")
            .unwrap();
    }

    #[test]
    fn keeps_the_old_database_before_migrating() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("arcadia.db");
        old_database(&path, SUPPORTED - 1);

        drop(Database::open(&path).unwrap());

        let copy = dir
            .path()
            .join(format!("copias/arcadia-v{}.db", SUPPORTED - 1));
        let conn = Connection::open(copy).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), SUPPORTED - 1);
        let text: String = conn
            .query_row("SELECT texto FROM marca", [], |row| row.get(0))
            .unwrap();
        assert_eq!(text, "antes");
    }

    #[test]
    fn new_or_current_database_needs_no_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("arcadia.db");
        drop(Database::open(&path).unwrap());
        drop(Database::open(&path).unwrap());
        assert!(!dir.path().join(COPIES).exists());
    }

    #[test]
    fn only_the_last_copies_stay() {
        let dir = tempfile::tempdir().unwrap();
        let copies = dir.path().join(COPIES);
        std::fs::create_dir_all(&copies).unwrap();
        for version in [2, 3, 4] {
            std::fs::write(copies.join(format!("arcadia-v{version}.db")), "").unwrap();
        }
        let path = dir.path().join("arcadia.db");
        old_database(&path, SUPPORTED - 1);

        drop(Database::open(&path).unwrap());

        assert!(!copies.join("arcadia-v2.db").exists());
        assert!(copies.join("arcadia-v3.db").exists());
        assert!(
            copies
                .join(format!("arcadia-v{}.db", SUPPORTED - 1))
                .exists()
        );
    }

    #[test]
    fn migrates_once_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("José Conceição").join("arcadia.db");
        for _ in 0..2 {
            let db = Database::open(&path).unwrap();
            assert_eq!(schema_version(&db.lock()).unwrap(), SUPPORTED);
        }
        let db = Database::open(&path).unwrap();
        let conn = db.lock();
        for table in [
            "games",
            "copies",
            "accounts",
            "play_sessions",
            "downloads",
            "metadata_cache",
            "settings",
            "games_fts",
        ] {
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or_else(|e| panic!("{table}: {e}"));
        }
    }

    #[test]
    fn rebuilding_the_store_tables_keeps_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("arcadia.db");
        {
            // Um banco da 0.6.0.
            let conn = Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..7] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 7).unwrap();
            conn.execute_batch(
                "INSERT INTO accounts (id, store, external_id) VALUES (1,'gog','a');
                 INSERT INTO games (id, title, title_normalized) VALUES (1,'A','a');
                 INSERT INTO copies (id, game_id, account_id, store, store_game_id, installed)
                     VALUES (5,1,1,'gog','9',1);
                 INSERT INTO play_sessions (copy_id, started_at) VALUES (5,'2026-01-01 00:00:00');",
            )
            .unwrap();
        }
        let db = Database::open(&path).unwrap();
        let conn = db.lock();
        let kept: (i64, i64) = conn
            .query_row(
                "SELECT c.id, (SELECT count(*) FROM play_sessions) FROM copies c WHERE installed",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(kept, (5, 1));
        let broken = conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap();
        assert!(!broken);
        conn.execute_batch("INSERT INTO accounts (store, external_id) VALUES ('itch','x')")
            .unwrap();
        // A cascata voltou a valer.
        conn.execute("DELETE FROM accounts WHERE store = 'gog'", [])
            .unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM copies", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn refuses_a_newer_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("arcadia.db");
        Database::open(&path)
            .unwrap()
            .lock()
            .pragma_update(None, "user_version", 999)
            .unwrap();
        assert!(matches!(
            Database::open(&path),
            Err(Error::DatabaseTooNew { found: 999, .. })
        ));
    }
}
