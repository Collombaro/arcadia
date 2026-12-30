//! Os mods que já estão instalados, para mostrar, e onde procurar outros. A Arcádia só
//! lê: não instala, não liga nem desliga. Os downloads do Nexus ficam em `nexus.rs`.
//!
//! Três origens: a Oficina Steam, o que o Vortex (Nexus Mods) colocou na pasta do
//! jogo e, no Minecraft, as instâncias do aplicativo do CurseForge.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::db::Database;
use crate::error::{Error, Result};
use crate::library::normalize_title;
use crate::nexus;
use crate::stores::{HTTP, vdf};

const DETAILS: &str =
    "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/";
const CACHE: &str = "oficina";
/// Itens por pergunta à Steam.
const BATCH: usize = 100;
/// Até onde procurar o registro do Vortex dentro da pasta do jogo, e quantas
/// entradas olhar ao todo, para uma pasta enorme não travar a tela.
const DEPTH: usize = 3;
const ENTRIES: usize = 20_000;
/// Um registro maior que isso não é lido.
const MAX_FILE: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Workshop,
    Vortex,
    Curseforge,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Mod {
    pub name: String,
    pub source: Source,
    /// O número do item na Oficina, para abrir a página dele.
    pub workshop: Option<String>,
    /// A instância do CurseForge em que ele está.
    pub instance: Option<String>,
}

fn read(path: &Path) -> Option<String> {
    let size = std::fs::metadata(path).ok()?.len();
    (size <= MAX_FILE).then(|| std::fs::read_to_string(path).ok())?
}

/// Os itens da Oficina que o cliente da Steam baixou para um jogo. `game` é a pasta
/// `steamapps/common/<jogo>`.
fn workshop_items(game: &Path, appid: &str) -> Vec<String> {
    let Some(steamapps) = game.parent().and_then(Path::parent) else {
        return Vec::new();
    };
    let file = steamapps.join(format!("workshop/appworkshop_{appid}.acf"));
    let Some(text) = read(&file) else {
        return Vec::new();
    };
    let file = vdf::parse(&text);
    let items = file
        .get("AppWorkshop")
        .and_then(|root| root.get("WorkshopItemsInstalled"));
    items
        .map(vdf::Value::entries)
        .unwrap_or_default()
        .iter()
        .map(|(id, _)| id.clone())
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .collect()
}

/// O Vortex dá à pasta do mod o nome do arquivo baixado do Nexus:
/// `Nome-12604-5-2-1572345`. Aqui só interessa o nome.
fn mod_name(source: &str) -> &str {
    let mut rest = source;
    while let Some((head, tail)) = rest.rsplit_once('-') {
        let version = !tail.is_empty()
            && tail.len() <= 12
            && tail
                .trim_start_matches('v')
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_digit());
        if !version || head.is_empty() {
            break;
        }
        rest = head;
    }
    rest.trim()
}

/// Os mods que o registro de implantação do Vortex cita.
fn read_vortex(json: &str) -> Vec<String> {
    let value: Value = serde_json::from_str(json).unwrap_or_default();
    value["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| file["source"].as_str())
        .map(|source| mod_name(source).to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}

/// `vortex.deployment.json`, ou `vortex.deployment.<tipo>.json`, até a profundidade
/// combinada. Atalhos não são seguidos.
fn vortex(game: &Path) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut folders = vec![(game.to_path_buf(), 0)];
    let mut seen = 0;
    while let Some((folder, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > ENTRIES {
                return names;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if kind.is_dir() && depth < DEPTH {
                folders.push((entry.path(), depth + 1));
            } else if kind.is_file()
                && name.starts_with("vortex.deployment.")
                && name.ends_with("json")
                && let Some(text) = read(&entry.path())
            {
                names.extend(read_vortex(&text));
            }
        }
    }
    names
}

/// Os mods de cada instância de Minecraft do CurseForge.
fn curseforge(instances: &Path) -> Vec<Mod> {
    let mut mods = BTreeMap::new();
    for entry in std::fs::read_dir(instances).into_iter().flatten().flatten() {
        let Some(text) = read(&entry.path().join("minecraftinstance.json")) else {
            continue;
        };
        let value: Value = serde_json::from_str(&text).unwrap_or_default();
        let instance = value["name"].as_str().map_or_else(
            || entry.file_name().to_string_lossy().into_owned(),
            str::to_owned,
        );
        for addon in value["installedAddons"].as_array().into_iter().flatten() {
            let name = addon["name"]
                .as_str()
                .or_else(|| addon["installedFile"]["fileName"].as_str())
                .or_else(|| addon["fileNameOnDisk"].as_str());
            if let Some(name) = name {
                mods.insert((instance.clone(), name.to_owned()), ());
            }
        }
    }
    mods.into_keys()
        .map(|(instance, name)| Mod {
            name,
            source: Source::Curseforge,
            workshop: None,
            instance: Some(instance),
        })
        .collect()
}

fn cached_names(conn: &Connection, ids: &[String]) -> Result<HashMap<String, String>> {
    let mut stmt =
        conn.prepare_cached("SELECT response FROM metadata_cache WHERE source = ?1 AND key = ?2")?;
    let mut names = HashMap::new();
    for id in ids {
        if let Some(name) = stmt.query_row((CACHE, id), |row| row.get(0)).optional()? {
            names.insert(id.clone(), name);
        }
    }
    Ok(names)
}

/// Os nomes na resposta da Steam. Item apagado da Oficina vem sem `title`.
fn read_names(response: &Value) -> Vec<(String, String)> {
    response["response"]["publishedfiledetails"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item["publishedfileid"].as_str()?;
            let title = item["title"].as_str()?.trim();
            (!title.is_empty()).then(|| (id.to_owned(), title.to_owned()))
        })
        .collect()
}

async fn ask_names(ids: &[String]) -> Result<Vec<(String, String)>> {
    let mut form = vec![("itemcount".to_owned(), ids.len().to_string())];
    form.extend(
        ids.iter()
            .enumerate()
            .map(|(i, id)| (format!("publishedfileids[{i}]"), id.clone())),
    );
    let response: Value = HTTP
        .post(DETAILS)
        .form(&form)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(read_names(&response))
}

/// Uma cópia instalada: loja, número nela e pasta.
type Installed = (String, String, Option<PathBuf>);

fn installed(conn: &Connection, group: i64) -> Result<(String, Vec<Installed>)> {
    let title = conn
        .query_row(
            "SELECT title FROM game_groups WHERE id = ?1",
            [group],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| Error::Action("o jogo não está mais na biblioteca".into()))?;
    let mut stmt = conn.prepare(
        "SELECT c.store, c.store_game_id, c.install_path FROM copies c
           JOIN games g ON g.id = c.game_id
          WHERE g.group_id = ?1 AND c.installed",
    )?;
    let rows = stmt.query_map([group], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get::<_, Option<String>>(2)?.map(PathBuf::from),
        ))
    })?;
    Ok((title, rows.collect::<rusqlite::Result<_>>()?))
}

/// Tudo o que dá para ver no disco, sem os nomes da Oficina.
fn scan(title: &str, copies: &[Installed], instances: Option<&Path>) -> Vec<Mod> {
    let mut workshop = BTreeSet::new();
    let mut nexus = BTreeSet::new();
    for (store, id, path) in copies {
        // Num jogo avulso o caminho é o do programa.
        let Some(path) = path.as_deref() else {
            continue;
        };
        if store == "steam" {
            workshop.extend(workshop_items(path, id));
        }
        if store != "manual" && path.is_dir() {
            nexus.extend(vortex(path));
        }
    }
    let mut mods: Vec<Mod> = workshop
        .into_iter()
        .map(|id| Mod {
            name: id.clone(),
            source: Source::Workshop,
            workshop: Some(id),
            instance: None,
        })
        .chain(nexus.into_iter().map(|name| Mod {
            name,
            source: Source::Vortex,
            workshop: None,
            instance: None,
        }))
        .collect();
    let title = normalize_title(title);
    if (title == "minecraft" || title.starts_with("minecraft java"))
        && let Some(instances) = instances
    {
        mods.extend(curseforge(instances));
    }
    mods
}

/// A pasta das instâncias de Minecraft do CurseForge.
fn instances() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(|home| PathBuf::from(home).join("curseforge/minecraft/Instances"))
}

/// O jogo tem algum mod, baixado ou instalado? Não usa a rede.
pub async fn any(app: &AppHandle, group: i64) -> Result<bool> {
    let (title, copies) = {
        let db = app.state::<Database>();
        let conn = db.lock();
        if !nexus::list(&conn, Some(group))?.is_empty() {
            return Ok(true);
        }
        installed(&conn, group)?
    };
    if copies.is_empty() {
        return Ok(false);
    }
    let found = tauri::async_runtime::spawn_blocking(move || {
        !scan(&title, &copies, instances().as_deref()).is_empty()
    });
    Ok(found.await?)
}

pub async fn of_game(app: &AppHandle, group: i64) -> Result<Vec<Mod>> {
    let db = app.state::<Database>();
    let (title, copies) = installed(&db.lock(), group)?;
    let mut mods =
        tauri::async_runtime::spawn_blocking(move || scan(&title, &copies, instances().as_deref()))
            .await?;
    let ids: Vec<String> = mods.iter().filter_map(|m| m.workshop.clone()).collect();
    let mut names = cached_names(&db.lock(), &ids)?;
    let unknown: Vec<String> = ids
        .into_iter()
        .filter(|id| !names.contains_key(id))
        .collect();
    for batch in unknown.chunks(BATCH) {
        // Sem a Steam, o item aparece pelo número.
        let Ok(found) = ask_names(batch).await else {
            break;
        };
        let conn = db.lock();
        for (id, name) in found {
            conn.execute(
                "INSERT OR REPLACE INTO metadata_cache (source, key, response) VALUES (?1, ?2, ?3)",
                (CACHE, &id, &name),
            )?;
            names.insert(id, name);
        }
    }
    for m in &mut mods {
        if let Some(name) = m.workshop.as_ref().and_then(|id| names.get(id)) {
            m.name = name.clone();
        }
    }
    mods.sort_by_cached_key(|m| (m.source as u8, m.instance.clone(), m.name.to_lowercase()));
    Ok(mods)
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Site {
    Workshop,
    Nexus,
    Curseforge,
}

/// Os jogos do CurseForge, com o endereço de cada um lá.
const CURSEFORGE: &[(&str, &str)] = &[
    ("american truck simulator", "american-truck-simulator"),
    ("ark survival ascended", "ark-survival-ascended"),
    ("hogwarts legacy", "hogwarts-legacy"),
    ("hytale", "hytale"),
    ("inzoi", "inzoi"),
    ("kerbal space program", "kerbal"),
    ("minecraft", "minecraft"),
    ("minecraft bedrock edition", "minecraft-bedrock"),
    ("minecraft dungeons", "minecraft-dungeons"),
    ("minecraft java edition", "minecraft"),
    ("palworld", "palworld"),
    ("pubg battlegrounds", "pubg-battlegrounds"),
    ("runescape dragonwilds", "runescape-dragonwilds"),
    ("starcraft ii", "sc2"),
    ("stardew valley", "stardewvalley"),
    ("terraria", "terraria"),
    ("the sims 4", "sims4"),
    ("world of tanks", "worldoftanks"),
    ("world of warcraft", "wow"),
];

/// A página do jogo no CurseForge, ou a lista de jogos dele.
fn curseforge_page(title: &str) -> String {
    let title = normalize_title(title);
    let slug = CURSEFORGE
        .iter()
        .find(|(name, _)| *name == title)
        .map_or("games", |(_, slug)| slug);
    format!("https://www.curseforge.com/{slug}")
}

pub async fn open_site(app: &AppHandle, group: i64, site: Site) -> Result<()> {
    if matches!(site, Site::Nexus) {
        return nexus::open_game(app, group).await;
    }
    let (title, copies) = installed(&app.state::<Database>().lock(), group)?;
    let page = match site {
        Site::Workshop => {
            let appid = copies
                .iter()
                .find(|(store, id, _)| store == "steam" && id.bytes().all(|b| b.is_ascii_digit()));
            match appid {
                Some((_, id, _)) => format!("https://steamcommunity.com/app/{id}/workshop/"),
                None => "https://steamcommunity.com/workshop/".to_owned(),
            }
        }
        _ => curseforge_page(&title),
    };
    Ok(app.opener().open_url(page, None::<&str>)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn keeps_only_the_name_of_a_nexus_download() {
        for (source, name) in [
            ("SkyUI-12604-5-2SE-1572345", "SkyUI"),
            ("A - Better Map-77-1-0", "A - Better Map"),
            ("Meu-Mod", "Meu-Mod"),
            ("Mod", "Mod"),
            ("-1", "-1"),
        ] {
            assert_eq!(mod_name(source), name);
        }
    }

    #[test]
    fn finds_workshop_vortex_and_curseforge_mods() {
        let dir = tempfile::tempdir().unwrap();
        let steamapps = dir.path().join("steamapps");
        let game = steamapps.join("common/Jogo");
        write(
            &steamapps.join("workshop/appworkshop_10.acf"),
            r#""AppWorkshop" { "appid" "10" "WorkshopItemsInstalled" { "555" { "size" "1" } "x" {} } }"#,
        );
        write(
            &game.join("Data/vortex.deployment.json"),
            r#"{"files":[{"relPath":"a","source":"SkyUI-12604-5-2"},{"relPath":"b","source":"SkyUI-12604-5-2"}]}"#,
        );
        write(&game.join("vortex.deployment.dll.json"), "{ estragado");
        let instances = dir.path().join("Instances");
        write(
            &instances.join("Pack/minecraftinstance.json"),
            r#"{"name":"Meu pack","installedAddons":[{"name":"Sodium"},{"fileNameOnDisk":"b.jar"}]}"#,
        );
        let copies = [("steam".to_owned(), "10".to_owned(), Some(game))];

        let found = scan("Jogo", &copies, Some(&instances));
        let names: Vec<_> = found.iter().map(|m| (m.source, m.name.as_str())).collect();
        assert_eq!(
            names,
            [(Source::Workshop, "555"), (Source::Vortex, "SkyUI")]
        );
        let minecraft = scan("Minecraft", &[], Some(&instances));
        assert_eq!(minecraft.len(), 2);
        assert_eq!(minecraft[0].instance.as_deref(), Some("Meu pack"));
    }

    #[test]
    fn knows_the_curseforge_page_of_a_game() {
        assert_eq!(
            curseforge_page("The Sims™ 4"),
            "https://www.curseforge.com/sims4"
        );
        assert_eq!(curseforge_page("Hades"), "https://www.curseforge.com/games");
    }

    #[test]
    fn reads_the_names_steam_answers() {
        let response = serde_json::json!({"response": {"publishedfiledetails": [
            {"publishedfileid": "555", "title": " Mapa "},
            {"publishedfileid": "9", "result": 9}
        ]}});
        assert_eq!(read_names(&response), [("555".into(), "Mapa".into())]);
    }
}
