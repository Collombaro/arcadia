//! A organização que a pessoa já tinha em outro programa: coleções, favoritos e
//! ocultos da Steam, do GOG Galaxy e do Playnite, com horas e notas quando há.
//!
//! Importar só acrescenta: nada que a pessoa já marcou na Arcádia é desfeito.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::library::{self, Store, normalize_title};
use crate::stores::steam;

/// Um arquivo maior que isso não é uma exportação de biblioteca.
const MAX_FILE: u64 = 50 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Steam,
    Galaxy,
    Playnite,
}

/// O que o outro programa sabe de um jogo.
#[derive(Debug, Default, PartialEq)]
struct Entry {
    /// Loja e número do jogo nela, quando o programa diz.
    id: Option<(Store, String)>,
    title: Option<String>,
    favorite: bool,
    hidden: bool,
    collections: Vec<String>,
    /// Total jogado.
    minutes: i64,
    note: Option<String>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    /// Jogos encontrados na biblioteca.
    pub found: usize,
    /// Com algo a trazer, mas que não estão na biblioteca.
    pub missing: usize,
    pub favorites: usize,
    pub hidden: usize,
    /// Coleções diferentes.
    pub collections: usize,
    pub notes: usize,
    /// Jogos que ganharam horas.
    pub hours: usize,
}

impl Entry {
    fn says_something(&self) -> bool {
        self.favorite
            || self.hidden
            || !self.collections.is_empty()
            || self.minutes > 0
            || self.note.is_some()
    }
}

/// A versão do jogo na biblioteca: pelo número na loja ou, sem ele, pelo nome.
fn find(conn: &Connection, entry: &Entry) -> Result<Option<i64>> {
    if let Some((store, id)) = &entry.id {
        let found = conn
            .query_row(
                "SELECT game_id FROM copies WHERE store = ?1 AND store_game_id = ?2 LIMIT 1",
                (store.as_str(), id),
                |row| row.get(0),
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }
    let Some(title) = entry.title.as_deref().map(normalize_title) else {
        return Ok(None);
    };
    if title.is_empty() {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT id FROM games WHERE title_normalized = ?1
              ORDER BY kind = 'main' DESC, id LIMIT 1",
            [title],
            |row| row.get(0),
        )
        .optional()?)
}

/// Grava o que a outra biblioteca diz. Repetir a importação não soma nada de novo.
fn apply(conn: &mut Connection, entries: Vec<Entry>) -> Result<Summary> {
    let tx = conn.transaction()?;
    let mut summary = Summary::default();
    let mut names = std::collections::HashSet::new();
    // O mesmo jogo pode vir duas vezes, uma por loja: as horas somam.
    let mut games: HashMap<i64, Entry> = HashMap::new();
    for entry in entries.into_iter().filter(Entry::says_something) {
        let Some(game) = find(&tx, &entry)? else {
            summary.missing += 1;
            continue;
        };
        let merged = games.entry(game).or_default();
        merged.favorite |= entry.favorite;
        merged.hidden |= entry.hidden;
        merged.collections.extend(entry.collections);
        merged.minutes += entry.minutes;
        merged.note = merged.note.take().or(entry.note);
    }
    for (game, entry) in games {
        summary.found += 1;
        if entry.favorite {
            summary.favorites += tx.execute(
                "UPDATE game_groups SET favorite = 1
                  WHERE favorite = 0 AND id = (SELECT group_id FROM games WHERE id = ?1)",
                [game],
            )?;
        }
        if entry.hidden {
            summary.hidden += tx.execute(
                "UPDATE game_groups SET hidden = 1
                  WHERE hidden = 0 AND id = (SELECT group_id FROM games WHERE id = ?1)",
                [game],
            )?;
        }
        for name in entry.collections {
            let name = name.trim();
            if !name.is_empty() {
                tx.execute(
                    "INSERT OR IGNORE INTO collections (game_id, name) VALUES (?1, ?2)",
                    (game, name),
                )?;
                names.insert(name.to_owned());
            }
        }
        if let Some(note) = entry
            .note
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            summary.notes += tx.execute(
                "INSERT INTO notes (game_id, note) SELECT ?1, ?2
                  WHERE NOT EXISTS (SELECT 1 FROM notes WHERE game_id = ?1 AND note = ?2)",
                (game, note),
            )?;
        }
        if entry.minutes > 0 {
            summary.hours += usize::from(add_minutes(&tx, game, entry.minutes)?);
        }
    }
    summary.collections = names.len();
    tx.commit()?;
    Ok(summary)
}

/// Guarda só o que passa do que a Arcádia já conta, numa das cópias do jogo.
fn add_minutes(conn: &Connection, game: i64, total: i64) -> Result<bool> {
    let had: i64 = conn.query_row(
        "SELECT coalesce(sum(outside_minutes), 0) FROM copies WHERE game_id = ?1",
        [game],
        |row| row.get(0),
    )?;
    // Sem o que já veio de fora, para uma segunda importação dar o mesmo resultado.
    let counted = library::version_minutes(conn, game)? - had;
    let outside = (total - counted).max(0);
    if outside <= had {
        return Ok(false);
    }
    conn.execute(
        "UPDATE copies SET outside_minutes = iif(id = (SELECT min(id) FROM copies
             WHERE game_id = ?1), ?2, 0) WHERE game_id = ?1",
        (game, outside),
    )?;
    Ok(true)
}

fn read(path: &Path) -> Result<String> {
    if std::fs::metadata(path)?.len() > MAX_FILE {
        return Err(Error::Action("Esse arquivo é grande demais.".into()));
    }
    let text = std::fs::read_to_string(path)?;
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

/// As coleções do cliente da Steam: uma lista de pares `[chave, {value}]`, em que
/// `value` é outro JSON com o nome e os jogos.
fn read_steam(text: &str) -> Result<Vec<Entry>> {
    let unreadable = || Error::Action("Não consegui ler as coleções da Steam.".into());
    let list: Vec<(String, Value)> = serde_json::from_str(text).map_err(|_| unreadable())?;
    let mut games: HashMap<u64, Entry> = HashMap::new();
    for (key, item) in list {
        let Some(id) = key.strip_prefix("user-collections.") else {
            continue;
        };
        // Coleção apagada não tem `value`.
        let Some(collection) = item["value"]
            .as_str()
            .and_then(|value| serde_json::from_str::<Value>(value).ok())
        else {
            continue;
        };
        let numbers = |field: &str| -> Vec<u64> {
            let list = collection[field].as_array();
            list.into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .collect()
        };
        let removed = numbers("removed");
        for appid in numbers("added") {
            if removed.contains(&appid) {
                continue;
            }
            let entry = games.entry(appid).or_insert_with(|| Entry {
                id: Some((Store::Steam, appid.to_string())),
                ..Entry::default()
            });
            match id {
                "favorite" => entry.favorite = true,
                "hidden" => entry.hidden = true,
                _ => entry
                    .collections
                    .extend(collection["name"].as_str().map(str::to_owned)),
            }
        }
    }
    Ok(games.into_values().collect())
}

/// `steam_620`, `gog_1207658924`: a loja e o número do jogo, como o Galaxy escreve.
fn release_key(key: &str) -> Option<(Store, String)> {
    let (platform, id) = key.split_once('_')?;
    let store = match platform {
        "steam" => Store::Steam,
        "gog" => Store::Gog,
        "epic" => Store::Epic,
        "amazon" => Store::Amazon,
        _ => return None,
    };
    Some((store, id.to_owned()))
}

/// O banco do GOG Galaxy 2, só para leitura.
fn read_galaxy(path: &Path) -> Result<Vec<Entry>> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut games: HashMap<String, Entry> = HashMap::new();
    let mut each = |sql: &str, set: &dyn Fn(&mut Entry, rusqlite::types::Value)| -> Result<()> {
        let mut stmt = conn.prepare(sql)?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let Some(key) = row.get::<_, Option<String>>(0)? else {
                continue;
            };
            let entry = games.entry(key.clone()).or_insert_with(|| Entry {
                id: release_key(&key),
                ..Entry::default()
            });
            set(entry, row.get(1)?);
        }
        Ok(())
    };
    use rusqlite::types::Value as Sql;
    each("SELECT releaseKey, tag FROM UserReleaseTags", &|e, v| {
        if let Sql::Text(tag) = v {
            e.collections.push(tag);
        }
    })?;
    each(
        "SELECT releaseKey, isHidden FROM UserReleaseProperties",
        &|e, v| e.hidden |= v == Sql::Integer(1),
    )?;
    each(
        "SELECT releaseKey, minutesInGame FROM GameTimes",
        &|e, v| {
            if let Sql::Integer(minutes) = v {
                e.minutes = e.minutes.max(minutes);
            }
        },
    )?;
    each(
        "SELECT p.releaseKey, p.value FROM GamePieces p
           JOIN GamePieceTypes t ON t.id = p.gamePieceTypeId
          WHERE t.type IN ('title', 'originalTitle')",
        &|e, v| {
            let Sql::Text(json) = v else { return };
            let value: Value = serde_json::from_str(&json).unwrap_or_default();
            let title = value["title"].as_str().map(str::to_owned);
            e.title = e.title.take().or(title);
        },
    )?;
    Ok(games.into_values().collect())
}

/// Linhas de um CSV: campos entre aspas podem ter vírgula, aspas dobradas e quebra.
fn csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if field.is_empty() => quoted = true,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// O CSV da extensão Library Exporter Advanced, do Playnite. Os nomes das colunas
/// vêm no idioma do Playnite; o tempo de jogo, em segundos.
fn read_playnite(text: &str) -> Result<Vec<Entry>> {
    let mut rows = csv(text).into_iter();
    let header: Vec<String> = rows
        .next()
        .unwrap_or_default()
        .iter()
        .map(|name| normalize_title(name))
        .collect();
    let column = |names: &[&str]| {
        header
            .iter()
            .position(|column| names.contains(&column.as_str()))
    };
    let name = column(&["name", "nome", "nombre"]).ok_or_else(|| {
        Error::Action(
            "Este arquivo não parece uma exportação do Playnite em português, inglês ou espanhol."
                .into(),
        )
    })?;
    let favorite = column(&["favorite", "favorito"]);
    let hidden = column(&["hidden", "oculto"]);
    let categories = column(&["categories", "categorias"]);
    let notes = column(&["notes", "notas"]);
    let time = column(&["time played", "tempo de jogo", "tiempo jugado"]);
    Ok(rows
        .map(|row| {
            let cell = |index: Option<usize>| {
                index
                    .and_then(|i| row.get(i))
                    .map(|cell| cell.trim())
                    .filter(|cell| !cell.is_empty())
            };
            let yes = |index| cell(index).is_some_and(|v| v.eq_ignore_ascii_case("true"));
            Entry {
                id: None,
                title: cell(Some(name)).map(str::to_owned),
                favorite: yes(favorite),
                hidden: yes(hidden),
                collections: cell(categories).map_or_else(Vec::new, |list| {
                    list.split(", ").map(str::to_owned).collect()
                }),
                minutes: cell(time)
                    .and_then(|v| v.parse::<i64>().ok())
                    .map_or(0, |seconds| seconds / 60),
                note: cell(notes).map(str::to_owned),
            }
        })
        .collect())
}

fn galaxy_database() -> Option<PathBuf> {
    let data = PathBuf::from(std::env::var_os("ProgramData")?);
    Some(data.join("GOG.com/Galaxy/storage/galaxy-2.0.db"))
}

/// O arquivo de coleções da conta: a conectada na Arcádia ou a última usada no PC.
fn steam_collections(conn: &Connection) -> Result<Option<PathBuf>> {
    let Some(root) = steam::root() else {
        return Ok(None);
    };
    let connected: Option<String> = conn
        .query_row(
            "SELECT external_id FROM accounts WHERE store = 'steam'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let account = connected
        .or_else(|| steam::local_account(&root).map(|a| a.id))
        .and_then(|id| id.parse::<u64>().ok())
        // O número da pasta é o SteamID64 sem a parte fixa.
        .and_then(|id| id.checked_sub(76_561_197_960_265_728));
    Ok(account.map(|id| {
        root.join(format!(
            "userdata/{id}/config/cloudstorage/cloud-storage-namespace-1.json"
        ))
    }))
}

/// Traz a organização de um programa. `file` só vale para o Playnite.
pub fn run(conn: &mut Connection, source: Source, file: Option<&Path>) -> Result<Summary> {
    let entries = match source {
        Source::Steam => {
            let path = steam_collections(conn)?.filter(|path| path.is_file());
            let path = path.ok_or_else(|| {
                Error::Action(
                    "Não achei as coleções da Steam neste PC. Abra a Steam, entre na sua conta e tente de novo."
                        .into(),
                )
            })?;
            read_steam(&read(&path)?)?
        }
        Source::Galaxy => {
            let path = galaxy_database().filter(|path| path.is_file());
            let path =
                path.ok_or_else(|| Error::Action("Não achei o GOG Galaxy neste PC.".into()))?;
            read_galaxy(&path)?
        }
        Source::Playnite => {
            let path =
                file.ok_or_else(|| Error::Action("Escolha o arquivo do Playnite.".into()))?;
            read_playnite(&read(path)?)?
        }
    };
    apply(conn, entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn library() -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        db.lock()
            .execute_batch(
                "INSERT INTO accounts (id, store, external_id) VALUES (1, 'steam', 'a'), (2, 'gog', 'b');
                 INSERT INTO game_groups (id, title, title_normalized) VALUES
                     (1, 'Celeste', 'celeste'), (2, 'Hades', 'hades');
                 INSERT INTO games (id, group_id, title, title_normalized) VALUES
                     (1, 1, 'Celeste', 'celeste'), (2, 2, 'Hades', 'hades');
                 INSERT INTO copies (id, game_id, account_id, store, store_game_id, imported_minutes)
                     VALUES (1, 1, 1, 'steam', '504230', 100), (2, 2, 2, 'gog', '77', 0);",
            )
            .unwrap();
        (dir, db)
    }

    #[test]
    fn reads_steam_collections() {
        let value = |name: &str, added: &str| serde_json::json!({"value": format!(r#"{{"name":"{name}","added":{added},"removed":[3]}}"#)});
        let file = serde_json::json!([
            ["user-collections.favorite", value("Favorites", "[504230,3]")],
            ["user-collections.hidden", value("Hidden", "[10]")],
            ["user-collections.uc-1", value("Curtos", "[504230]")],
            ["user-collections.uc-2", {"is_deleted": true}],
            ["showcases.0", {"value": "{}"}]
        ]);
        let mut entries = read_steam(&file.to_string()).unwrap();
        entries.sort_by(|a, b| a.id.as_ref().unwrap().1.cmp(&b.id.as_ref().unwrap().1));
        assert_eq!(entries.len(), 2);
        assert!(entries[0].hidden);
        assert!(entries[1].favorite);
        assert_eq!(entries[1].collections, ["Curtos"]);
        assert!(read_steam("{}").is_err());
    }

    #[test]
    fn reads_the_galaxy_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("galaxy-2.0.db");
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                r#"CREATE TABLE UserReleaseTags (releaseKey TEXT, tag TEXT);
                   CREATE TABLE UserReleaseProperties (releaseKey TEXT, isHidden INTEGER);
                   CREATE TABLE GameTimes (releaseKey TEXT, minutesInGame INTEGER);
                   CREATE TABLE GamePieceTypes (id INTEGER, type TEXT);
                   CREATE TABLE GamePieces (releaseKey TEXT, gamePieceTypeId INTEGER, value TEXT);
                   INSERT INTO UserReleaseTags VALUES ('gog_77', 'Roguelike');
                   INSERT INTO UserReleaseProperties VALUES ('gog_77', 1);
                   INSERT INTO GameTimes VALUES ('gog_77', 90);
                   INSERT INTO GamePieceTypes VALUES (1, 'title');
                   INSERT INTO GamePieces VALUES ('gog_77', 1, '{"title":"Hades"}');"#,
            )
            .unwrap();
        assert_eq!(
            read_galaxy(&path).unwrap(),
            [Entry {
                id: Some((Store::Gog, "77".into())),
                title: Some("Hades".into()),
                hidden: true,
                collections: vec!["Roguelike".into()],
                minutes: 90,
                ..Entry::default()
            }]
        );
    }

    #[test]
    fn reads_the_playnite_export() {
        let text = "Nome,Categorias,Favorito,Oculto,Notas,Tempo de jogo\r\n\
                    Celeste,\"Curtos, Plataforma\",True,False,\"Falta o \"\"B-side\"\",\nno fim\",7200\r\n";
        assert_eq!(
            read_playnite(text).unwrap(),
            [Entry {
                title: Some("Celeste".into()),
                favorite: true,
                collections: vec!["Curtos".into(), "Plataforma".into()],
                minutes: 120,
                note: Some("Falta o \"B-side\",\nno fim".into()),
                ..Entry::default()
            }]
        );
        assert!(read_playnite("a,b\n1,2").is_err());
    }

    #[test]
    fn importing_twice_changes_nothing_more() {
        let (_dir, db) = library();
        let mut conn = db.lock();
        let entries = || {
            vec![
                Entry {
                    title: Some("Céleste".into()),
                    favorite: true,
                    collections: vec!["Curtos".into()],
                    minutes: 160,
                    note: Some("Capítulo 7".into()),
                    ..Entry::default()
                },
                Entry {
                    id: Some((Store::Gog, "77".into())),
                    minutes: 30,
                    hidden: true,
                    ..Entry::default()
                },
                Entry {
                    title: Some("Outro".into()),
                    favorite: true,
                    ..Entry::default()
                },
            ]
        };
        let first = apply(&mut conn, entries()).unwrap();
        assert_eq!(
            first,
            Summary {
                found: 2,
                missing: 1,
                favorites: 1,
                hidden: 1,
                collections: 1,
                notes: 1,
                hours: 2
            }
        );
        let again = apply(&mut conn, entries()).unwrap();
        assert_eq!(
            (again.favorites, again.hidden, again.notes, again.hours),
            (0, 0, 0, 0)
        );
        assert_eq!(library::version_minutes(&conn, 1).unwrap(), 160);
        assert_eq!(library::version_minutes(&conn, 2).unwrap(), 30);
    }
}
