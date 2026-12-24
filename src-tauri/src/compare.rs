//! O comparador: as cópias de um jogo lado a lado, com a recomendada.

use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::editions;
use crate::error::Result;
use crate::library::{Store, normalize_title};
use crate::logs;
use crate::metadata::pcgw;

/// O PCGamingWiki recusou o app. Só se tenta de novo quando ele abrir outra vez.
static REFUSED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub copy_id: i64,
    pub store: Store,
    pub version: String,
    pub installed: bool,
    /// Quando foi instalada.
    pub installed_at: Option<String>,
    pub size_bytes: Option<i64>,
    pub drm: Option<String>,
    pub cloud_save: Option<bool>,
    /// Conquistas e Oficina, que só a Steam informa.
    pub features: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub rows: Vec<Row>,
    pub portuguese: Option<String>,
    pub recommended: Option<i64>,
    pub reason: Option<String>,
    /// Por que faltam os dados da internet, se faltarem.
    pub notice: Option<String>,
    /// A página do PCGamingWiki existe, mas só abre no navegador.
    pub page: bool,
}

/// O que a própria loja diz de um jogo.
#[derive(Debug, Default, PartialEq)]
struct Facts {
    cloud_save: Option<bool>,
    portuguese: Option<String>,
    features: Vec<String>,
}

fn portuguese(text: bool, audio: bool) -> String {
    match (text, audio) {
        (_, true) => "textos, dublagem",
        (true, false) => "textos",
        (false, false) => "não",
    }
    .to_owned()
}

fn rows(conn: &Connection, group: i64) -> Result<Vec<Row>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.store, g.title, c.installed, c.installed_at, c.size_bytes
           FROM copies c JOIN games g ON g.id = c.game_id
          WHERE g.group_id = ?1 AND g.kind NOT IN ('test', 'extra')
          ORDER BY g.id, c.store",
    )?;
    let rows = stmt.query_map([group], |row| {
        Ok((
            row.get::<_, String>(1)?,
            Row {
                copy_id: row.get(0)?,
                store: Store::Steam,
                version: row.get(2)?,
                installed: row.get(3)?,
                installed_at: row.get(4)?,
                size_bytes: row.get(5)?,
                drm: None,
                cloud_save: None,
                features: Vec::new(),
            },
        ))
    })?;
    let mut list = Vec::new();
    for row in rows {
        let (store, mut row) = row?;
        if let Some(store) = Store::parse(&store) {
            row.store = store;
            // A loja toda é assim, mesmo sem ninguém confirmar jogo por jogo.
            row.drm = (store == Store::Gog).then(|| "sem DRM".to_owned());
            list.push(row);
        }
    }
    Ok(list)
}

/// Sem DRM pesa mais; depois o que já está instalado, a nuvem e a versão mais completa.
fn recommend(rows: &[Row]) -> Option<(i64, String)> {
    let score = |row: &Row| {
        let free = row.drm.as_deref() == Some("sem DRM") || row.store == Store::Gog;
        let complete = editions::parse(&row.version).edition.is_some();
        (
            u8::from(free) * 4
                + u8::from(row.installed) * 3
                + u8::from(row.cloud_save == Some(true)) * 2
                + u8::from(complete),
            free,
            complete,
        )
    };
    if rows.len() < 2 {
        return None;
    }
    // Empate: a primeira da lista, para a resposta não mudar de uma vez para outra.
    let best = rows.iter().rev().max_by_key(|row| score(row).0)?;
    let (_, free, complete) = score(best);
    let reasons: Vec<&str> = [
        (free, crate::lang::pick("sem DRM", "DRM-free", "sin DRM")),
        (
            best.installed,
            crate::lang::pick("já instalada", "already installed", "ya instalada"),
        ),
        (
            best.cloud_save == Some(true),
            crate::lang::pick("salva na nuvem", "cloud saves", "guarda en la nube"),
        ),
        (
            complete,
            crate::lang::pick(
                "edição mais completa",
                "most complete edition",
                "edición más completa",
            ),
        ),
    ]
    .into_iter()
    .filter(|(yes, _)| *yes)
    .map(|(_, reason)| reason)
    .collect();
    let reason = if reasons.is_empty() {
        crate::lang::pick("nenhuma se destaca", "none stands out", "ninguna destaca").to_owned()
    } else {
        reasons.join(", ")
    };
    Some((best.copy_id, format!("{}: {reason}.", best.store)))
}

/// Categorias da página da Steam: 22 é conquistas, 23 é a nuvem, 30 é a Oficina.
fn read_steam(response: &serde_json::Value) -> Facts {
    let data = response
        .as_object()
        .and_then(|apps| apps.values().next())
        .and_then(|app| app.get("data"));
    let Some(data) = data else {
        return Facts::default();
    };
    let categories: Option<Vec<i64>> = data["categories"]
        .as_array()
        .map(|list| list.iter().filter_map(|c| c["id"].as_i64()).collect());
    Facts {
        cloud_save: categories.as_ref().map(|ids| ids.contains(&23)),
        // "English<strong>*</strong>, Portuguese - Brazil<br>…": o asterisco é o áudio.
        portuguese: data["supported_languages"].as_str().map(|text| {
            let mut languages = text.split("<br>").next().unwrap_or("").split(',');
            match languages.find(|name| name.trim().starts_with("Portuguese - Brazil")) {
                Some(name) => portuguese(true, name.contains('*')),
                None => portuguese(false, false),
            }
        }),
        features: categories
            .into_iter()
            .flatten()
            .filter_map(|id| match id {
                22 => Some("conquistas".to_owned()),
                30 => Some("mods pela Oficina".to_owned()),
                _ => None,
            })
            .collect(),
    }
}

fn read_gog(response: &serde_json::Value) -> Facts {
    let list = |name: &str| response["_embedded"][name].as_array();
    Facts {
        cloud_save: list("features").map(|all| all.iter().any(|f| f["id"] == "cloud_saves")),
        portuguese: list("localizations").map(|all| {
            let has = |scope: &str| {
                all.iter().map(|item| &item["_embedded"]).any(|item| {
                    item["language"]["code"] == "br" && item["localizationScope"]["type"] == scope
                })
            };
            portuguese(has("text"), has("audio"))
        }),
        features: Vec::new(),
    }
}

async fn ask(url: &str, query: &[(&str, &str)]) -> Result<serde_json::Value> {
    let request = crate::stores::HTTP.get(url).query(query);
    let response = request.send().await?.error_for_status()?;
    Ok(response.json().await?)
}

/// Sem resposta da loja, a tabela só fica sem o que ela diria.
async fn steam_facts(id: &str) -> Facts {
    // Em inglês, para reconhecer o nome do idioma.
    let query = [
        ("appids", id),
        ("filters", "basic,categories"),
        ("l", "english"),
    ];
    let response = ask("https://store.steampowered.com/api/appdetails", &query).await;
    response.map(|json| read_steam(&json)).unwrap_or_default()
}

async fn gog_facts(id: &str) -> Facts {
    let response = ask(&format!("https://api.gog.com/v2/games/{id}"), &[]).await;
    response.map(|json| read_gog(&json)).unwrap_or_default()
}

/// O título do grupo e o código dele na Steam e na GOG.
fn known_as(conn: &Connection, group: i64) -> Result<(String, Option<String>, Option<String>)> {
    let title: String = conn.query_row(
        "SELECT title FROM game_groups WHERE id = ?1",
        [group],
        |row| row.get(0),
    )?;
    let id_of = |store: &str| -> Result<Option<String>> {
        Ok(conn
            .query_row(
                "SELECT c.store_game_id FROM copies c JOIN games g ON g.id = c.game_id
                  WHERE g.group_id = ?1 AND c.store = ?2 LIMIT 1",
                (group, store),
                |row| row.get(0),
            )
            .optional()?)
    };
    Ok((title, id_of("steam")?, id_of("gog")?))
}

/// O endereço da página do jogo no PCGamingWiki.
pub fn wiki_page(conn: &Connection, group: i64) -> Result<String> {
    let (title, steam, gog) = known_as(conn, group)?;
    let name = editions::clean_title(&title);
    Ok(pcgw::address(name, steam.as_deref(), gog.as_deref()))
}

pub async fn compare(app: &AppHandle, group: i64) -> Result<Comparison> {
    let db = app.state::<Database>();
    let (mut list, (title, steam, gog), cached) = {
        let conn = db.lock();
        let known = known_as(&conn, group)?;
        let cached: Option<String> = conn
            .query_row(
                "SELECT response FROM metadata_cache WHERE source = 'pcgw' AND key = ?1
                    AND fetched_at > datetime('now', '-30 days')",
                [normalize_title(&known.0)],
                |row| row.get(0),
            )
            .optional()?;
        (rows(&conn, group)?, known, cached)
    };

    let mut failed = false;
    let page = match cached.and_then(|json| serde_json::from_str::<Option<pcgw::Page>>(&json).ok())
    {
        Some(page) => page,
        None if REFUSED.load(Ordering::Relaxed) => None,
        None => {
            let name = editions::clean_title(&title).replace(['™', '®'], "");
            match pcgw::fetch(&name, steam.as_deref(), gog.as_deref()).await {
                Ok(page) => {
                    db.lock().execute(
                        "INSERT INTO metadata_cache (source, key, response) VALUES ('pcgw', ?1, ?2)
                         ON CONFLICT (source, key) DO UPDATE SET
                             response = excluded.response, fetched_at = datetime('now')",
                        (normalize_title(&title), serde_json::json!(page).to_string()),
                    )?;
                    page
                }
                Err(e) => {
                    logs::error(&format!("PCGamingWiki, {title}"), &e.to_string());
                    failed = true;
                    REFUSED.store(e.refused(), Ordering::Relaxed);
                    None
                }
            }
        }
    };
    let refused = page.is_none() && REFUSED.load(Ordering::Relaxed);
    let notice = match &page {
        Some(_) => None,
        None if refused => {
            Some("O PCGamingWiki só atende navegadores. A página dele diz o DRM de cada loja.")
        }
        None if failed => Some("O PCGamingWiki não respondeu, então falta o DRM de cada loja."),
        None => Some("O PCGamingWiki não tem página para este jogo."),
    };
    let (steam, gog) = tokio::join!(
        async {
            match &steam {
                Some(id) => steam_facts(id).await,
                None => Facts::default(),
            }
        },
        async {
            match &gog {
                Some(id) => gog_facts(id).await,
                None => Facts::default(),
            }
        },
    );
    for row in &mut list {
        let wiki = page.as_ref().map(|page| page.store(row.store));
        let wiki = wiki.unwrap_or_default();
        let store = match row.store {
            Store::Steam => &steam,
            Store::Gog => &gog,
            _ => &Facts::default(),
        };
        row.drm = wiki.drm.or(row.drm.take());
        row.cloud_save = wiki.cloud_save.or(store.cloud_save);
        row.features.clone_from(&store.features);
    }
    let (recommended, reason) = recommend(&list).unzip();
    db.lock().execute(
        "UPDATE game_groups SET recommended_copy_id = ?2 WHERE id = ?1",
        (group, recommended),
    )?;
    Ok(Comparison {
        rows: list,
        portuguese: page
            .and_then(|page| page.portuguese)
            .or(steam.portuguese)
            .or(gog.portuguese),
        recommended,
        reason,
        notice: notice.map(str::to_owned),
        page: refused || failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_steam_says() {
        let response = serde_json::json!({"620": {"data": {
            "categories": [{"id": 2}, {"id": 22}, {"id": 23}, {"id": 30}],
            "supported_languages": "English<strong>*</strong>, Portuguese - Brazil, \
                Russian<br><strong>*</strong>languages with full audio support",
        }}});
        let facts = read_steam(&response);
        assert_eq!(facts.features, ["conquistas", "mods pela Oficina"]);
        assert_eq!(facts.cloud_save, Some(true));
        assert_eq!(facts.portuguese.as_deref(), Some("textos"));
        let refused = serde_json::json!({"1": {"success": false}});
        assert_eq!(read_steam(&refused), Facts::default());
    }

    #[test]
    fn reads_what_gog_says() {
        let spoken = |code: &str, scope: &str| {
            serde_json::json!({"_embedded": {
                "language": {"code": code}, "localizationScope": {"type": scope}}})
        };
        let response = serde_json::json!({"_embedded": {
            "features": [{"id": "single"}, {"id": "cloud_saves"}],
            "localizations": [spoken("en", "audio"), spoken("br", "text"), spoken("br", "audio")],
        }});
        let facts = read_gog(&response);
        assert_eq!(facts.cloud_save, Some(true));
        assert_eq!(facts.portuguese.as_deref(), Some("textos, dublagem"));
        assert_eq!(read_gog(&serde_json::json!({})), Facts::default());
    }

    #[test]
    fn recommends_the_drm_free_copy_with_a_reason() {
        let row = |copy_id, store, version: &str, installed| Row {
            copy_id,
            store,
            version: version.into(),
            installed,
            installed_at: None,
            size_bytes: None,
            drm: None,
            cloud_save: None,
            features: Vec::new(),
        };
        let list = [
            row(1, Store::Steam, "Jogo", true),
            row(2, Store::Gog, "Jogo Definitive Edition", false),
        ];
        let (id, reason) = recommend(&list).unwrap();
        assert_eq!(
            (id, reason.as_str()),
            (2, "GOG: sem DRM, edição mais completa.")
        );
        assert!(recommend(&list[..1]).is_none());
    }
}
