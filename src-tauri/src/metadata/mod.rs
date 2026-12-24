//! Dados e artes que as lojas não trazem. O IGDB vem pelo servidor da Arcádia ou por
//! uma chave da própria pessoa, que fica no cofre.

pub mod igdb;
pub mod pcgw;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use base64::prelude::{BASE64_STANDARD, Engine};
use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::credentials::{self, SystemVault};
use crate::db::Database;
use crate::editions;
use crate::error::{Error, Result};
use crate::grouping;
use crate::library::Store;
use crate::logs;
use crate::stores::steam::{self, StoreArt};
use crate::sync;

const IGDB_ID: &str = "igdb.client-id";
const IGDB_SECRET: &str = "igdb.client-secret";
const BATCH: usize = 500;
/// De quantos em quantos jogos a tela é atualizada durante a busca.
const APPLY_EVERY: usize = 50;

#[derive(Default)]
struct Progress {
    running: bool,
    /// Chegou um pedido enquanto rodava: há jogos novos para olhar.
    again: bool,
    done: usize,
    total: usize,
    error: Option<String>,
}

#[derive(Default)]
pub struct MetadataState(Mutex<Progress>);

impl MetadataState {
    fn with<T>(&self, f: impl FnOnce(&mut Progress) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    igdb: bool,
    /// Usa a chave da própria pessoa, e não o servidor da Arcádia.
    igdb_own: bool,
    running: bool,
    done: usize,
    total: usize,
    error: Option<String>,
}

fn saved(name: &str) -> Result<Option<String>> {
    credentials::load(&SystemVault, name)
}

fn own_igdb() -> Result<Option<(String, String)>> {
    Ok(saved(IGDB_ID)?.zip(saved(IGDB_SECRET)?))
}

/// A chave da pessoa vale mais que o servidor. `None`: não há nenhum dos dois.
async fn igdb_client() -> Result<Option<igdb::Client>> {
    Ok(match own_igdb()? {
        Some((id, secret)) => Some(igdb::Client::Own(
            igdb::OwnKey::connect(&id, &secret).await?,
        )),
        None => igdb::server().map(igdb::Client::Server),
    })
}

pub fn status(state: &MetadataState) -> Result<Status> {
    let igdb_own = own_igdb()?.is_some();
    Ok(state.with(|p| Status {
        igdb: igdb_own || igdb::server().is_some(),
        igdb_own,
        running: p.running,
        done: p.done,
        total: p.total,
        error: p.error.clone(),
    }))
}

pub async fn save_igdb(app: &AppHandle, id: &str, secret: &str) -> Result<()> {
    let (id, secret) = (id.trim(), secret.trim());
    igdb::OwnKey::connect(id, secret).await?;
    credentials::save(&SystemVault, IGDB_ID, id)?;
    credentials::save(&SystemVault, IGDB_SECRET, secret)?;
    start(app);
    Ok(())
}

pub fn remove_igdb() -> Result<()> {
    credentials::delete(&SystemVault, IGDB_ID)?;
    credentials::delete(&SystemVault, IGDB_SECRET)
}

/// Busca o que falta, em segundo plano. Sem servidor nem chave do IGDB não faz nada.
pub fn start(app: &AppHandle) {
    let state = app.state::<MetadataState>();
    let busy = state.with(|p| {
        p.again = p.running;
        std::mem::replace(&mut p.running, true)
    });
    if busy {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let result = refresh(&app).await;
            if let Err(e) = &result {
                logs::error("dados dos jogos", &e.to_string());
            }
            let again = app.state::<MetadataState>().with(|p| {
                p.error = result.err().map(|e| e.to_string());
                p.running = std::mem::take(&mut p.again);
                p.running
            });
            sync::announce(&app);
            if !again {
                break;
            }
        }
    });
}

struct Version {
    id: i64,
    title: String,
    year: Option<i64>,
    copies: Vec<(Store, String)>,
}

fn versions(conn: &Connection) -> Result<Vec<Version>> {
    let mut stmt = conn.prepare(
        "SELECT g.id, g.title, g.release_year, c.store, c.store_game_id
           FROM games g JOIN copies c ON c.game_id = g.id ORDER BY g.id, c.id",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<i64>>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut versions: Vec<Version> = Vec::new();
    for row in rows {
        let (id, title, year, store, store_id) = row?;
        let Some(store) = Store::parse(&store) else {
            continue;
        };
        match versions.last_mut().filter(|v| v.id == id) {
            Some(version) => version.copies.push((store, store_id)),
            None => versions.push(Version {
                id,
                title,
                year,
                copies: vec![(store, store_id)],
            }),
        }
    }
    Ok(versions)
}

fn key(store: Store, id: &str) -> String {
    format!("{}:{id}", store.as_str())
}

/// Respostas já guardadas. `None` é um jogo que o IGDB não conhecia; depois de um
/// mês vale perguntar de novo.
fn cached(conn: &Connection) -> Result<HashMap<String, Option<igdb::Info>>> {
    let mut stmt = conn.prepare(
        "SELECT key, response FROM metadata_cache
          WHERE source = 'igdb'
            AND (response <> 'null' OR fetched_at > datetime('now', '-30 days'))",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut cache = HashMap::new();
    for row in rows {
        let (key, json) = row?;
        if let Ok(info) = serde_json::from_str(&json) {
            cache.insert(key, info);
        }
    }
    Ok(cache)
}

fn remember(conn: &Connection, key: &str, info: Option<&igdb::Info>) -> Result<()> {
    conn.execute(
        "INSERT INTO metadata_cache (source, key, response) VALUES ('igdb', ?1, ?2)
         ON CONFLICT (source, key) DO UPDATE SET
             response = excluded.response, fetched_at = datetime('now')",
        (key, serde_json::json!(info).to_string()),
    )?;
    Ok(())
}

/// Passa o que está guardado para os jogos e refaz os grupos.
fn apply(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    let cache = cached(&tx)?;
    for version in versions(&tx)? {
        let found = version
            .copies
            .iter()
            .find_map(|(store, id)| cache.get(&key(*store, id))?.as_ref());
        let Some(info) = found else {
            continue;
        };
        tx.prepare_cached(
            "UPDATE games SET igdb_id = ?2, igdb_remake = ?3,
                    genres = iif(?4 = '[]', genres, ?4),
                    release_year = coalesce(release_year, ?5),
                    cover_url = coalesce(cover_url, ?6),
                    banner_url = coalesce(banner_url, ?7),
                    hero_url = coalesce(hero_url, ?7),
                    wide_art = iif(hero_url LIKE '%steamstatic.com/%', NULL, coalesce(wide_art, ?7)),
                    beat_minutes = iif(?8, 0, beat_minutes)
              WHERE id = ?1",
        )?
        .execute((
            version.id,
            info.key,
            info.remake,
            serde_json::json!(info.genres).to_string(),
            info.year,
            &info.cover_url,
            &info.hero_url,
            info.endless,
        ))?;
    }
    grouping::regroup(&tx)?;
    Ok(tx.commit()?)
}

async fn refresh(app: &AppHandle) -> Result<()> {
    identify(app).await?;
    if let Err(e) = better_art(app).await {
        logs::error("artes dos jogos", &e.to_string());
    }
    beat_times(app).await
}

/// Os jogos sem artes da Steam, com o número deles lá, para pedir.
fn without_art(conn: &Connection) -> Result<Vec<(i64, u32)>> {
    let pending: HashSet<i64> = conn
        .prepare(
            "SELECT id FROM games
              WHERE NOT art_checked AND coalesce(cover_url, '') NOT LIKE '%steamstatic.com/%'",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let cache = cached(conn)?;
    Ok(versions(conn)?
        .into_iter()
        .filter(|version| pending.contains(&version.id))
        .filter_map(|version| {
            let own = version
                .copies
                .iter()
                .find(|(store, _)| *store == Store::Steam);
            let appid = match own {
                Some((_, id)) => id.parse().ok(),
                None => version
                    .copies
                    .iter()
                    .find_map(|(store, id)| cache.get(&key(*store, id))?.as_ref()?.steam),
            };
            Some((version.id, appid?))
        })
        .collect())
}

/// Capa em pé, fileira e topo feitos para cada lugar, da página do jogo na Steam.
async fn better_art(app: &AppHandle) -> Result<()> {
    let db = app.state::<Database>();
    let pending = without_art(&db.lock())?;
    for batch in pending.chunks(BATCH) {
        let appids: Vec<u32> = batch.iter().map(|(_, appid)| *appid).collect();
        let found = steam::art(&appids).await?;
        let conn = db.lock();
        for (game, appid) in batch {
            let art = found.get(appid);
            save_art(&conn, *game, art.unwrap_or(&StoreArt::default()))?;
        }
        drop(conn);
        sync::announce(app);
    }
    Ok(())
}

fn save_art(conn: &Connection, game: i64, art: &StoreArt) -> Result<()> {
    conn.prepare_cached(
        "UPDATE games SET tall_art = ?2, banner_art = ?3, wide_art = coalesce(?4, wide_art),
                art_checked = 1
          WHERE id = ?1",
    )?
    .execute((game, &art.cover, &art.banner, &art.hero))?;
    Ok(())
}

/// Depois de identificados, pergunta quanto tempo leva cada jogo.
async fn beat_times(app: &AppHandle) -> Result<()> {
    let db = app.state::<Database>();
    let pending: Vec<i64> = db
        .lock()
        .prepare(
            "SELECT DISTINCT igdb_id FROM games
              WHERE igdb_id IS NOT NULL AND beat_minutes IS NULL",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if pending.is_empty() {
        return Ok(());
    }
    let Some(client) = igdb_client().await? else {
        return Ok(());
    };
    for batch in pending.chunks(BATCH) {
        let times = client.time_to_beat(batch).await?;
        let conn = db.lock();
        for igdb_id in batch {
            conn.prepare_cached(
                "UPDATE games SET beat_minutes = ?2 WHERE igdb_id = ?1 AND beat_minutes IS NULL",
            )?
            .execute((igdb_id, times.get(igdb_id).copied().unwrap_or(0)))?;
        }
    }
    Ok(())
}

async fn identify(app: &AppHandle) -> Result<()> {
    let db = app.state::<Database>();
    let (all, mut cache) = {
        let conn = db.lock();
        (versions(&conn)?, cached(&conn)?)
    };
    let unknown: Vec<&Version> = all
        .iter()
        .filter(|v| {
            v.copies
                .iter()
                .all(|(s, id)| !cache.contains_key(&key(*s, id)))
        })
        .collect();
    if unknown.is_empty() {
        return apply(&mut db.lock());
    }
    let Some(client) = igdb_client().await? else {
        return Ok(());
    };
    let state = app.state::<MetadataState>();
    state.with(|p| (p.done, p.total) = (0, unknown.len()));
    sync::announce(app);

    let mut found = HashSet::new();
    for store in Store::ALL.into_iter().filter(|s| *s != Store::Manual) {
        let ids: Vec<String> = unknown
            .iter()
            .flat_map(|v| &v.copies)
            .filter(|(s, _)| *s == store)
            .map(|(_, id)| id.clone())
            .collect();
        for batch in ids.chunks(BATCH) {
            let hits = client.by_store_ids(store, batch).await?;
            let conn = db.lock();
            for (id, info) in hits {
                let key = key(store, &id);
                remember(&conn, &key, Some(&info))?;
                cache.insert(key.clone(), Some(info));
                found.insert(key);
            }
        }
    }

    // Quem não foi achado pelo id é procurado pelo nome.
    let (done, by_name): (Vec<&Version>, Vec<&Version>) = unknown
        .into_iter()
        .partition(|v| v.copies.iter().any(|(s, id)| found.contains(&key(*s, id))));
    state.with(|p| p.done = done.len());
    // O que veio pelo id já aparece, mesmo que a busca por nome falhe.
    let mut waiting = if done.is_empty() { 0 } else { APPLY_EVERY };
    for batch in by_name.chunks(igdb::TITLES) {
        if waiting >= APPLY_EVERY {
            waiting = 0;
            apply(&mut db.lock())?;
            sync::announce(app);
        }
        // Testes e trilhas não são jogos para o IGDB.
        let (side, games): (Vec<&Version>, Vec<&Version>) = batch
            .iter()
            .partition(|v| editions::parse(&v.title).kind.is_side());
        let titles: Vec<_> = games.iter().map(|v| (v.title.as_str(), v.year)).collect();
        let infos = match titles.is_empty() {
            true => Vec::new(),
            false => client.by_titles(&titles).await?,
        };
        let conn = db.lock();
        let answers = games.into_iter().zip(infos);
        for (version, info) in answers.chain(side.into_iter().map(|v| (v, None))) {
            for (store, id) in &version.copies {
                remember(&conn, &key(*store, id), info.as_ref())?;
            }
        }
        drop(conn);
        state.with(|p| p.done += batch.len());
        waiting += batch.len();
    }
    apply(&mut db.lock())
}

/// As capas já conhecidas de todas as versões do jogo, com a da versão pedida na
/// frente, e o título dela.
fn known_covers(conn: &Connection, version: i64) -> Result<(Vec<String>, String)> {
    let title = conn.query_row("SELECT title FROM games WHERE id = ?1", [version], |row| {
        row.get(0)
    })?;
    let group: Vec<(i64, Option<String>, Option<String>)> = conn
        .prepare(
            "SELECT id, tall_art, cover_url FROM games
              WHERE id = ?1 OR group_id = (SELECT group_id FROM games WHERE id = ?1)
              ORDER BY id <> ?1, id",
        )?
        .query_map([version], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let ids: HashSet<i64> = group.iter().map(|(id, ..)| *id).collect();
    let mut covers: Vec<String> = group
        .into_iter()
        .flat_map(|(_, tall, store)| [tall, store])
        .flatten()
        .collect();
    let cache = cached(conn)?;
    for version in versions(conn)?.iter().filter(|v| ids.contains(&v.id)) {
        for (store, id) in &version.copies {
            let info = cache.get(&key(*store, id)).and_then(Option::as_ref);
            covers.extend(info.and_then(|info| info.cover_url.clone()));
        }
    }
    Ok((unique(covers), title))
}

/// Capas para escolher: as das lojas e as do IGDB, sem repetir.
pub async fn covers(app: &AppHandle, version: i64) -> Result<Vec<String>> {
    let (mut covers, title) = known_covers(&app.state::<Database>().lock(), version)?;
    // Sem internet, ficam as que já estavam guardadas.
    let more = async {
        match igdb_client().await? {
            Some(client) => client.covers(&title).await,
            None => Ok(Vec::new()),
        }
    };
    match more.await {
        Ok(found) => covers.extend(found),
        Err(e) => logs::error("capas do IGDB", &e.to_string()),
    }
    Ok(unique(covers))
}

fn unique(mut list: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    list.retain(|item| seen.insert(item.clone()));
    list
}

const LOCAL_COVER: &str = "data:image/jpeg;base64,";

/// Uma imagem do PC como capa. Fica reduzida dentro do banco: o arquivo original pode
/// mudar de lugar.
pub fn local_cover(file: &std::path::Path) -> Result<String> {
    let unreadable = || Error::Metadata("Não consegui abrir essa imagem. Use JPG, PNG ou WebP.");
    let image = image::ImageReader::open(file)?
        .with_guessed_format()?
        .decode()
        .map_err(|_| unreadable())?;
    // JPEG não tem transparência.
    let small = image.thumbnail(600, 900).into_rgb8();
    let mut bytes = std::io::Cursor::new(Vec::new());
    small
        .write_to(&mut bytes, image::ImageFormat::Jpeg)
        .map_err(|_| unreadable())?;
    Ok(format!(
        "{LOCAL_COVER}{}",
        BASE64_STANDARD.encode(bytes.into_inner())
    ))
}

/// Vale para o jogo todo, qualquer que seja a versão aberta. `None` volta para a
/// capa da loja.
pub fn set_cover(conn: &Connection, version: i64, url: Option<&str>) -> Result<()> {
    let url = url.map(str::trim).filter(|url| !url.is_empty());
    if url.is_some_and(|url| !url.starts_with("https://") && !url.starts_with(LOCAL_COVER)) {
        return Err(Error::Metadata("Use um endereço que comece com https://."));
    }
    conn.execute(
        "UPDATE games SET custom_cover = ?2
          WHERE id = ?1 OR group_id = (SELECT group_id FROM games WHERE id = ?1)",
        (version, url),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{self, Imported, InstalledMap};

    #[test]
    fn applies_cached_info_and_regroups() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = &mut *db.lock();
        library::save_account(conn, Store::Gog, "a", None).unwrap();
        let account = library::account(conn, Store::Gog).unwrap().unwrap();
        let games: Vec<Imported> = [("1", "Fallout 2"), ("2", "Fallout 2: A Post Nuclear RPG")]
            .map(|(id, title)| Imported {
                store_game_id: id.into(),
                title: title.into(),
                ..Imported::default()
            })
            .into();
        library::import(conn, Store::Gog, account.id, &games, &InstalledMap::new()).unwrap();
        let info = igdb::Info {
            key: 7,
            year: Some(1998),
            genres: vec!["RPG".into()],
            cover_url: Some("https://capa".into()),
            ..igdb::Info::default()
        };
        for id in ["gog:1", "gog:2"] {
            remember(conn, id, Some(&info)).unwrap();
        }
        apply(conn).unwrap();
        let page = library::list_games(conn, &Default::default(), 0, 10).unwrap();
        assert_eq!((page.total, page.games[0].versions), (1, 2));
        assert_eq!(page.games[0].release_year, Some(1998));
        assert_eq!(library::facets(conn).unwrap().genres, ["RPG"]);

        let version = page.games[0].version_id;
        assert_eq!(
            known_covers(conn, version).unwrap(),
            (vec!["https://capa".to_owned()], "Fallout 2".to_owned())
        );
        set_cover(conn, version, Some("https://outra")).unwrap();
        let custom: i64 = conn
            .query_row(
                "SELECT count(*) FROM games WHERE custom_cover = 'https://outra'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(custom, 2);
        let shown = library::game(conn, page.games[0].id, None)
            .unwrap()
            .unwrap();
        assert_eq!(shown.cover_url.as_deref(), Some("https://outra"));
        set_cover(conn, version, None).unwrap();
        assert!(set_cover(conn, version, Some("file:///c:")).is_err());

        // Um jogo da GOG usa as artes da página dele na Steam.
        let found = igdb::Info {
            steam: Some(38410),
            hero_url: Some("https://larga".into()),
            ..info.clone()
        };
        remember(conn, "gog:1", Some(&found)).unwrap();
        apply(conn).unwrap();
        assert_eq!(without_art(conn).unwrap(), [(1, 38410)]);
        let hero = |conn: &Connection| {
            let list = library::versions(conn, page.games[0].id).unwrap();
            list.into_iter().find(|v| v.id == 1).unwrap().hero_url
        };
        assert_eq!(hero(conn).as_deref(), Some("https://larga"));
        let art = StoreArt {
            cover: Some("https://em-pe".into()),
            ..StoreArt::default()
        };
        save_art(conn, 1, &art).unwrap();
        assert!(without_art(conn).unwrap().is_empty());
        assert_eq!(hero(conn).as_deref(), Some("https://larga"));
        assert_eq!(known_covers(conn, 1).unwrap().0[0], "https://em-pe");

        // Jogo de serviço: o tempo para zerar que já estava guardado sai.
        conn.execute("UPDATE games SET beat_minutes = 17520", [])
            .unwrap();
        let endless = igdb::Info {
            endless: true,
            ..info
        };
        remember(conn, "gog:1", Some(&endless)).unwrap();
        remember(conn, "gog:2", Some(&endless)).unwrap();
        apply(conn).unwrap();
        assert_eq!(
            library::game(conn, page.games[0].id, None)
                .unwrap()
                .unwrap()
                .beat_minutes,
            None
        );
    }
}
