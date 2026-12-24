//! Comandos que a pessoa escreve para rodar antes e depois de um jogo.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Quanto o jogo espera pelo comando de antes.
const BEFORE_LIMIT: Duration = Duration::from_secs(60);
const AFTER_LIMIT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Scripts {
    pub before: Option<String>,
    pub after: Option<String>,
}

pub fn load(conn: &Connection, group: i64) -> Result<Scripts> {
    Ok(conn
        .query_row(
            "SELECT before_command, after_command FROM game_groups WHERE id = ?1",
            [group],
            |row| {
                Ok(Scripts {
                    before: row.get(0)?,
                    after: row.get(1)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

pub fn save(conn: &Connection, group: i64, scripts: &Scripts) -> Result<()> {
    let clean = |text: &Option<String>| {
        text.as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    conn.execute(
        "UPDATE game_groups SET before_command = ?2, after_command = ?3 WHERE id = ?1",
        (group, clean(&scripts.before), clean(&scripts.after)),
    )?;
    Ok(())
}

/// O jogo de uma cópia, com os comandos dele.
pub struct Plan {
    pub title: String,
    pub folder: Option<String>,
    pub scripts: Scripts,
}

pub fn plan(conn: &Connection, copy: i64) -> Result<Plan> {
    let (group, title, folder): (i64, String, Option<String>) = conn.query_row(
        "SELECT gr.id, gr.title, c.install_path FROM copies c
           JOIN games g ON g.id = c.game_id
           JOIN game_groups gr ON gr.id = g.group_id
          WHERE c.id = ?1",
        [copy],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(Plan {
        title,
        folder,
        scripts: load(conn, group)?,
    })
}

#[cfg(windows)]
fn shell(command: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut shell = Command::new("cmd");
    // Com /S o cmd tira só as aspas de fora, e o texto chega como foi escrito.
    shell
        .args(["/D", "/S", "/C"])
        .raw_arg(format!("\"{command}\""))
        .creation_flags(CREATE_NO_WINDOW);
    shell
}

#[cfg(not(windows))]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", command]);
    shell
}

/// Roda e espera. O comando recebe o nome e a pasta do jogo em `ARCADIA_JOGO` e
/// `ARCADIA_PASTA`.
fn run(command: &str, plan: &Plan, limit: Duration) -> Result<()> {
    let fail = |reason: String| Error::Action(format!("O comando \"{command}\" {reason}."));
    let mut shell = shell(command);
    shell
        // O nome vem da loja: com aspas, ele sairia de `"%ARCADIA_JOGO%"` e viraria comando.
        .env("ARCADIA_JOGO", plan.title.replace('"', "'"))
        .env("ARCADIA_PASTA", plan.folder.as_deref().unwrap_or(""))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(folder) = plan.folder.as_deref().filter(|f| Path::new(f).is_dir()) {
        shell.current_dir(folder);
    }
    let mut child = shell.spawn().map_err(|e| fail(format!("não abriu: {e}")))?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                let code = status.code().map_or("?".into(), |code| code.to_string());
                Err(fail(format!("falhou (código {code})")))
            };
        }
        if started.elapsed() > limit {
            // Fica rodando: pode ser um programa que acompanha o jogo.
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn before(plan: &Plan) -> Result<()> {
    match &plan.scripts.before {
        Some(command) => run(command, plan, BEFORE_LIMIT),
        None => Ok(()),
    }
}

pub fn after(plan: &Plan) -> Result<()> {
    match &plan.scripts.after {
        Some(command) => run(command, plan, AFTER_LIMIT),
        None => Ok(()),
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use crate::db::Database;

    #[test]
    fn runs_in_the_game_folder_and_reports_failure() {
        let dir = tempfile::tempdir().unwrap();
        let plan = |before: &str| Plan {
            title: "Jogo \"A\"".into(),
            folder: Some(dir.path().display().to_string()),
            scripts: Scripts {
                before: Some(before.into()),
                after: None,
            },
        };
        before(&plan("echo \"$ARCADIA_JOGO\" > saida.txt")).unwrap();
        let text = std::fs::read_to_string(dir.path().join("saida.txt")).unwrap();
        assert_eq!(text, "Jogo 'A'\n");
        let error = before(&plan("exit 3")).unwrap_err().to_string();
        assert!(error.contains("código 3"), "{error}");
        after(&plan("exit 3")).unwrap();
        // Quem passa do limite continua rodando e não prende o jogo.
        run("sleep 2", &plan(""), Duration::from_millis(50)).unwrap();
    }

    #[test]
    fn blank_commands_are_none() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = db.lock();
        conn.execute_batch(
            "INSERT INTO game_groups (id, title, title_normalized) VALUES (1, 'A', 'a')",
        )
        .unwrap();
        let written = Scripts {
            before: Some("  a.bat ".into()),
            after: Some("  ".into()),
        };
        save(&conn, 1, &written).unwrap();
        let read = load(&conn, 1).unwrap();
        assert_eq!(read.before.as_deref(), Some("a.bat"));
        assert_eq!(read.after, None);
        assert_eq!(load(&conn, 99).unwrap(), Scripts::default());
    }
}
