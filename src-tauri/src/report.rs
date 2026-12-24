//! Relatos de problema. Vão para o servidor da Arcádia, que manda por e-mail: o
//! endereço de quem recebe não aparece aqui.

use std::path::Path;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::error::{Error, Result};
use crate::metadata::igdb;
use crate::stores::HTTP;
use crate::{lang, logs};

const LOG_LINES: usize = 40;
/// Folga para o limite de 20 mil do servidor.
const LOG_CHARS: usize = 15_000;

/// O que acompanha o relato. A tela mostra tudo antes de enviar.
#[derive(Serialize)]
pub struct Draft {
    details: String,
    log: String,
}

#[derive(Serialize, Deserialize)]
pub struct Report {
    text: String,
    contact: String,
    details: String,
    log: String,
}

/// `0.6.0 (d8c1560)`. Sem git na hora de gerar o app, só o número.
pub fn version(app: &AppHandle) -> String {
    let version = &app.package_info().version;
    match env!("ARCADIA_COMMIT") {
        "" => version.to_string(),
        commit => format!("{version} ({commit})"),
    }
}

pub fn draft(app: &AppHandle, schema: u32) -> Result<Draft> {
    let name = app.config().product_name.as_deref().unwrap_or("Arcádia");
    let log: Vec<String> = logs::tail(app)?
        .lines()
        .take(LOG_LINES)
        .map(str::to_owned)
        .collect();
    let log = anonymous(&log.join("\n"), &app.path().home_dir()?);
    Ok(Draft {
        details: format!(
            "{name} {}, db {schema}, {}, {}",
            version(app),
            system(),
            lang::tag()
        ),
        log: log.chars().take(LOG_CHARS).collect(),
    })
}

pub async fn send(report: &Report) -> Result<()> {
    let off = "O envio de relatos está fora do ar. Tente de novo mais tarde.";
    let server = igdb::server().ok_or(Error::Metadata(off))?;
    let response = HTTP
        .post(format!("{server}/v2/report"))
        .json(report)
        .send()
        .await
        .map_err(|_| {
            Error::Metadata("Não foi possível enviar o relato. Confira a internet e tente de novo.")
        })?;
    match response.status() {
        status if status.is_success() => Ok(()),
        StatusCode::TOO_MANY_REQUESTS => Err(Error::Metadata(
            "O limite de relatos de hoje foi atingido. Tente de novo amanhã.",
        )),
        _ => Err(Error::Metadata(off)),
    }
}

/// Troca a pasta da pessoa por `~`: no Windows, ela costuma ter o nome real.
fn anonymous(log: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    if home.len() < 4 {
        return log.to_owned();
    }
    // As formas em que um caminho aparece nas mensagens: normal, em JSON e com barras.
    log.replace(&home.replace('\\', "\\\\"), "~")
        .replace(&*home, "~")
        .replace(&home.replace('\\', "/"), "~")
}

#[cfg(windows)]
fn system() -> String {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    let build = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|key| key.get_value::<String, _>("CurrentBuild"))
        .unwrap_or_default();
    // O Registro do Windows 11 ainda diz "Windows 10".
    let version = if build.parse().unwrap_or(0) >= 22_000 {
        11
    } else {
        10
    };
    format!("Windows {version} ({build})")
}

#[cfg(not(windows))]
fn system() -> String {
    std::env::consts::OS.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_the_name_of_the_person() {
        let log =
            r#"erro em C:\Users\Ana Lima\a.txt, "C:\\Users\\Ana Lima\\b" e C:/Users/Ana Lima/c"#;
        assert_eq!(
            anonymous(log, Path::new(r"C:\Users\Ana Lima")),
            r#"erro em ~\a.txt, "~\\b" e ~/c"#
        );
        assert_eq!(anonymous("a/b", Path::new("/")), "a/b");
    }
}
