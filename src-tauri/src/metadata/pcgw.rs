//! PCGamingWiki: DRM, save na nuvem e português de cada loja, lidos do texto da
//! página. O site às vezes exige um navegador e recusa programas: aí a tela oferece
//! abrir a página.

use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::library::Store;
use crate::stores::HTTP;

const SITE: &str = "https://www.pcgamingwiki.com";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StoreFacts {
    /// `None` quando a página não fala dessa loja.
    pub drm: Option<String>,
    pub cloud_save: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    /// Português do Brasil: interface e legendas.
    pub portuguese: Option<String>,
    pub stores: Vec<(Store, StoreFacts)>,
}

impl Page {
    pub fn store(&self, store: Store) -> StoreFacts {
        self.stores
            .iter()
            .find(|(s, _)| *s == store)
            .map(|(_, facts)| facts.clone())
            .unwrap_or_default()
    }
}

/// Parâmetros de cada `{{nome|…}}`, sem os modelos aninhados atrapalharem a divisão.
fn templates<'a>(text: &'a str, name: &str) -> Vec<Vec<&'a str>> {
    let open = format!("{{{{{name}");
    let mut found = Vec::new();
    for (start, _) in text.match_indices(&open) {
        let body = &text[start + open.len()..];
        let (mut depth, mut last, mut fields) = (0, 0, Vec::new());
        let bytes = body.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match &bytes[i..(i + 2).min(bytes.len())] {
                b"{{" | b"[[" => {
                    depth += 1;
                    i += 2;
                }
                b"}}" | b"]]" if depth > 0 => {
                    depth -= 1;
                    i += 2;
                }
                b"}}" => {
                    fields.push(body[last..i].trim());
                    break;
                }
                _ => {
                    if bytes[i] == b'|' && depth == 0 {
                        fields.push(body[last..i].trim());
                        last = i + 1;
                    }
                    i += 1;
                }
            }
        }
        // O primeiro é o que vem entre o nome e o primeiro `|`.
        if fields.first() == Some(&"") {
            found.push(fields.split_off(1));
        }
    }
    found
}

fn named<'a>(fields: &[&'a str], name: &str) -> Option<&'a str> {
    fields.iter().find_map(|field| {
        let (key, value) = field.split_once('=')?;
        (key.trim().eq_ignore_ascii_case(name)).then(|| value.trim())
    })
}

fn store_named(text: &str) -> Option<Store> {
    let text = text.to_lowercase();
    match text.as_str() {
        "steam" => Some(Store::Steam),
        "gog" | "gog.com" => Some(Store::Gog),
        "epic" | "epic games store" | "egs" => Some(Store::Epic),
        "amazon" | "amazon games" | "prime gaming" => Some(Store::Amazon),
        _ => None,
    }
}

fn drm_name(text: &str) -> String {
    let lower = text.to_lowercase();
    if lower.contains("drm-free") || lower.contains("drm free") {
        return "sem DRM".into();
    }
    // Tira ligações, notas e modelos.
    text.split(['<', '{', '[', ','])
        .next()
        .unwrap_or("")
        .trim()
        .to_owned()
}

pub fn parse(title: &str, text: &str) -> Page {
    let mut page = Page {
        title: title.to_owned(),
        ..Page::default()
    };
    let cloud = templates(text, "Save game cloud syncing");
    let cloud_of = |key: &str| {
        let value = named(cloud.first()?, key)?.to_lowercase();
        match value.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    };
    let rows = templates(text, "Availability/row");
    for (store, key) in [
        (Store::Steam, "steam cloud"),
        (Store::Gog, "gog galaxy"),
        (Store::Epic, "epic games launcher"),
        (Store::Amazon, "amazon games"),
    ] {
        let drm = rows
            .iter()
            .find(|row| row.first().and_then(|s| store_named(s)) == Some(store))
            .and_then(|row| row.get(2))
            .map(|drm| drm_name(drm))
            .filter(|drm| !drm.is_empty());
        let facts = StoreFacts {
            drm,
            cloud_save: cloud_of(key),
        };
        if facts != StoreFacts::default() {
            page.stores.push((store, facts));
        }
    }
    page.portuguese = templates(text, "L10n/switch")
        .iter()
        .find(|row| {
            named(row, "language").is_some_and(|l| l.eq_ignore_ascii_case("Brazilian Portuguese"))
        })
        .map(|row| {
            let has = |key| named(row, key) == Some("true");
            let parts: Vec<&str> = [
                ("interface", "interface"),
                ("subtitles", "legendas"),
                ("audio", "dublagem"),
            ]
            .into_iter()
            .filter(|(key, _)| has(key))
            .map(|(_, name)| name)
            .collect();
            if parts.is_empty() {
                "não".to_owned()
            } else {
                parts.join(", ")
            }
        });
    page
}

/// A página do jogo, para abrir no navegador.
pub fn address(title: &str, steam_id: Option<&str>, gog_id: Option<&str>) -> String {
    match (steam_id, gog_id) {
        (Some(id), _) => format!("{SITE}/api/appid.php?appid={id}"),
        (None, Some(id)) => format!("{SITE}/api/gog.php?page={id}"),
        (None, None) => {
            let search = format!("{SITE}/w/index.php");
            Url::parse_with_params(&search, [("search", title)]).map_or(search, String::from)
        }
    }
}

/// O nome da página para onde o endereço de busca por id redireciona.
async fn page_by_id(api: &str, id: &str) -> Result<Option<String>> {
    let mut response = HTTP.get(format!("{SITE}/api/{api}{id}")).send().await?;
    if response.status() == StatusCode::FORBIDDEN {
        // Recusou o app, e não só este jogo.
        response = response.error_for_status()?;
    }
    let url = response.url();
    Ok(url
        .path()
        .strip_prefix("/wiki/")
        .map(|title| percent_decode(title).replace('_', " ")))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub async fn fetch(
    title: &str,
    steam_id: Option<&str>,
    gog_id: Option<&str>,
) -> Result<Option<Page>> {
    let mut name = None;
    if let Some(id) = steam_id {
        name = page_by_id("appid.php?appid=", id).await?;
    }
    if name.is_none()
        && let Some(id) = gog_id
    {
        name = page_by_id("gog.php?page=", id).await?;
    }
    let name = name.unwrap_or_else(|| title.to_owned());
    let response = HTTP
        .get(format!("{SITE}/w/api.php"))
        .query(&[
            ("action", "parse"),
            ("format", "json"),
            ("prop", "wikitext"),
            ("redirects", "true"),
            ("page", name.as_str()),
        ])
        .send()
        .await?
        .error_for_status()?;
    let json: serde_json::Value = response.json().await.map_err(Error::from)?;
    Ok(json["parse"]["wikitext"]["*"]
        .as_str()
        .map(|text| parse(json["parse"]["title"].as_str().unwrap_or(&name), text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_to_the_page_of_the_game() {
        assert!(address("Jogo", Some("620"), Some("7")).ends_with("appid.php?appid=620"));
        assert!(address("Jogo", None, Some("7")).ends_with("gog.php?page=7"));
        assert!(address("Um & Dois", None, None).ends_with("?search=Um+%26+Dois"));
    }

    #[test]
    fn reads_drm_cloud_and_portuguese() {
        let text = "{{Availability|\n{{Availability/row| Steam | 1 | Steam | note | | Windows }}\n\
            {{Availability/row| GOG | 2 | DRM-free | | | Windows }}\n}}\n\
            {{Save game cloud syncing\n|origin = false\n|steam cloud = true\n|gog galaxy = false\n}}\n\
            {{L10n|content=\n{{L10n/switch\n|language = Brazilian Portuguese\n|interface = true\n|audio = false\n|subtitles = true\n|notes = {{Refcheck|a|b}}\n}}\n}}";
        let page = parse("Jogo", text);
        assert_eq!(page.store(Store::Steam).drm.as_deref(), Some("Steam"));
        assert_eq!(page.store(Store::Steam).cloud_save, Some(true));
        assert_eq!(page.store(Store::Gog).drm.as_deref(), Some("sem DRM"));
        assert_eq!(page.store(Store::Gog).cloud_save, Some(false));
        assert_eq!(page.store(Store::Epic), StoreFacts::default());
        assert_eq!(page.portuguese.as_deref(), Some("interface, legendas"));
        assert_eq!(parse("Jogo", "nada").stores, []);
    }
}
