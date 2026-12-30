//! Preferências guardadas na tabela `settings`.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::bandwidth;
use crate::error::Result;
use crate::library::Store;
use crate::themes;

const CARD_SIZE: &str = "library.card_size";
const THEME: &str = "appearance.theme";
const LAYOUT: &str = "appearance.layout";
const NO_SHOTS: &str = "play.no_screenshots";
const NO_BACKUPS: &str = "saves.no_backups";
const NO_UPDATE_CHECK: &str = "update.no_check";
const CURRENCY: &str = "spending.currency";
const DISCORD: &str = "play.discord_status";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardSize {
    Small,
    #[default]
    Medium,
    Large,
}

/// O id de um tema de `themes.rs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ThemeId(pub String);

impl Default for ThemeId {
    fn default() -> Self {
        Self("grafite".into())
    }
}

/// Como a biblioteca se organiza na janela. Os desenhos estão em `layouts/`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Palco,
    Estante,
    Mesa,
    Vitrine,
    Painel,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub card_size: CardSize,
    pub theme: ThemeId,
    #[serde(default)]
    pub layout: Layout,
    /// Desliga o print do "Onde parei?".
    #[serde(default)]
    pub no_screenshots: bool,
    /// Desliga a cópia automática dos saves ao fechar um jogo.
    #[serde(default)]
    pub no_backups: bool,
    /// Não procura versão nova ao abrir.
    #[serde(default)]
    pub no_update_check: bool,
    /// Moeda dos gastos, como `BRL`. Vazio: a do idioma do app.
    #[serde(default)]
    pub currency: String,
    /// Mostra no Discord o jogo aberto pela Arcádia.
    #[serde(default)]
    pub discord_status: bool,
}

/// Regras da fila de downloads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Downloads {
    /// Início e fim, em minutos desde a meia-noite. `None`: a qualquer hora.
    pub window: Option<(u32, u32)>,
    pub pause_while_playing: bool,
    /// Limite de velocidade em KB/s. `None`: sem limite.
    #[serde(default)]
    pub speed_limit: Option<u32>,
}

const DOWNLOADS: &str = "downloads.rules";

pub fn downloads(conn: &Connection) -> Result<Downloads> {
    let saved: Option<Downloads> = read(conn, DOWNLOADS)?;
    Ok(saved.unwrap_or(Downloads {
        window: None,
        pause_while_playing: true,
        speed_limit: None,
    }))
}

pub fn save_downloads(conn: &Connection, rules: &Downloads) -> Result<()> {
    let mut rules = rules.clone();
    rules.speed_limit = rules.speed_limit.map(|kb| kb.max(bandwidth::MIN_KB));
    write(conn, DOWNLOADS, rules)
}

fn dir_key(store: Store) -> String {
    format!("install.dir.{}", store.as_str())
}

pub fn install_dir(conn: &Connection, store: Store) -> Result<Option<String>> {
    read(conn, &dir_key(store))
}

pub fn set_install_dir(conn: &Connection, store: Store, dir: &str) -> Result<()> {
    let dir = dir.trim().trim_matches('"');
    write(conn, &dir_key(store), (!dir.is_empty()).then_some(dir))
}

pub fn screenshots(conn: &Connection) -> Result<bool> {
    Ok(!read::<bool>(conn, NO_SHOTS)?)
}

pub fn backups(conn: &Connection) -> Result<bool> {
    Ok(!read::<bool>(conn, NO_BACKUPS)?)
}

/// Valor ausente ou irreconhecível volta ao padrão.
fn read<T: DeserializeOwned + Default>(conn: &Connection, key: &str) -> Result<T> {
    let value: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(value
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

fn write(conn: &Connection, key: &str, value: impl Serialize) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        (key, serde_json::json!(value).to_string()),
    )?;
    Ok(())
}

const VAULT_DIR: &str = "vault_dir";

/// Pasta do cofre de instaladores, quando a pessoa escolheu uma.
pub fn vault_dir(conn: &Connection) -> Result<Option<String>> {
    read(conn, VAULT_DIR)
}

pub fn set_vault_dir(conn: &Connection, path: &str) -> Result<()> {
    let path = path.trim();
    write(conn, VAULT_DIR, (!path.is_empty()).then_some(path))
}

pub fn load(conn: &Connection) -> Result<Settings> {
    Ok(Settings {
        card_size: read(conn, CARD_SIZE)?,
        theme: Some(read::<ThemeId>(conn, THEME)?)
            .filter(|theme| themes::exists(&theme.0))
            .unwrap_or_default(),
        layout: read(conn, LAYOUT)?,
        no_screenshots: read(conn, NO_SHOTS)?,
        no_backups: read(conn, NO_BACKUPS)?,
        no_update_check: read(conn, NO_UPDATE_CHECK)?,
        currency: read(conn, CURRENCY)?,
        discord_status: read(conn, DISCORD)?,
    })
}

pub fn save(conn: &Connection, settings: &Settings) -> Result<()> {
    write(conn, CARD_SIZE, settings.card_size)?;
    write(conn, THEME, &settings.theme)?;
    write(conn, LAYOUT, settings.layout)?;
    write(conn, NO_SHOTS, settings.no_screenshots)?;
    write(conn, NO_BACKUPS, settings.no_backups)?;
    write(conn, NO_UPDATE_CHECK, settings.no_update_check)?;
    write(conn, CURRENCY, &settings.currency)?;
    write(conn, DISCORD, settings.discord_status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    #[test]
    fn round_trips_and_survives_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = db.lock();
        assert_eq!(load(&conn).unwrap(), Settings::default());
        let large = Settings {
            card_size: CardSize::Large,
            theme: ThemeId("vinho".into()),
            layout: Layout::Mesa,
            no_screenshots: true,
            no_backups: true,
            no_update_check: true,
            currency: "USD".into(),
            discord_status: true,
        };
        save(&conn, &large).unwrap();
        save(&conn, &large).unwrap();
        assert_eq!(load(&conn).unwrap(), large);
        let stored = |value: &str| {
            conn.execute(
                "UPDATE settings SET value = ?1 WHERE key = ?2",
                [value, THEME],
            )
            .unwrap();
            load(&conn).unwrap().theme
        };
        // Como o banco já guardava antes dos temas em JSON.
        assert_eq!(stored(r#""vinho""#).0, "vinho");
        assert_eq!(stored(r#""nao-existe""#).0, "grafite");
        assert_eq!(stored("lixo").0, "grafite");
        conn.execute("UPDATE settings SET value = 'lixo'", [])
            .unwrap();
        assert_eq!(load(&conn).unwrap(), Settings::default());
    }

    #[test]
    fn reads_download_rules_saved_without_a_speed_limit() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = db.lock();
        let old = serde_json::json!({ "window": [60, 420], "pauseWhilePlaying": false });
        write(&conn, DOWNLOADS, old).unwrap();
        let mut rules = downloads(&conn).unwrap();
        assert_eq!(rules.window, Some((60, 420)));
        assert_eq!(rules.speed_limit, None);
        rules.speed_limit = Some(1);
        save_downloads(&conn, &rules).unwrap();
        let saved = downloads(&conn).unwrap().speed_limit;
        assert_eq!(saved, Some(bandwidth::MIN_KB));
    }
}
