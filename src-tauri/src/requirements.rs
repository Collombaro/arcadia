//! Os requisitos que a página da loja informa, ao lado do que este computador tem.
//!
//! Memória, disco, versão do Windows e memória de vídeo são números e dá para
//! comparar. Processador e placa são nomes: aparecem lado a lado, sem veredito.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sysinfo::{CpuRefreshKind, Disks, Gpus, MemoryRefreshKind, RefreshKind, System};
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::editions;
use crate::error::{Error, Result};
use crate::library::{Store, normalize_title};
use crate::stores::HTTP;

const DETAILS: &str = "https://store.steampowered.com/api/appdetails";
pub(crate) const SEARCH: &str = "https://store.steampowered.com/api/storesearch/";
const GOG: &str = "https://api.gog.com/v2/games";
const CACHE: &str = "requisitos";
const GIB: f64 = (1u64 << 30) as f64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Os,
    Cpu,
    Memory,
    Gpu,
    Disk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Ok,
    Short,
    /// Não dá para comparar sozinho.
    Unknown,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Hardware {
    pub os: Option<String>,
    pub cpu: Option<String>,
    pub gpu: Option<String>,
    /// Bytes.
    pub memory: u64,
    pub video_memory: Option<u64>,
    /// O disco com mais espaço livre: nome e bytes.
    pub disk: Option<(String, u64)>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub part: Part,
    pub minimum: Option<String>,
    pub recommended: Option<String>,
    pub yours: Option<String>,
    pub minimum_verdict: Verdict,
    pub recommended_verdict: Verdict,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub lines: Vec<Line>,
    /// Texto corrido, quando a página não separa os itens.
    pub text: Option<String>,
    /// De qual loja são os dados.
    pub source: Store,
    /// Nome na Steam, quando o jogo foi achado lá pelo nome.
    pub matched: Option<String>,
}

/// O que fica guardado da página da loja.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Page {
    minimum: String,
    recommended: String,
    matched: Option<String>,
}

pub fn hardware() -> Hardware {
    let system = System::new_with_specifics(
        RefreshKind::nothing()
            .with_memory(MemoryRefreshKind::nothing().with_ram())
            .with_cpu(CpuRefreshKind::nothing()),
    )
    .ok();
    // Num notebook há duas placas: vale a de mais memória.
    let gpu = Gpus::new_with_refreshed_list().ok().and_then(|gpus| {
        gpus.iter()
            .filter(|gpu| gpu.model().is_some())
            .max_by_key(|gpu| gpu.total_memory())
            .map(|gpu| (gpu.model().unwrap_or("").to_owned(), gpu.total_memory()))
    });
    let disk = Disks::new_with_refreshed_list().ok().and_then(|disks| {
        disks
            .iter()
            .max_by_key(|disk| disk.available_space())
            .map(|disk| {
                let name = disk.mount_point().display().to_string();
                (
                    name.trim_end_matches('\\').to_owned(),
                    disk.available_space(),
                )
            })
    });
    let (gpu, video_memory) = gpu.unzip();
    Hardware {
        os: System::os_version().ok().map(|version| {
            let name = if cfg!(windows) { "Windows" } else { "Linux" };
            format!("{name} {}", version.split(' ').next().unwrap_or(""))
        }),
        cpu: system.as_ref().and_then(|system| {
            let brand = system.cpus().first()?.brand().trim().to_owned();
            (!brand.is_empty()).then_some(brand)
        }),
        gpu,
        memory: system.map_or(0, |system| system.total_memory()),
        video_memory: video_memory.flatten().filter(|bytes| *bytes > 0),
        disk,
    }
}

/// Texto sem as marcas do HTML. `<br>` e fim de item viram quebra de linha.
pub(crate) fn plain(html: &str) -> String {
    let mut text = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        let tag = rest[start + 1..start + end].to_lowercase();
        if tag.starts_with("br") || tag.starts_with("/li") || tag.starts_with("/p") {
            text.push('\n');
        }
        rest = &rest[start + end + 1..];
    }
    if !rest.starts_with('<') {
        text.push_str(rest);
    }
    let text = [
        ("&nbsp;", " "),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&reg;", "®"),
        ("&trade;", "™"),
        // Por último, para não criar outra entidade.
        ("&amp;", "&"),
    ]
    .iter()
    .fold(text, |text, (from, to)| text.replace(from, to));
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn part(label: &str) -> Option<Part> {
    Some(match normalize_title(label).as_str() {
        "so" | "os" | "sistema operacional" | "sistema operativo" | "supported os" => Part::Os,
        "processador" | "procesador" | "processor" | "cpu" => Part::Cpu,
        "memoria" | "memory" | "ram" | "memoria ram" => Part::Memory,
        "placa de video" | "graphics" | "video card" | "video" | "graficos" | "tarjeta grafica" => {
            Part::Gpu
        }
        "armazenamento" | "storage" | "hard drive" | "hard disk space" | "espaco em disco"
        | "disco rigido" | "almacenamiento" | "disco duro" => Part::Disk,
        _ => return None,
    })
}

/// "Processador: Intel Core i5" por linha.
fn items(html: &str) -> Vec<(Part, String)> {
    plain(html)
        .lines()
        .filter_map(|line| {
            let (label, value) = line.split_once(':')?;
            let value = value.trim();
            (!value.is_empty()).then_some((part(label)?, value.to_owned()))
        })
        .collect()
}

/// Todos os tamanhos escritos no texto ("8 GB", "512MB"), em bytes.
fn sizes(text: &str) -> Vec<f64> {
    let text = text.to_uppercase().replace(',', ".");
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for (unit, factor) in [("GB", GIB), ("MB", GIB / 1024.0), ("TB", GIB * 1024.0)] {
        for (at, _) in text.match_indices(unit) {
            let head = text[..at].trim_end();
            let start = head
                .rfind(|c: char| !c.is_ascii_digit() && c != '.')
                .map_or(0, |i| {
                    i + head[i..].chars().next().map_or(1, char::len_utf8)
                });
            // "GBPS" é velocidade.
            let whole = bytes
                .get(at + 2)
                .is_none_or(|next| !next.is_ascii_alphabetic());
            if let (true, Ok(number)) = (whole, head[start..].trim_matches('.').parse::<f64>()) {
                found.push(number * factor);
            }
        }
    }
    found
}

/// O número da menor versão do Windows aceita. Vista e XP valem menos que 7.
fn windows(text: &str) -> Option<f64> {
    let text = normalize_title(&text.replace('.', "p"));
    let words: Vec<&str> = text.split(' ').collect();
    if !words.iter().any(|word| word.starts_with("win")) {
        return None;
    }
    words
        .iter()
        .filter_map(|word| {
            let word = word.trim_start_matches("windows").trim_start_matches("win");
            match word {
                "xp" => Some(5.0),
                "vista" => Some(6.0),
                "7" | "8" | "10" | "11" => word.parse().ok(),
                "8p1" => Some(8.1),
                _ => None,
            }
        })
        .reduce(f64::min)
}

fn at_least(have: f64, wanted: Option<f64>) -> Verdict {
    match wanted {
        Some(wanted) if have >= wanted => Verdict::Ok,
        Some(_) => Verdict::Short,
        None => Verdict::Unknown,
    }
}

fn judge(part: Part, text: Option<&str>, hardware: &Hardware) -> Verdict {
    let Some(text) = text else {
        return Verdict::Unknown;
    };
    let smallest = || sizes(text).into_iter().reduce(f64::min);
    match part {
        Part::Os => match hardware.os.as_deref().and_then(windows) {
            Some(version) => at_least(version, windows(text)),
            None => Verdict::Unknown,
        },
        // O Windows mostra um pouco menos do que os pentes têm.
        Part::Memory if hardware.memory > 0 => at_least(hardware.memory as f64 * 1.1, smallest()),
        Part::Disk => match &hardware.disk {
            Some((_, free)) => at_least(*free as f64, smallest()),
            None => Verdict::Unknown,
        },
        // Memória de sobra não quer dizer placa boa, mas a falta dela decide.
        Part::Gpu => match (hardware.video_memory, smallest()) {
            (Some(have), Some(wanted)) if (have as f64) * 1.1 < wanted => Verdict::Short,
            _ => Verdict::Unknown,
        },
        Part::Cpu | Part::Memory => Verdict::Unknown,
    }
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.0} GB", bytes as f64 / GIB)
}

fn yours(part: Part, hardware: &Hardware) -> Option<String> {
    match part {
        Part::Os => hardware.os.clone(),
        Part::Cpu => hardware.cpu.clone(),
        Part::Memory => (hardware.memory > 0).then(|| gigabytes(hardware.memory)),
        Part::Gpu => hardware
            .gpu
            .clone()
            .map(|name| match hardware.video_memory {
                Some(memory) => format!("{name}, {}", gigabytes(memory)),
                None => name,
            }),
        Part::Disk => hardware
            .disk
            .as_ref()
            .map(|(name, free)| format!("{} livres em {name}", gigabytes(*free))),
    }
}

fn report(page: Page, source: Store, hardware: &Hardware) -> Report {
    let (minimum, recommended) = (items(&page.minimum), items(&page.recommended));
    let find = |list: &[(Part, String)], part| {
        list.iter()
            .find(|(found, _)| *found == part)
            .map(|(_, text)| text.clone())
    };
    let lines: Vec<Line> = [Part::Os, Part::Cpu, Part::Memory, Part::Gpu, Part::Disk]
        .into_iter()
        .filter_map(|part| {
            let (minimum, recommended) = (find(&minimum, part), find(&recommended, part));
            if minimum.is_none() && recommended.is_none() {
                return None;
            }
            Some(Line {
                part,
                minimum_verdict: judge(part, minimum.as_deref(), hardware),
                recommended_verdict: judge(part, recommended.as_deref(), hardware),
                yours: yours(part, hardware),
                minimum,
                recommended,
            })
        })
        .collect();
    let text = lines
        .is_empty()
        .then(|| format!("{}\n{}", plain(&page.minimum), plain(&page.recommended)))
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    Report {
        lines,
        text,
        source,
        matched: page.matched,
    }
}

/// A resposta traz `[]` no lugar do objeto quando não há requisitos.
fn read_page(response: &serde_json::Value) -> Page {
    let field = |name: &str| {
        response
            .as_object()
            .and_then(|apps| apps.values().next())
            .and_then(|app| app.pointer(&format!("/data/pc_requirements/{name}")))
            .and_then(|html| html.as_str())
            .unwrap_or("")
            .to_owned()
    };
    Page {
        minimum: field("minimum"),
        recommended: field("recommended"),
        matched: None,
    }
}

/// Os requisitos do Windows na resposta da GOG, no mesmo formato de linhas da Steam. A
/// lista fica em `_embedded.supportedOperatingSystems`.
fn read_gog(response: &serde_json::Value) -> Page {
    let list = |value: &serde_json::Value| value.as_array().cloned().unwrap_or_default();
    let systems = list(&response["_embedded"]["supportedOperatingSystems"]);
    let windows = systems
        .iter()
        .find(|system| system["operatingSystem"]["name"] == "windows");
    let mut page = Page::default();
    for need in windows.map_or_else(Vec::new, |system| list(&system["systemRequirements"])) {
        let mut text = String::new();
        for item in list(&need["requirements"]) {
            // O rótulo vem traduzido; o `id`, não.
            let label = match item["id"].as_str() {
                Some("system") => "OS",
                Some("processor") => "Processor",
                Some("memory") => "Memory",
                Some("graphics") => "Graphics",
                Some("storage") => "Storage",
                _ => continue,
            };
            if let Some(value) = item["description"].as_str() {
                text.push_str(&format!("{label}: {value}<br>"));
            }
        }
        match need["type"].as_str() {
            Some("minimum") => page.minimum = text,
            Some("recommended") => page.recommended = text,
            _ => {}
        }
    }
    page
}

/// Entre os resultados da busca da loja, o jogo de mesmo nome.
pub(crate) fn pick(response: &serde_json::Value, title: &str) -> Option<(String, String)> {
    let wanted = editions::parse(title).base;
    response
        .get("items")?
        .as_array()?
        .iter()
        .filter_map(|item| Some((item.get("id")?.as_i64()?, item.get("name")?.as_str()?)))
        .find(|(_, name)| !wanted.is_empty() && editions::parse(name).base == wanted)
        .map(|(id, name)| (id.to_string(), name.to_owned()))
}

pub(crate) async fn get(url: &str, query: &[(&str, &str)]) -> Result<serde_json::Value> {
    Ok(HTTP
        .get(url)
        .query(query)
        .query(&[("l", crate::lang::steam()), ("cc", "BR")])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

async fn fetch_gog(id: &str) -> Result<Page> {
    let response = HTTP
        .get(format!("{GOG}/{id}"))
        .query(&[("locale", crate::lang::tag())])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(read_gog(&response))
}

async fn fetch(steam: Option<&str>, title: &str) -> Result<Page> {
    let (id, matched) = match steam {
        Some(id) => (id.to_owned(), None),
        None => {
            let found = get(SEARCH, &[("term", editions::clean_title(title))]).await?;
            let Some((id, name)) = pick(&found, title) else {
                return Ok(Page::default());
            };
            (id, Some(name))
        }
    };
    let details = get(DETAILS, &[("appids", &id), ("filters", "basic")]).await?;
    Ok(Page {
        matched,
        ..read_page(&details)
    })
}

fn cached(conn: &Connection, key: &str) -> Result<Option<Page>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT response FROM metadata_cache WHERE source = ?1 AND key = ?2
                AND fetched_at > datetime('now', '-30 days')",
            (CACHE, key),
            |row| row.get(0),
        )
        .optional()?;
    Ok(json.and_then(|json| serde_json::from_str(&json).ok()))
}

fn save(conn: &Connection, key: &str, page: &Page) -> Result<()> {
    conn.execute(
        "INSERT INTO metadata_cache (source, key, response) VALUES (?1, ?2, ?3)
         ON CONFLICT (source, key) DO UPDATE SET
             response = excluded.response, fetched_at = datetime('now')",
        (CACHE, key, serde_json::json!(page).to_string()),
    )?;
    Ok(())
}

/// A página da GOG, quando a pessoa está olhando a cópia de lá. `None` se ela não
/// responder ou não disser nada: aí vale a da Steam.
async fn check_gog(app: &AppHandle, group: i64, store: Option<Store>) -> Result<Option<Page>> {
    let db = app.state::<Database>();
    let id: Option<String> = db
        .lock()
        .query_row(
            "SELECT c.store_game_id FROM copies c JOIN games g ON g.id = c.game_id
              WHERE g.group_id = ?1 AND c.store = 'gog' AND g.kind NOT IN ('test', 'extra')
                AND (?2 = 'gog' OR (?2 IS NULL AND NOT EXISTS (
                        SELECT 1 FROM copies s JOIN games o ON o.id = s.game_id
                         WHERE o.group_id = ?1 AND s.store = 'steam')))
              ORDER BY g.kind = 'main' DESC, c.id LIMIT 1",
            (group, store.map(Store::as_str)),
            |row| row.get(0),
        )
        .optional()?;
    let Some(id) = id else { return Ok(None) };
    let key = format!("gog:{id}");
    let saved = cached(&db.lock(), &key)?;
    let page = match saved {
        Some(page) => page,
        None => {
            let Ok(page) = fetch_gog(&id).await else {
                return Ok(None);
            };
            save(&db.lock(), &key, &page)?;
            page
        }
    };
    Ok((!page.minimum.is_empty() || !page.recommended.is_empty()).then_some(page))
}

pub async fn check(app: &AppHandle, group: i64, store: Option<Store>) -> Result<Report> {
    let db = app.state::<Database>();
    if let Some(page) = check_gog(app, group, store).await? {
        let hardware = tauri::async_runtime::spawn_blocking(hardware).await?;
        return Ok(report(page, Store::Gog, &hardware));
    }
    let (title, steam, key, saved) = {
        let conn = db.lock();
        let (title, steam): (String, Option<String>) = conn
            .query_row(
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
            .ok_or_else(|| Error::Action("o jogo não está mais na biblioteca".into()))?;
        let key = steam
            .clone()
            .unwrap_or_else(|| format!("nome:{}", normalize_title(&title)));
        let saved = cached(&conn, &key)?;
        (title, steam, key, saved)
    };
    let page = match saved {
        Some(page) => page,
        None => {
            let page = fetch(steam.as_deref(), &title).await?;
            save(&db.lock(), &key, &page)?;
            page
        }
    };
    let hardware = tauri::async_runtime::spawn_blocking(hardware).await?;
    Ok(report(page, Store::Steam, &hardware))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computer() -> Hardware {
        Hardware {
            os: Some("Windows 11".into()),
            cpu: Some("AMD Ryzen 5 5600".into()),
            gpu: Some("GeForce GTX 1650".into()),
            memory: (15.8 * GIB) as u64,
            video_memory: Some((4.0 * GIB) as u64),
            disk: Some(("D:".into(), (60.0 * GIB) as u64)),
        }
    }

    #[test]
    fn compares_what_is_a_number() {
        let response = serde_json::json!({"1": {"success": true, "data": {"pc_requirements": {
            "minimum": "<strong>Mínimos:</strong><br><ul class=\"bb_ul\"><li><strong>SO *:</strong> Windows 7/8.1/10 (64-bit)<br></li><li><strong>Processador:</strong> Intel&reg; Core i5-3570K &amp; AMD FX<br></li><li><strong>Memória:</strong> 16 GB de RAM<br></li><li><strong>Placa de vídeo:</strong> GTX 1060 6GB / RX 580 8 GB<br></li><li><strong>DirectX:</strong> Versão 12</li><li><strong>Armazenamento:</strong> 50 GB de espaço disponível</li></ul>",
            "recommended": "<strong>Recomendados:</strong><br><ul><li><strong>OS:</strong> Windows 11</li><li><strong>Memory:</strong> 32 GB RAM</li><li><strong>Storage:</strong> 70 GB available space</li></ul>"
        }}}});
        let report = report(read_page(&response), Store::Steam, &computer());
        let verdicts: Vec<_> = report
            .lines
            .iter()
            .map(|l| (l.part, l.minimum_verdict, l.recommended_verdict))
            .collect();
        use Verdict::{Ok, Short, Unknown};
        assert_eq!(
            verdicts,
            [
                (Part::Os, Ok, Ok),
                (Part::Cpu, Unknown, Unknown),
                (Part::Memory, Ok, Short),
                (Part::Gpu, Short, Unknown),
                (Part::Disk, Ok, Short),
            ]
        );
        assert_eq!(
            report.lines[1].minimum.as_deref(),
            Some("Intel® Core i5-3570K & AMD FX")
        );
        assert_eq!(report.lines[4].yours.as_deref(), Some("60 GB livres em D:"));
        assert!(report.text.is_none());
    }

    #[test]
    fn reads_gog_and_names_the_fields_like_the_screen() {
        let response = serde_json::json!({"_embedded": {"supportedOperatingSystems": [
            {"operatingSystem": {"name": "osx"}, "systemRequirements": []},
            {"operatingSystem": {"name": "windows"}, "systemRequirements": [
                {"type": "minimum", "requirements": [
                    {"id": "system", "name": "Sistema:", "description": "Windows 10"},
                    {"id": "memory", "name": "Memória:", "description": "32 GB RAM"},
                    {"id": "other", "name": "Outros:", "description": "Mouse"}]}]}]}});
        let report = report(read_gog(&response), Store::Gog, &computer());
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["source"], "gog");
        assert_eq!(json["lines"][0]["minimumVerdict"], "ok");
        assert_eq!(json["lines"][1]["minimumVerdict"], "short");
        assert_eq!(json["lines"].as_array().unwrap().len(), 2);
        assert!(read_gog(&serde_json::json!({"erro": 1})).minimum.is_empty());
    }

    #[test]
    fn keeps_loose_text_and_missing_requirements() {
        let old = Page {
            minimum: "<p><strong>Minimum:</strong> 1.7 GHz, 512MB RAM</p>".into(),
            ..Page::default()
        };
        let old = report(old, Store::Steam, &computer());
        assert_eq!(old.text.as_deref(), Some("Minimum: 1.7 GHz, 512MB RAM"));
        let none = read_page(&serde_json::json!({"1": {"data": {"pc_requirements": []}}}));
        let none = report(none, Store::Steam, &computer());
        assert!(none.lines.is_empty() && none.text.is_none());
    }

    #[test]
    fn reads_sizes_and_windows_versions() {
        assert_eq!(sizes("512MB ou 1,5 GB"), [1.5 * GIB, 0.5 * GIB]);
        assert!(sizes("10 Gbps e DDR4").is_empty());
        assert_eq!(windows("Windows XP / Vista / 7"), Some(5.0));
        assert_eq!(windows("Win10 64-bit"), Some(10.0));
        assert_eq!(windows("Windows® 8.1"), Some(8.1));
        assert_eq!(windows("macOS 10"), None);
        assert_eq!(windows("64-bit Windows"), None);
    }

    #[test]
    fn picks_only_the_same_game_in_the_store_search() {
        let found = serde_json::json!({"items": [
            {"id": 1, "name": "Control Room"}, {"id": 2, "name": "Control Ultimate Edition"}]});
        assert_eq!(pick(&found, "Control").unwrap().0, "2");
        assert!(pick(&found, "Contra").is_none());
    }

    #[test]
    fn reads_this_computer() {
        assert!(hardware().memory > 0);
    }
}
