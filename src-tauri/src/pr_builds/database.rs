//! O banco de cada PR: uma cópia do `arcadia.db`, que nunca é gravado por aqui.

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::db::{self, Database};
use crate::error::{Error, Result};

const FILE: &str = "arcadia.db";
const LIST: &str = "migracoes.json";

/// Abre o banco do PR, em `<root>/bancos/<N>`. O segundo valor diz que a cópia
/// anterior foi descartada porque as migrações do PR mudaram.
pub fn open(
    root: &Path,
    source: &Path,
    number: u32,
    migrations: &[String],
) -> Result<(Database, bool)> {
    let dir = root.join("bancos").join(number.to_string());
    let path = dir.join(FILE);
    let list = dir.join(LIST);
    let mut recreated = false;
    if path.exists() {
        let recorded: Option<Vec<String>> = std::fs::read(&list)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok());
        if !recorded.is_some_and(|recorded| migrations.starts_with(&recorded)) {
            std::fs::remove_dir_all(&dir)?;
            recreated = true;
        }
    }
    let fresh = !path.exists();
    std::fs::create_dir_all(&dir)?;
    let partial = dir.join("arcadia.parcial");
    if fresh {
        // Restos de outra tentativa não podem se juntar ao banco novo.
        for name in ["arcadia.parcial", "arcadia.db-wal", "arcadia.db-shm"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
        if source.exists()
            && let Err(e) = copy(source, &partial)
        {
            if matches!(e, Error::DatabaseTooNew { .. }) {
                std::fs::remove_dir_all(&dir)?;
            }
            return Err(e);
        }
    }
    // Antes de migrar, e antes de a cópia aparecer com o nome final.
    let text = serde_json::to_vec(migrations).map_err(std::io::Error::from)?;
    std::fs::write(&list, text)?;
    if partial.exists() {
        std::fs::rename(&partial, &path)?;
    }
    Ok((Database::open(&path)?, recreated))
}

fn copy(source: &Path, target: &Path) -> Result<()> {
    // Só leitura: fechar não pode mexer na origem. `VACUUM INTO` inclui o WAL.
    let origin = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    origin.execute("VACUUM INTO ?1", [target.to_string_lossy()])?;
    drop(origin);

    let conn = Connection::open(target)?;
    let found = db::schema_version(&conn)?;
    if found > db::SUPPORTED {
        return Err(Error::DatabaseTooNew {
            found,
            supported: db::SUPPORTED,
        });
    }
    // Um download da cópia não pode recomeçar sozinho por cima do da develop.
    let has_downloads: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'downloads')",
        [],
        |row| row.get(0),
    )?;
    if has_downloads {
        conn.execute(
            "UPDATE downloads SET state = 'paused' WHERE state IN ('queued', 'running')",
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn note(db: &Database, text: &str) {
        db.lock()
            .execute("INSERT INTO marca VALUES (?1)", [text])
            .unwrap();
    }

    fn notes(conn: &Connection) -> Vec<String> {
        let mut query = conn
            .prepare("SELECT texto FROM marca ORDER BY rowid")
            .unwrap();
        query
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|text| text.unwrap())
            .collect()
    }

    fn develop(path: &Path) -> Database {
        let db = Database::open(path).unwrap();
        db.lock()
            .execute_batch("CREATE TABLE marca (texto TEXT); INSERT INTO marca VALUES ('antes')")
            .unwrap();
        db
    }

    #[test]
    fn each_pr_has_its_own_copy() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join(FILE);
        drop(develop(&source));
        let before = std::fs::read(&source).unwrap();
        let v = list(&["a", "b"]);

        let (db, recreated) = open(dir.path(), &source, 36, &v).unwrap();
        assert!(!recreated);
        assert_eq!(notes(&db.lock()), ["antes"]);
        note(&db, "do 36");
        drop(db);
        let (db, recreated) = open(dir.path(), &source, 36, &v).unwrap();
        assert!(!recreated);
        assert_eq!(notes(&db.lock()), ["antes", "do 36"]);
        drop(db);

        let (other, _) = open(dir.path(), &source, 37, &v).unwrap();
        assert_eq!(notes(&other.lock()), ["antes"]);
        assert_eq!(std::fs::read(&source).unwrap(), before);
    }

    #[test]
    fn changed_migrations_redo_the_copy() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join(FILE);
        drop(develop(&source));
        let start = list(&["a", "b"]);
        let (db, _) = open(dir.path(), &source, 36, &start).unwrap();
        note(&db, "do 36");
        drop(db);

        let (db, recreated) = open(dir.path(), &source, 36, &list(&["a", "b", "c"])).unwrap();
        assert!(!recreated);
        assert_eq!(notes(&db.lock()), ["antes", "do 36"]);
        drop(db);

        // Última trocada, e depois renumerada.
        for changed in [list(&["a", "b", "x"]), list(&["a", "b", "novo", "x"])] {
            let (db, recreated) = open(dir.path(), &source, 36, &changed).unwrap();
            assert!(recreated, "{changed:?}");
            assert_eq!(notes(&db.lock()), ["antes"]);
            note(&db, "do 36");
        }

        std::fs::write(dir.path().join("bancos/36").join(LIST), "ilegível").unwrap();
        let (_, recreated) = open(dir.path(), &source, 36, &start).unwrap();
        assert!(recreated);
    }

    #[test]
    fn copies_what_is_still_in_the_wal_and_pauses_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join(FILE);
        let open_develop = develop(&source);
        note(&open_develop, "no wal");
        open_develop
            .lock()
            .execute_batch(
                "PRAGMA foreign_keys = OFF;
                 CREATE TABLE downloads_teste AS SELECT 1;
                 DROP TABLE downloads;
                 CREATE TABLE downloads (state TEXT);
                 INSERT INTO downloads VALUES ('queued'), ('running'), ('done')",
            )
            .unwrap();
        assert!(dir.path().join("arcadia.db-wal").metadata().unwrap().len() > 0);

        let (db, _) = open(dir.path(), &source, 36, &[]).unwrap();
        assert_eq!(notes(&db.lock()), ["antes", "no wal"]);
        let states: String = db
            .lock()
            .query_row("SELECT group_concat(state) FROM downloads", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(states, "paused,paused,done");
    }

    #[test]
    fn starts_empty_without_a_source_and_refuses_a_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join(FILE);
        let (db, _) = open(dir.path(), &source, 36, &[]).unwrap();
        assert_eq!(db::schema_version(&db.lock()).unwrap(), db::SUPPORTED);
        assert!(!source.exists());
        drop(db);

        drop(develop(&source));
        Connection::open(&source)
            .unwrap()
            .pragma_update(None, "user_version", 999)
            .unwrap();
        assert!(matches!(
            open(dir.path(), &source, 37, &[]),
            Err(Error::DatabaseTooNew { found: 999, .. })
        ));
        assert!(!dir.path().join("bancos/37").exists());
    }
}
