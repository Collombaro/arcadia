//! Registro de erros num arquivo na pasta de dados, para a tela de Configurações.
//! Só entram mensagens de erro, sem os parâmetros dos endereços, que podem levar chaves.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::error::Result;
use crate::library;

const NAME: &str = "arcadia.log";
/// Passou disso, o arquivo antigo vira `.1` e começa outro.
const MAX_BYTES: u64 = 1 << 20;
const TAIL_LINES: usize = 200;

static FILE: OnceLock<PathBuf> = OnceLock::new();

pub fn init(data_dir: &Path) {
    let _ = FILE.set(data_dir.join(NAME));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        error("falha interna", &info.to_string());
        previous(info);
    }));
}

fn append(path: &Path, context: &str, message: &str) -> std::io::Result<()> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        std::fs::rename(path, path.with_extension("log.1"))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let message = without_queries(&message.replace('\n', " "));
    // Uma escrita só: duas lojas falhando juntas não embaralham as linhas.
    file.write_all(format!("{}\t{context}: {message}\n", stamp(now)).as_bytes())
}

/// As ferramentas das lojas escrevem o endereço inteiro quando a rede falha, e depois
/// do `?` pode vir um token. O registro acompanha os relatos de problema.
fn without_queries(message: &str) -> String {
    let words = message.split(' ').map(|word| match word.split_once('?') {
        Some((address, query)) if address.contains('/') && !query.is_empty() => {
            format!("{address}?…")
        }
        _ => word.to_owned(),
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Data e hora em UTC, sem trazer uma crate de calendário só para isso.
fn stamp(seconds: i64) -> String {
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Algoritmo de Howard Hinnant para o calendário civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

pub fn error(context: &str, message: &str) {
    if let Some(path) = FILE.get() {
        // Não há onde reclamar se o próprio registro falhar.
        let _ = append(path, context, message);
    }
}

/// Com o nome do jogo e a loja, para o registro fazer sentido fora deste PC.
pub fn game_error(app: &AppHandle, action: &str, copy: i64, message: &str) {
    let game = library::copy_name(&app.state::<Database>().lock(), copy).unwrap_or_default();
    error(&format!("{action}, {game}"), message);
}

/// As últimas linhas, a mais nova primeiro.
pub fn tail(app: &AppHandle) -> Result<String> {
    let path = app.path().app_data_dir()?.join(NAME);
    let text = match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    Ok(text
        .lines()
        .rev()
        .take(TAIL_LINES)
        .collect::<Vec<_>>()
        .join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_one_dated_line_per_error() {
        assert_eq!(stamp(0), "1970-01-01 00:00:00Z");
        assert_eq!(stamp(1_709_251_199), "2024-02-29 23:59:59Z");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(NAME);
        append(&path, "teste", "um\ndois").unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        assert!(text.ends_with("teste: um dois\n"), "{text}");
    }

    #[test]
    fn keeps_tokens_in_addresses_out() {
        let line = "Max retries exceeded with url: /token?id=1&refresh_token=abc (Caused by x)";
        assert_eq!(
            without_queries(line),
            "Max retries exceeded with url: /token?… (Caused by x)"
        );
        let plain = "e agora? o jogo e/ou a loja sumiu?";
        assert_eq!(without_queries(plain), plain);
    }
}
