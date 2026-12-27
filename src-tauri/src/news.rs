//! O que os donos de um jogo publicaram sobre ele na Steam. Jogo de outra loja é
//! procurado lá pelo nome.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Url};

use crate::db::Database;
use crate::editions;
use crate::error::{Error, Result};
use crate::library::normalize_title;
use crate::requirements;
use crate::stores::HTTP;

const NEWS: &str = "https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/";
/// Só o que o próprio jogo anuncia; o resto é imprensa.
const FEED: &str = "steam_community_announcements";
const CACHE: &str = "novidades";
const COUNT: &str = "8";
/// Letras do trecho mostrado de cada notícia. O corte é feito aqui: pedindo um
/// trecho, a Steam tira as marcas e gruda um parágrafo no outro.
const EXCERPT: usize = 400;
/// Onde uma notícia pode levar.
const HOSTS: [&str; 3] = [
    "store.steampowered.com",
    "steamcommunity.com",
    "steamstore-a.akamaihd.net",
];
/// Marcas de formatação que os anúncios usam.
const TAGS: [&str; 24] = [
    "b",
    "i",
    "u",
    "h1",
    "h2",
    "h3",
    "p",
    "url",
    "img",
    "list",
    "olist",
    "*",
    "quote",
    "code",
    "strike",
    "spoiler",
    "noparse",
    "hr",
    "table",
    "tr",
    "td",
    "th",
    "video",
    "previewyoutube",
];

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub title: String,
    /// Segundos desde 1970.
    pub date: i64,
    pub excerpt: String,
    pub url: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct News {
    pub items: Vec<Item>,
    /// Nome na Steam, quando o jogo foi achado lá pelo nome.
    pub matched: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    appnews: AppNews,
}

#[derive(Deserialize)]
struct AppNews {
    #[serde(default)]
    newsitems: Vec<Raw>,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    contents: String,
    #[serde(default)]
    date: i64,
}

/// O endereço, se for de um dos sites da Steam. A resposta vem de fora.
pub fn page(url: &str) -> Option<Url> {
    let url = Url::parse(url).ok()?;
    let steam = url.scheme() == "https" && url.host_str().is_some_and(|h| HOSTS.contains(&h));
    steam.then_some(url)
}

fn is_tag(inside: &str) -> bool {
    let name = inside.strip_prefix('/').unwrap_or(inside);
    let name = name.split(['=', ' ']).next().unwrap_or("");
    TAGS.contains(&name.to_ascii_lowercase().as_str())
}

/// O trecho sem marcas, imagens e endereços soltos.
fn clean(contents: &str) -> String {
    let mut text = String::new();
    let mut rest = contents;
    while let Some(start) = rest.find('[') {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        match rest.find(']') {
            Some(end) if is_tag(&rest[1..end]) => {
                text.push(' ');
                rest = &rest[end + 1..];
            }
            _ => {
                text.push('[');
                rest = &rest[1..];
            }
        }
    }
    text.push_str(rest);
    requirements::plain(&text)
        .split_whitespace()
        .filter(|word| !word.contains("://") && !word.starts_with("{STEAM_"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// O começo do texto, sem partir uma palavra.
fn shorten(text: String) -> String {
    let Some((end, _)) = text.char_indices().nth(EXCERPT) else {
        return text;
    };
    let start = &text[..end];
    let start = start.rsplit_once(' ').map_or(start, |(words, _)| words);
    format!("{start}…")
}

fn read(answer: Answer) -> Vec<Item> {
    answer
        .appnews
        .newsitems
        .into_iter()
        .filter(|raw| !raw.title.trim().is_empty() && page(&raw.url).is_some())
        .map(|raw| Item {
            title: raw.title.trim().to_owned(),
            date: raw.date,
            excerpt: shorten(clean(&raw.contents)),
            url: raw.url,
        })
        .collect()
}

async fn fetch(steam: Option<&str>, title: &str) -> Result<News> {
    let (id, matched) = match steam {
        Some(id) => (id.to_owned(), None),
        None => {
            let term = editions::clean_title(title);
            let found = requirements::get(requirements::SEARCH, &[("term", term)]).await?;
            let Some((id, name)) = requirements::pick(&found, title) else {
                return Ok(News::default());
            };
            (id, Some(name))
        }
    };
    let answer: Answer = HTTP
        .get(NEWS)
        .query(&[("appid", id.as_str()), ("count", COUNT), ("feeds", FEED)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(News {
        items: read(answer),
        matched,
    })
}

/// O que está guardado e se ainda vale sem perguntar de novo.
fn cached(conn: &Connection, key: &str) -> Result<Option<(News, bool)>> {
    let row: Option<(String, bool)> = conn
        .query_row(
            "SELECT response, fetched_at > datetime('now', '-6 hours')
               FROM metadata_cache WHERE source = ?1 AND key = ?2",
            (CACHE, key),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(json, fresh)| Some((serde_json::from_str(&json).ok()?, fresh))))
}

fn save(conn: &Connection, key: &str, news: &News) -> Result<()> {
    conn.execute(
        "INSERT INTO metadata_cache (source, key, response) VALUES (?1, ?2, ?3)
         ON CONFLICT (source, key) DO UPDATE SET
             response = excluded.response, fetched_at = datetime('now')",
        (CACHE, key, serde_json::json!(news).to_string()),
    )?;
    Ok(())
}

/// O nome do jogo e o número dele na Steam, se houver uma cópia de lá.
fn game(conn: &Connection, group: i64) -> Result<(String, Option<String>)> {
    conn.query_row(
        "SELECT gr.title, (SELECT c.store_game_id FROM copies c
                             JOIN games g ON g.id = c.game_id
                            WHERE g.group_id = gr.id AND c.store = 'steam'
                              AND g.kind NOT IN ('test', 'extra')
                            ORDER BY g.kind = 'main' DESC, c.id LIMIT 1)
           FROM game_groups gr WHERE gr.id = ?1",
        [group],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| Error::Action("o jogo não está mais na biblioteca".into()))
}

pub async fn of_game(app: &AppHandle, group: i64) -> Result<News> {
    let db = app.state::<Database>();
    let (title, steam, key, saved) = {
        let conn = db.lock();
        let (title, steam) = game(&conn, group)?;
        let key = steam
            .clone()
            .unwrap_or_else(|| format!("nome:{}", normalize_title(&title)));
        let saved = cached(&conn, &key)?;
        (title, steam, key, saved)
    };
    if let Some((news, true)) = saved {
        return Ok(news);
    }
    match fetch(steam.as_deref(), &title).await {
        Ok(news) => {
            save(&db.lock(), &key, &news)?;
            Ok(news)
        }
        // Sem resposta, o que já se sabia é melhor que um erro.
        Err(e) => saved.map(|(news, _)| news).ok_or(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_text_and_drops_the_markup() {
        let contents = "[h1]Update 1.2[/h1] {STEAM_CLAN_IMAGE}/123/a.png [list][*]Fixes &amp; more[/list] \
                        [url=https://example.com]notes[/url] https://example.com/x [PS5] [aberto";
        assert_eq!(
            clean(contents),
            "Update 1.2 Fixes & more notes [PS5] [aberto"
        );
    }

    #[test]
    fn keeps_paragraphs_apart_and_cuts_between_words() {
        assert_eq!(clean("[p]Hello,[/p][p]Today[/p]"), "Hello, Today");
        assert_eq!(shorten("curto".into()), "curto");
        let long = shorten("palavra ".repeat(100));
        assert!(long.ends_with("palavra…") && long.chars().count() <= EXCERPT + 1);
    }

    #[test]
    fn only_opens_steam_addresses() {
        assert!(page("https://store.steampowered.com/news/app/620").is_some());
        assert!(page("https://steamstore-a.akamaihd.net/news/externalpost/a/1").is_some());
        for url in [
            "http://store.steampowered.com/",
            "https://store.steampowered.com.example.com/",
            "file:///C:/a.exe",
            "",
        ] {
            assert!(page(url).is_none(), "{url}");
        }
    }

    #[test]
    fn reads_the_answer_of_the_news_service() {
        let answer: Answer = serde_json::from_value(serde_json::json!({"appnews": {
            "appid": 620,
            "newsitems": [
                {"gid": "1", "title": " Patch ", "url": "https://steamcommunity.com/a",
                 "contents": "[b]Novo[/b] mapa", "date": 1700000000, "feedname": FEED},
                {"gid": "2", "title": "Fora", "url": "https://example.com/", "date": 1}
            ]
        }}))
        .unwrap();
        assert_eq!(
            read(answer),
            [Item {
                title: "Patch".into(),
                date: 1_700_000_000,
                excerpt: "Novo mapa".into(),
                url: "https://steamcommunity.com/a".into(),
            }]
        );
    }
}
