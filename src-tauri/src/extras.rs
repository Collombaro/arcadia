//! O que não vem de loja nenhuma: jogos que sumiram, chaves guardadas e gastos.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::credentials::{self, Vault};
use crate::error::{Error, Result};
use crate::library::{self, normalize_title};

/// Com quantos dias de antecedência uma chave é avisada.
const EXPIRING_DAYS: i64 = 30;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    id: i64,
    store: String,
    title: String,
    removed_at: String,
    seen: bool,
}

pub fn removed(conn: &Connection) -> Result<Vec<Removed>> {
    let mut stmt = conn.prepare(
        "SELECT id, store, title, removed_at, seen FROM removed ORDER BY removed_at DESC, id DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(Removed {
            id: row.get(0)?,
            store: row.get(1)?,
            title: row.get(2)?,
            removed_at: row.get(3)?,
            seen: row.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn mark_seen(conn: &Connection) -> Result<()> {
    conn.execute("UPDATE removed SET seen = 1", [])?;
    Ok(())
}

pub fn forget(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM removed WHERE id = ?1", [id])?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct NewKey {
    pub title: String,
    pub store: String,
    pub origin: String,
    /// AAAA-MM-DD.
    pub expires: Option<String>,
    pub code: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    id: i64,
    title: String,
    store: String,
    origin: String,
    expires: Option<String>,
    redeemed: bool,
    /// Vence em menos de um mês e ainda não foi usada.
    expiring: bool,
    expired: bool,
    /// Já existe um jogo com este nome na biblioteca.
    owned: bool,
    /// A Arcádia sabe onde esta loja recebe a chave.
    redeemable: bool,
    /// Não com este nome, mas outra edição ou um nome parecido.
    similar: Option<String>,
}

/// Onde cada loja recebe uma chave. O nome é o que a pessoa escreveu.
pub fn redeem_page(store: &str) -> Option<&'static str> {
    let store = store.to_lowercase();
    [
        (
            "steam",
            "https://store.steampowered.com/account/registerkey",
        ),
        ("gog", "https://www.gog.com/redeem"),
        ("epic", "https://store.epicgames.com/redeem"),
        ("amazon", "https://gaming.amazon.com/home"),
        ("prime", "https://gaming.amazon.com/home"),
        ("itch", "https://itch.io/my-purchases"),
    ]
    .into_iter()
    .find(|(name, _)| store.contains(name))
    .map(|(_, page)| page)
}

fn key_name(id: i64) -> String {
    format!("key.{id}")
}

pub fn add_key(conn: &Connection, vault: &impl Vault, key: &NewKey) -> Result<()> {
    let (title, code) = (key.title.trim(), key.code.trim());
    if title.is_empty() || code.is_empty() {
        return Err(Error::Action("Preencha o nome do jogo e a chave.".into()));
    }
    conn.execute(
        "INSERT INTO game_keys (title, store, origin, expires) VALUES (?1, ?2, ?3, ?4)",
        (
            title,
            key.store.trim(),
            key.origin.trim(),
            key.expires.as_deref().filter(|d| !d.is_empty()),
        ),
    )?;
    let id = conn.last_insert_rowid();
    // Sem cofre não há chave: melhor não deixar a linha vazia para trás.
    if let Err(e) = credentials::save(vault, &key_name(id), code) {
        conn.execute("DELETE FROM game_keys WHERE id = ?1", [id])?;
        return Err(e);
    }
    Ok(())
}

pub fn keys(conn: &Connection) -> Result<Vec<Key>> {
    let mut stmt = conn.prepare(
        "SELECT id, title, store, origin, expires, redeemed,
                NOT redeemed AND expires >= date('now') AND expires <= date('now', ?1),
                NOT redeemed AND expires < date('now')
           FROM game_keys
          ORDER BY redeemed, expires IS NULL, expires, title",
    )?;
    let rows = stmt.query_map([format!("+{EXPIRING_DAYS} days")], |row| {
        Ok(Key {
            id: row.get(0)?,
            title: row.get(1)?,
            store: row.get(2)?,
            origin: row.get(3)?,
            expires: row.get(4)?,
            redeemed: row.get(5)?,
            expiring: row.get::<_, Option<bool>>(6)?.unwrap_or(false),
            expired: row.get::<_, Option<bool>>(7)?.unwrap_or(false),
            owned: false,
            redeemable: redeem_page(&row.get::<_, String>(2)?).is_some(),
            similar: None,
        })
    })?;
    let mut keys: Vec<Key> = rows.collect::<rusqlite::Result<_>>()?;
    for key in &mut keys {
        let found = library::owned(conn, &key.title)?;
        let name = key.title.trim().to_lowercase();
        key.owned = found.same.iter().any(|c| c.title.to_lowercase() == name);
        if !key.owned {
            key.similar = found
                .same
                .into_iter()
                .chain(found.similar)
                .next()
                .map(|c| c.title);
        }
    }
    Ok(keys)
}

pub fn key_code(vault: &impl Vault, id: i64) -> Result<String> {
    credentials::load(vault, &key_name(id))?
        .ok_or_else(|| Error::Action("A chave não está mais no cofre.".into()))
}

pub fn set_redeemed(conn: &Connection, id: i64, redeemed: bool) -> Result<()> {
    conn.execute(
        "UPDATE game_keys SET redeemed = ?2 WHERE id = ?1",
        (id, redeemed),
    )?;
    Ok(())
}

pub fn delete_key(conn: &Connection, vault: &impl Vault, id: i64) -> Result<()> {
    credentials::delete(vault, &key_name(id))?;
    conn.execute("DELETE FROM game_keys WHERE id = ?1", [id])?;
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Purchase {
    id: i64,
    title: String,
    store: String,
    cents: i64,
    bought: Option<String>,
    /// `None` quando o jogo não está na biblioteca ou nunca foi jogado.
    cents_per_hour: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spending {
    total_cents: i64,
    purchases: Vec<Purchase>,
}

pub fn add_purchase(
    conn: &Connection,
    title: &str,
    store: &str,
    cents: i64,
    bought: Option<&str>,
) -> Result<()> {
    if title.trim().is_empty() || cents < 0 {
        return Err(Error::Action("Preencha o nome do jogo e o valor.".into()));
    }
    conn.execute(
        "INSERT INTO purchases (title, store, cents, bought) VALUES (?1, ?2, ?3, ?4)",
        (
            title.trim(),
            store.trim(),
            cents,
            bought.filter(|d| !d.is_empty()),
        ),
    )?;
    Ok(())
}

pub fn delete_purchase(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM purchases WHERE id = ?1", [id])?;
    Ok(())
}

/// Minutos jogados por nome de jogo.
fn played(conn: &Connection) -> Result<HashMap<String, i64>> {
    Ok(library::played_by_group(conn)?
        .into_iter()
        .map(|(title, minutes)| (normalize_title(&title), minutes))
        .collect())
}

pub fn spending(conn: &Connection) -> Result<Spending> {
    let played = played(conn)?;
    let mut stmt = conn.prepare(
        "SELECT id, title, store, cents, bought FROM purchases
          ORDER BY bought IS NULL, bought DESC, id DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        let (title, cents): (String, i64) = (row.get(1)?, row.get(3)?);
        let cents_per_hour = played
            .get(&normalize_title(&title))
            .filter(|minutes| **minutes > 0)
            .map(|minutes| cents * 60 / (*minutes).max(60));
        Ok(Purchase {
            id: row.get(0)?,
            title,
            store: row.get(2)?,
            cents,
            bought: row.get(4)?,
            cents_per_hour,
        })
    })?;
    let purchases: Vec<Purchase> = rows.collect::<rusqlite::Result<_>>()?;
    Ok(Spending {
        total_cents: purchases.iter().map(|p| p.cents).sum(),
        purchases,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, Vec<u8>>>);

    impl Vault for Memory {
        fn set(&self, name: &str, secret: &[u8]) -> Result<()> {
            self.0.lock().unwrap().insert(name.into(), secret.into());
            Ok(())
        }
        fn get(&self, name: &str) -> Result<Option<Vec<u8>>> {
            Ok(self.0.lock().unwrap().get(name).cloned())
        }
        fn delete(&self, name: &str) -> Result<()> {
            self.0.lock().unwrap().remove(name);
            Ok(())
        }
    }

    #[test]
    fn keys_keep_the_code_out_of_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = db.lock();
        let vault = Memory::default();
        let key = NewKey {
            title: "Celeste".into(),
            store: "Steam".into(),
            origin: "Humble".into(),
            expires: Some("2000-01-01".into()),
            code: "AAAA-BBBB".into(),
        };
        add_key(&conn, &vault, &key).unwrap();
        let list = keys(&conn).unwrap();
        assert!(list[0].expired && !list[0].expiring && !list[0].owned);
        assert_eq!(key_code(&vault, list[0].id).unwrap(), "AAAA-BBBB");
        delete_key(&conn, &vault, list[0].id).unwrap();
        assert!(vault.0.lock().unwrap().is_empty());

        add_purchase(&conn, "Celeste", "Steam", 3699, None).unwrap();
        let spent = spending(&conn).unwrap();
        assert_eq!(spent.total_cents, 3699);
        assert!(spent.purchases[0].cents_per_hour.is_none());
        assert!(add_purchase(&conn, " ", "", 1, None).is_err());
    }
}
