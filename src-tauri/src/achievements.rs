//! Conquistas da Steam, GOG e Epic no mesmo formato. A Amazon não tem.

use std::collections::HashMap;
use std::io::Read;
use std::sync::Mutex;
use std::time::Duration;

use flate2::read::ZlibDecoder;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::error::{Error, Result};
use crate::library::Store;
use crate::stores::{HTTP, gog, steam};
use crate::tools::Tool;
use crate::{logs, session, sync};

const LEGENDARY_TIMEOUT: Duration = Duration::from_secs(90);
/// Entre um jogo e outro na atualização geral, para não irritar as lojas.
const PACE: Duration = Duration::from_millis(400);
/// Id público do GOG Galaxy, a chave do login principal no arquivo do gogdl.
const GALAXY: &str = "46899977096215655";
const STEAM_ICONS: &str =
    "https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps";

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Achievement {
    pub key: String,
    pub name: String,
    pub description: Option<String>,
    pub icon_url: Option<String>,
    pub hidden: bool,
    pub unlocked: bool,
    /// UTC, no formato do SQLite.
    pub unlocked_at: Option<String>,
}

fn text(value: &Value, name: &str) -> Option<String> {
    value
        .get(name)?
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// "2019-02-21T18:33:31+0000" e "2021-01-02 03:04:05+00:00" no formato do SQLite.
/// As duas lojas respondem em UTC.
fn moment(date: &str) -> Option<String> {
    let date = date.get(..19)?.replace('T', " ");
    let digits = date.chars().filter(char::is_ascii_digit).count();
    (digits == 14).then_some(date)
}

/// O esquema traz ícones e quais são ocultas; o do jogador, o que ele conseguiu.
fn from_steam(schema: &Value, player: &Value) -> Vec<Achievement> {
    let details: HashMap<String, &Value> = schema
        .pointer("/game/availableGameStats/achievements")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| Some((text(item, "name")?, item)))
        .collect();
    player
        .pointer("/playerstats/achievements")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let key = text(item, "apiname")?;
            let detail = details.get(&key);
            let either = |own: &str, other: &str| {
                text(item, own).or_else(|| detail.and_then(|detail| text(detail, other)))
            };
            let unlocked = item.get("achieved").and_then(Value::as_i64) == Some(1);
            let icon = if unlocked { "icon" } else { "icongray" };
            Some(Achievement {
                name: either("name", "displayName").unwrap_or_else(|| key.clone()),
                description: either("description", "description"),
                icon_url: detail.and_then(|detail| text(detail, icon)),
                hidden: detail.and_then(|d| d.get("hidden")?.as_i64()) == Some(1),
                unlocked,
                unlocked_at: item
                    .get("unlocktime")
                    .and_then(Value::as_i64)
                    .filter(|seconds| unlocked && *seconds > 0)
                    .map(|seconds| seconds.to_string()),
                key,
            })
        })
        .collect()
}

/// As respostas de quem entrou pela janela do app: a lista do jogo e o que a pessoa
/// conseguiu, ligadas por um número.
fn from_steam_login(schema: &Value, player: &Value, appid: &str) -> Vec<Achievement> {
    let items = |list: &'_ Value| list["achievements"].as_array().cloned().unwrap_or_default();
    let number = |item: &Value| item["internal_key"].as_u64().unwrap_or(0);
    let unlocked: HashMap<u64, Option<i64>> = items(player)
        .iter()
        .filter(|item| item["unlocked"].as_bool() == Some(true))
        .map(|item| (number(item), item["unlock_time"].as_i64()))
        .collect();
    items(schema)
        .iter()
        .filter_map(|item| {
            let key = text(item, "internal_name")?;
            let mine = unlocked.get(&number(item));
            let icon = if mine.is_some() { "icon" } else { "icon_gray" };
            Some(Achievement {
                name: text(item, "localized_name").unwrap_or_else(|| key.clone()),
                description: text(item, "localized_desc"),
                icon_url: text(item, icon).map(|icon| match icon.contains("://") {
                    true => icon,
                    false => format!("{STEAM_ICONS}/{appid}/{icon}"),
                }),
                hidden: item["hidden"].as_bool() == Some(true),
                unlocked: mine.is_some(),
                unlocked_at: mine
                    .copied()
                    .flatten()
                    .filter(|seconds| *seconds > 0)
                    .map(|seconds| seconds.to_string()),
                key,
            })
        })
        .collect()
}

fn from_gog(response: &Value) -> Vec<Achievement> {
    response
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let key = text(item, "achievement_key").or_else(|| text(item, "achievement_id"))?;
            let date = text(item, "date_unlocked");
            let icon = if date.is_some() {
                "image_url_unlocked"
            } else {
                "image_url_locked"
            };
            Some(Achievement {
                name: text(item, "name").unwrap_or_else(|| key.clone()),
                description: text(item, "description"),
                icon_url: text(item, icon),
                hidden: item.get("visible").and_then(Value::as_bool) == Some(false),
                unlocked: date.is_some(),
                unlocked_at: date.as_deref().and_then(moment),
                key,
            })
        })
        .collect()
}

/// O Legendary separa em listas; a ordem delas é a de exibição.
fn from_epic(response: &Value) -> Vec<Achievement> {
    ["completed", "in_progress", "uninitiated", "hidden"]
        .iter()
        .filter_map(|list| response.get(list)?.as_array())
        .flatten()
        .filter_map(|item| {
            let key = text(item, "name")?;
            Some(Achievement {
                name: text(item, "display_name").unwrap_or_else(|| key.clone()),
                description: text(item, "description"),
                icon_url: text(item, "icon_link"),
                hidden: item.get("hidden").and_then(Value::as_bool) == Some(true),
                unlocked: item.get("unlocked").and_then(Value::as_bool) == Some(true),
                unlocked_at: text(item, "unlock_date").as_deref().and_then(moment),
                key,
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct Builds {
    #[serde(default)]
    items: Vec<Build>,
}

#[derive(Deserialize)]
struct Build {
    link: String,
}

/// O id com que o jogo fala com o Galaxy. Jogos sem Galaxy não têm.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Client {
    client_id: String,
    client_secret: String,
}

fn read_manifest(bytes: &[u8]) -> Option<Client> {
    let mut json = Vec::new();
    let unpacked = ZlibDecoder::new(bytes).read_to_end(&mut json).is_ok();
    let client: Client = serde_json::from_slice(if unpacked { &json } else { bytes }).ok()?;
    (!client.client_id.is_empty() && !client.client_secret.is_empty()).then_some(client)
}

async fn gog_client(id: &str) -> Result<Option<Client>> {
    let builds: Builds = HTTP
        .get(format!(
            "https://content-system.gog.com/products/{id}/os/windows/builds"
        ))
        .query(&[("generation", "2")])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let Some(build) = builds.items.into_iter().next() else {
        return Ok(None);
    };
    let manifest = HTTP
        .get(build.link)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    Ok(read_manifest(&manifest))
}

#[derive(Deserialize)]
struct GogToken {
    access_token: String,
    user_id: String,
    #[serde(default)]
    refresh_token: String,
}

async fn fetch_gog(app: &AppHandle, id: &str) -> Result<Vec<Achievement>> {
    let Some(client) = gog_client(id).await? else {
        return Ok(Vec::new());
    };
    // Renova o login principal; o do jogo nasce dele e não é guardado.
    gog::token(app).await?;
    let session = session::read(Tool::Gogdl, session::GOGDL_AUTH)?
        .and_then(|json| serde_json::from_slice::<HashMap<String, GogToken>>(&json).ok())
        .and_then(|mut all| all.remove(GALAXY))
        .ok_or(Error::Session(Store::Gog))?;
    let token: GogToken = HTTP
        .get("https://auth.gog.com/token")
        .query(&[
            ("client_id", client.client_id.as_str()),
            ("client_secret", client.client_secret.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", session.refresh_token.as_str()),
            ("without_new_session", "1"),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let response: Value = HTTP
        .get(format!(
            "https://gameplay.gog.com/clients/{}/users/{}/achievements",
            client.client_id, token.user_id
        ))
        .bearer_auth(token.access_token)
        .header("X-Gog-Lc", crate::lang::tag())
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(from_gog(&response))
}

async fn fetch_epic(app: &AppHandle, id: &str) -> Result<Vec<Achievement>> {
    let output = Tool::Legendary
        .run_logged_in(app, &["achievements", id, "--json"], LEGENDARY_TIMEOUT)
        .await?;
    if !output.success {
        return Err(Tool::Legendary.fail(output.stderr.lines().last().unwrap_or("").trim()));
    }
    // Sem conquistas ele não escreve nada.
    if output.stdout.trim().is_empty() {
        return Ok(Vec::new());
    }
    let response: Value =
        serde_json::from_str(output.stdout.trim()).map_err(|e| Error::Response {
            store: Store::Epic,
            reason: e.to_string(),
        })?;
    Ok(from_epic(&response))
}

/// Troca as conquistas guardadas de uma cópia pelas que a loja informou.
fn save(conn: &mut Connection, copy: i64, list: &[Achievement]) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM achievements WHERE copy_id = ?1", [copy])?;
    for item in list {
        // A Steam responde em segundos desde 1970; as outras, em data.
        let seconds = item
            .unlocked_at
            .as_deref()
            .and_then(|at| at.parse::<i64>().ok());
        tx.prepare_cached(
            "INSERT OR REPLACE INTO achievements
                 (copy_id, key, name, description, icon_url, hidden, unlocked, unlocked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, coalesce(datetime(?8, 'unixepoch'), ?9))",
        )?
        .execute((
            copy,
            &item.key,
            &item.name,
            &item.description,
            &item.icon_url,
            item.hidden,
            item.unlocked,
            seconds,
            item.unlocked_at.as_deref().filter(|_| seconds.is_none()),
        ))?;
    }
    tx.execute(
        "UPDATE copies SET achievements_at = datetime('now') WHERE id = ?1",
        [copy],
    )?;
    Ok(tx.commit()?)
}

/// Pergunta à loja e guarda.
async fn refresh_copy(app: &AppHandle, copy: i64) -> Result<()> {
    let db = app.state::<Database>();
    let (store, id): (String, String) = db.lock().query_row(
        "SELECT store, store_game_id FROM copies WHERE id = ?1",
        [copy],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let list = match Store::parse(&store) {
        Some(Store::Steam) => {
            let account = crate::library::account(&db.lock(), Store::Steam)?
                .ok_or(Error::Session(Store::Steam))?;
            match steam::achievements(&account.external_id, &id).await? {
                steam::Achievements::None => Vec::new(),
                steam::Achievements::Stats(schema, player) => from_steam(&schema, &player),
                steam::Achievements::Player(schema, player) => {
                    from_steam_login(&schema, &player, &id)
                }
            }
        }
        Some(Store::Gog) => fetch_gog(app, &id).await?,
        Some(Store::Epic) => fetch_epic(app, &id).await?,
        _ => return Ok(()),
    };
    save(&mut db.lock(), copy, &list)
}

/// Lojas que têm conquistas.
const STORES: &str = "('steam', 'gog', 'epic')";

pub async fn refresh_group(app: &AppHandle, group: i64) -> Result<()> {
    let copies: Vec<i64> = {
        let db = app.state::<Database>();
        let conn = db.lock();
        conn.prepare(&format!(
            "SELECT c.id FROM copies c JOIN games g ON g.id = c.game_id
              WHERE g.group_id = ?1 AND g.kind NOT IN ('test', 'extra') AND c.store IN {STORES}"
        ))?
        .query_map([group], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?
    };
    let mut failure = None;
    for copy in copies {
        if let Err(e) = refresh_copy(app, copy).await {
            failure = Some(e);
        }
    }
    failure.map_or(Ok(()), Err)
}

/// Ao fechar um jogo.
pub async fn after_session(app: &AppHandle, copy: i64) -> Result<()> {
    refresh_copy(app, copy).await
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    running: bool,
    done: usize,
    total: usize,
    failed: usize,
}

#[derive(Default)]
pub struct AchievementsState(Mutex<Progress>);

impl AchievementsState {
    fn with<T>(&self, change: impl FnOnce(&mut Progress) -> T) -> T {
        change(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn progress(&self) -> Progress {
        self.with(|progress| progress.clone())
    }
}

/// Jogos abertos alguma vez e que mudaram desde a última consulta.
fn stale(conn: &Connection) -> Result<Vec<i64>> {
    Ok(conn
        .prepare(&format!(
            "SELECT id FROM (
                 SELECT c.id, c.achievements_at, c.imported_minutes,
                        max(coalesce(c.last_played_at, ''), coalesce(
                            (SELECT max(ended_at) FROM play_sessions p WHERE p.copy_id = c.id),
                            '')) AS last
                   FROM copies c WHERE c.store IN {STORES})
              WHERE (last <> '' OR imported_minutes > 0)
                AND (achievements_at IS NULL OR achievements_at < last)
              ORDER BY last DESC"
        ))?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Atualiza a biblioteca toda em segundo plano.
pub fn start(app: &AppHandle) -> Result<()> {
    let copies = stale(&app.state::<Database>().lock())?;
    let state = app.state::<AchievementsState>();
    let busy = state.with(|progress| {
        let busy = progress.running;
        if !busy {
            *progress = Progress {
                running: true,
                total: copies.len(),
                ..Progress::default()
            };
        }
        busy
    });
    if busy {
        return Err(Error::Busy);
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AchievementsState>();
        for copy in copies {
            let result = refresh_copy(&app, copy).await;
            if let Err(e) = &result {
                logs::error("conquistas", &e.to_string());
            }
            state.with(|progress| {
                progress.done += 1;
                progress.failed += usize::from(result.is_err());
            });
            sync::announce(&app);
            tokio::time::sleep(PACE).await;
        }
        state.with(|progress| progress.running = false);
        sync::announce(&app);
    });
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyAchievements {
    pub copy_id: i64,
    pub store: String,
    pub version: String,
    /// `None`: nunca consultado.
    pub updated_at: Option<String>,
    pub items: Vec<Achievement>,
}

pub fn of_group(conn: &Connection, group: i64) -> Result<Vec<CopyAchievements>> {
    let mut copies: Vec<CopyAchievements> = conn
        .prepare(&format!(
            "SELECT c.id, c.store, g.title, c.achievements_at
               FROM copies c JOIN games g ON g.id = c.game_id
              WHERE g.group_id = ?1 AND g.kind NOT IN ('test', 'extra') AND c.store IN {STORES}
              ORDER BY c.store, c.id"
        ))?
        .query_map([group], |row| {
            Ok(CopyAchievements {
                copy_id: row.get(0)?,
                store: row.get(1)?,
                version: row.get(2)?,
                updated_at: row.get(3)?,
                items: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    for copy in &mut copies {
        copy.items = conn
            .prepare_cached(
                "SELECT key, name, description, icon_url, hidden, unlocked, unlocked_at
                   FROM achievements WHERE copy_id = ?1
                  ORDER BY unlocked DESC, unlocked_at DESC NULLS LAST, hidden, name",
            )?
            .query_map([copy.copy_id], |row| {
                let (hidden, unlocked): (bool, bool) = (row.get(4)?, row.get(5)?);
                Ok(Achievement {
                    key: row.get(0)?,
                    name: row.get(1)?,
                    // O texto de uma conquista oculta não sai daqui.
                    description: row
                        .get::<_, Option<String>>(2)?
                        .filter(|_| unlocked || !hidden),
                    icon_url: row.get(3)?,
                    hidden,
                    unlocked,
                    unlocked_at: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(copies)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub name: String,
    pub game: String,
    pub icon_url: Option<String>,
    pub unlocked_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Closest {
    pub group_id: i64,
    pub title: String,
    pub unlocked: i64,
    pub total: i64,
}

#[derive(Debug, Serialize)]
pub struct Overview {
    pub unlocked: i64,
    pub total: i64,
    /// Jogos com todas as conquistas.
    pub complete: i64,
    pub recent: Vec<Recent>,
    /// Começados e não completos, do mais perto do fim para o mais longe.
    pub closest: Vec<Closest>,
}

/// O jogo repetido em duas lojas conta uma vez, pela cópia mais adiantada.
const BEST: &str = "
    SELECT group_id, unlocked, total FROM (
        SELECT g.group_id, sum(a.unlocked) AS unlocked, count(*) AS total,
               row_number() OVER (PARTITION BY g.group_id
                                  ORDER BY sum(a.unlocked) * 1.0 / count(*) DESC, c.id) AS place
          FROM achievements a JOIN copies c ON c.id = a.copy_id JOIN games g ON g.id = c.game_id
         GROUP BY c.id)
     WHERE place = 1";

pub fn overview(conn: &Connection) -> Result<Overview> {
    let (unlocked, total, complete) = conn.query_row(
        &format!(
            "SELECT coalesce(sum(unlocked), 0), coalesce(sum(total), 0),
                    count(*) FILTER (WHERE unlocked = total) FROM ({BEST})"
        ),
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let recent = conn
        .prepare(
            "SELECT a.name, gr.title, a.icon_url, a.unlocked_at
               FROM achievements a JOIN copies c ON c.id = a.copy_id
               JOIN games g ON g.id = c.game_id JOIN game_groups gr ON gr.id = g.group_id
              WHERE a.unlocked_at IS NOT NULL ORDER BY a.unlocked_at DESC LIMIT 10",
        )?
        .query_map([], |row| {
            Ok(Recent {
                name: row.get(0)?,
                game: row.get(1)?,
                icon_url: row.get(2)?,
                unlocked_at: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let closest = conn
        .prepare(&format!(
            "SELECT b.group_id, gr.title, b.unlocked, b.total
               FROM ({BEST}) b JOIN game_groups gr ON gr.id = b.group_id
              WHERE b.unlocked > 0 AND b.unlocked < b.total AND gr.hidden = 0
              ORDER BY b.unlocked * 1.0 / b.total DESC, gr.title_normalized LIMIT 10"
        ))?
        .query_map([], |row| {
            Ok(Closest {
                group_id: row.get(0)?,
                title: row.get(1)?,
                unlocked: row.get(2)?,
                total: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Overview {
        unlocked,
        total,
        complete,
        recent,
        closest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grouping;
    use serde_json::json;
    use std::io::Write;

    #[test]
    fn reads_the_three_stores() {
        let schema = json!({"game": {"availableGameStats": {"achievements": [
            {"name": "A", "displayName": "First", "hidden": 0, "icon": "i.jpg", "icongray": "g.jpg"},
            {"name": "B", "displayName": "Second", "hidden": 1, "icon": "i2.jpg", "icongray": "g2.jpg"}]}}});
        let player = json!({"playerstats": {"success": true, "achievements": [
            {"apiname": "A", "achieved": 1, "unlocktime": 1700000000, "name": "Primeira", "description": "Faça"},
            {"apiname": "B", "achieved": 0, "unlocktime": 0, "description": ""}]}});
        let list = from_steam(&schema, &player);
        assert_eq!(list[0].name, "Primeira");
        assert_eq!(list[0].icon_url.as_deref(), Some("i.jpg"));
        assert_eq!(list[1].name, "Second");
        assert!(list[1].hidden && !list[1].unlocked && list[1].unlocked_at.is_none());
        let none =
            json!({"playerstats": {"error": "Requested app has no stats", "success": false}});
        assert!(from_steam(&json!({}), &none).is_empty());

        let login = from_steam_login(
            &json!({"achievements": [
                {"internal_name": "A", "internal_key": 5, "localized_name": "Primeira",
                 "localized_desc": "Faça", "icon": "i.jpg", "icon_gray": "g.jpg", "hidden": false},
                {"internal_name": "B", "internal_key": 6, "localized_name": "Segunda",
                 "icon": "i2.jpg", "icon_gray": "g2.jpg", "hidden": true}]}),
            &json!({"achievements": [
                {"internal_key": 5, "unlocked": true, "unlock_time": 1700000000},
                {"internal_key": 6, "unlocked": false}]}),
            "10",
        );
        assert_eq!(
            (login[0].key.as_str(), login[0].unlocked_at.as_deref()),
            ("A", Some("1700000000"))
        );
        assert!(login[0].icon_url.as_deref().unwrap().ends_with("/10/i.jpg"));
        assert!(login[1].hidden && !login[1].unlocked && login[1].unlocked_at.is_none());
        assert!(
            login[1]
                .icon_url
                .as_deref()
                .unwrap()
                .ends_with("/10/g2.jpg")
        );

        let gog = from_gog(&json!({"items": [
            {"achievement_id": "1", "achievement_key": "win", "name": "Ganhou", "description": "x",
             "image_url_locked": "l", "image_url_unlocked": "u", "visible": true,
             "date_unlocked": "2019-02-21T18:33:31+0000"},
            {"achievement_id": "2", "achievement_key": "lose", "name": "Perdeu", "visible": false,
             "image_url_locked": "l", "date_unlocked": null}]}));
        assert_eq!(gog[0].unlocked_at.as_deref(), Some("2019-02-21 18:33:31"));
        assert_eq!(gog[0].icon_url.as_deref(), Some("u"));
        assert!(gog[1].hidden && !gog[1].unlocked);

        let epic = from_epic(&json!({
            "completed": [{"name": "a", "hidden": false, "unlocked": true, "display_name": "Um",
                           "unlock_date": "2021-01-02 03:04:05+00:00", "icon_link": "i"}],
            "in_progress": [], "uninitiated": [],
            "hidden": [{"name": "b", "hidden": true, "unlocked": false, "unlock_date": null}]}));
        assert_eq!(epic[0].unlocked_at.as_deref(), Some("2021-01-02 03:04:05"));
        assert_eq!((epic[1].name.as_str(), epic[1].hidden), ("b", true));
    }

    #[test]
    fn reads_the_packed_manifest() {
        let json = br#"{"clientId":"1","clientSecret":"s","depots":[]}"#;
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        packed.write_all(json).unwrap();
        let expected = read_manifest(json).unwrap();
        assert_eq!(read_manifest(&packed.finish().unwrap()).unwrap(), expected);
        assert!(read_manifest(br#"{"clientId":""}"#).is_none());
    }

    #[test]
    fn counts_a_duplicate_once_and_hides_spoilers() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let mut conn = db.lock();
        conn.execute_batch(
            "INSERT INTO accounts (id, store, external_id) VALUES (1,'steam','a'),(2,'gog','b');
             INSERT INTO games (id, title, title_normalized) VALUES (1,'Hades','hades');
             INSERT INTO copies (id, game_id, account_id, store, store_game_id, imported_minutes)
                 VALUES (1,1,1,'steam','1',60),(2,1,2,'gog','2',0);",
        )
        .unwrap();
        grouping::regroup(&conn).unwrap();
        assert_eq!(stale(&conn).unwrap(), [1]);
        let item = |key: &str, unlocked: bool, at: Option<&str>| Achievement {
            key: key.into(),
            name: key.into(),
            description: Some("segredo".into()),
            hidden: true,
            unlocked,
            unlocked_at: at.map(Into::into),
            ..Achievement::default()
        };
        save(
            &mut conn,
            1,
            &[item("a", true, Some("1700000000")), item("b", false, None)],
        )
        .unwrap();
        save(
            &mut conn,
            2,
            &[item("a", false, None), item("b", false, None)],
        )
        .unwrap();
        assert!(stale(&conn).unwrap().is_empty());

        let all = overview(&conn).unwrap();
        assert_eq!((all.unlocked, all.total, all.complete), (1, 2, 0));
        assert_eq!(all.recent[0].unlocked_at, "2023-11-14 22:13:20");
        assert_eq!((all.closest[0].unlocked, all.closest[0].total), (1, 2));

        let group: i64 = conn
            .query_row("SELECT group_id FROM games", [], |r| r.get(0))
            .unwrap();
        let steam = &of_group(&conn, group).unwrap()[1];
        assert_eq!(steam.store, "steam");
        assert!(steam.items[0].description.is_some() && steam.items[1].description.is_none());
        // Consultar de novo troca, não soma.
        save(&mut conn, 1, &[item("a", true, None)]).unwrap();
        assert_eq!(overview(&conn).unwrap().complete, 1);
    }
}
