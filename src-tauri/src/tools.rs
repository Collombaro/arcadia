//! Legendary, gogdl e Nile, empacotados como sidecars e chamados como processos
//! separados.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_shell::ShellExt;
use tauri_plugin_shell::process::{Command, CommandChild, CommandEvent};

use crate::error::{Error, Result};
use crate::library::Store;
use crate::session::Session;

/// Os .exe se descompactam a cada chamada, o que é lento com antivírus.
const VERSION_TIMEOUT: Duration = Duration::from_secs(60);
/// Passou disso sem o jogo aparecer, a CLI segue sozinha e a fila dela é liberada.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(90);
/// O jogo escreve na mesma saída da CLI: só o começo interessa.
const LAUNCH_LOG: usize = 64 * 1024;

/// Downloads em andamento, para não continuarem depois que a Arcádia fecha.
static STREAMING: LazyLock<Mutex<HashMap<u32, CommandChild>>> = LazyLock::new(Mutex::default);

fn stop_stream(pid: u32) {
    let child = STREAMING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&pid);
    if let Some(child) = child {
        let _ = child.kill();
    }
}

/// Ao fechar o app.
pub fn stop_all() {
    let children = std::mem::take(&mut *STREAMING.lock().unwrap_or_else(|e| e.into_inner()));
    for child in children.into_values() {
        let _ = child.kill();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Legendary,
    Gogdl,
    Nile,
}

pub struct Output {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    name: &'static str,
    store: Store,
    version: Option<String>,
    error: Option<String>,
}

impl Tool {
    pub const ALL: [Tool; 3] = [Tool::Legendary, Tool::Gogdl, Tool::Nile];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Legendary => "legendary",
            Tool::Gogdl => "gogdl",
            Tool::Nile => "nile",
        }
    }

    pub fn store(self) -> Store {
        match self {
            Tool::Legendary => Store::Epic,
            Tool::Gogdl => Store::Gog,
            Tool::Nile => Store::Amazon,
        }
    }

    /// Cada CLI guarda sua configuração dentro da pasta da Arcádia, sem tocar na
    /// de uma instalação própria ou do Heroic.
    fn config_env(self) -> &'static str {
        match self {
            Tool::Legendary => "LEGENDARY_CONFIG_PATH",
            Tool::Gogdl => "GOGDL_CONFIG_PATH",
            Tool::Nile => "NILE_CONFIG_PATH",
        }
    }

    pub fn fail(self, reason: impl ToString) -> Error {
        Error::Tool {
            store: self.store(),
            reason: reason.to_string(),
        }
    }

    /// Reconhece, no que a CLI escreve, um problema que a pessoa consegue resolver.
    pub fn diagnose(self, line: &str) -> Option<Error> {
        let line = line.to_lowercase();
        let has = |needles: &[&str]| needles.iter().any(|needle| line.contains(needle));
        // "Potentially not enough" é só um aviso do Legendary.
        if !line.contains("potentially")
            && has(&[
                "not enough available disk space",
                "not enough disk space",
                "not enough space available",
                "no space left on device",
                "[winerror 112]",
            ])
        {
            return Some(Error::DiskFull);
        }
        // Vem antes: sem internet, o Legendary também diz que o login falhou.
        if has(&[
            "http request for login failed",
            "max retries exceeded",
            "getaddrinfo failed",
            "name resolution",
        ]) {
            return Some(Error::Offline);
        }
        has(&[
            "no longer valid",
            "not logged in",
            "no saved credentials",
            "login failed",
            "failed to refresh credentials",
        ])
        .then_some(Error::Session(self.store()))
    }

    pub fn config_dir<R: Runtime>(self, app: &AppHandle<R>) -> Result<PathBuf> {
        let dir = app.path().app_data_dir()?.join("tools").join(self.name());
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// Como `run`, com o login guardado no cofre disponível durante a chamada.
    pub async fn run_logged_in<R: Runtime>(
        self,
        app: &AppHandle<R>,
        args: &[&str],
        timeout: Duration,
    ) -> Result<Output> {
        let session = Session::open(self, self.config_dir(app)?).await?;
        let output = self.run(app, args, timeout).await;
        session.close()?;
        output
    }

    fn command<R: Runtime>(self, app: &AppHandle<R>, args: &[&str]) -> Result<Command> {
        let config_dir = self.config_dir(app)?;
        Ok(app
            .shell()
            .sidecar(self.name())
            .map_err(|e| self.fail(e))?
            .args(args)
            .env(self.config_env(), config_dir.as_os_str())
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUNBUFFERED", "1")
            .current_dir(&config_dir))
    }

    pub async fn run<R: Runtime>(
        self,
        app: &AppHandle<R>,
        args: &[&str],
        timeout: Duration,
    ) -> Result<Output> {
        // Em grupo: o programa que se vê é só uma casca, e quem trabalha é o filho dele.
        let (mut events, child) = self
            .command(app, args)?
            .set_raw_out(true)
            .set_process_group(true)
            .spawn()
            .map_err(|e| self.fail(e))?;

        let (mut stdout, mut stderr, mut code) = (Vec::new(), Vec::new(), None);
        let collect = async {
            while let Some(event) = events.recv().await {
                match event {
                    CommandEvent::Stdout(bytes) => stdout.extend(bytes),
                    CommandEvent::Stderr(bytes) => stderr.extend(bytes),
                    CommandEvent::Error(e) => return Err(self.fail(e)),
                    CommandEvent::Terminated(end) => code = end.code,
                    _ => {}
                }
            }
            Ok(())
        };
        match tokio::time::timeout(timeout, collect).await {
            Ok(result) => result?,
            Err(_) => {
                let _ = child.kill();
                return Err(self.fail(format!("sem resposta em {} s", timeout.as_secs())));
            }
        }
        Ok(Output {
            success: code == Some(0),
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        })
    }

    /// Chama a CLI que abre um jogo e volta quando `opened` disser que ele abriu. A CLI
    /// só termina quando o jogo fecha, então ela segue à parte, e o resultado é `None`.
    /// Se ela terminar antes, o resultado é o que ela disse.
    pub async fn launch<R: Runtime>(
        self,
        app: &AppHandle<R>,
        args: &[&str],
        mut opened: impl FnMut() -> bool,
    ) -> Result<Option<Output>> {
        let session = Session::open(self, self.config_dir(app)?).await?;
        // Sem grupo: o jogo é filho da CLI e não pode ser encerrado junto com ela.
        let (mut events, _child) = self
            .command(app, args)?
            .set_raw_out(true)
            .spawn()
            .map_err(|e| self.fail(e))?;
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let started = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let code = loop {
            tokio::select! {
                event = events.recv() => match event {
                    Some(CommandEvent::Stdout(bytes)) if stdout.len() < LAUNCH_LOG => stdout.extend(bytes),
                    Some(CommandEvent::Stderr(bytes)) if stderr.len() < LAUNCH_LOG => stderr.extend(bytes),
                    Some(CommandEvent::Terminated(end)) => break Some(end.code),
                    Some(_) => {}
                    None => break Some(None),
                },
                _ = tick.tick() => if opened() || started.elapsed() > LAUNCH_TIMEOUT {
                    break None;
                },
            }
        };
        session.close()?;
        let Some(code) = code else {
            // Sem ninguém lendo, a saída do jogo encheria e ele travaria.
            tauri::async_runtime::spawn(async move { while events.recv().await.is_some() {} });
            return Ok(None);
        };
        Ok(Some(Output {
            success: code == Some(0),
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        }))
    }

    /// Como `run_logged_in`, entregando cada linha da saída enquanto a CLI roda.
    /// `stop` é consultado a cada segundo; quando responde sim, a CLI e tudo o que ela
    /// abriu são encerrados e o resultado é `None`. Com `proxy`, a CLI baixa por ele.
    pub async fn stream<R: Runtime>(
        self,
        app: &AppHandle<R>,
        args: &[&str],
        proxy: Option<String>,
        mut on_line: impl FnMut(&str),
        mut stop: impl FnMut() -> bool,
    ) -> Result<Option<bool>> {
        let session = Session::open(self, self.config_dir(app)?).await?;
        let mut command = self.command(app, args)?;
        if let Some(proxy) = proxy {
            for name in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
                command = command.env(name, &proxy);
            }
        }
        let (mut events, child) = command
            .set_process_group(true)
            .spawn()
            .map_err(|e| self.fail(e))?;
        let pid = child.pid();
        STREAMING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(pid, child);
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let result = loop {
            tokio::select! {
                event = events.recv() => match event {
                    Some(CommandEvent::Stdout(bytes) | CommandEvent::Stderr(bytes)) => {
                        on_line(String::from_utf8_lossy(&bytes).trim_end());
                    }
                    Some(CommandEvent::Terminated(end)) => break Some(end.code == Some(0)),
                    Some(_) => {}
                    None => break Some(false),
                },
                _ = tick.tick() => if stop() {
                    stop_stream(pid);
                    break None;
                },
            }
        };
        STREAMING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&pid);
        session.close()?;
        Ok(result)
    }

    async fn version<R: Runtime>(self, app: &AppHandle<R>) -> Result<String> {
        let output = self.run(app, &["--version"], VERSION_TIMEOUT).await?;
        if !output.success {
            let detail = output.stderr.lines().last().unwrap_or("").trim().to_owned();
            return Err(self.fail(if detail.is_empty() {
                "saiu com erro".into()
            } else {
                detail
            }));
        }
        parse_version(&output.stdout)
            .ok_or_else(|| self.fail(format!("versão não reconhecida: {}", output.stdout.trim())))
    }

    pub async fn status<R: Runtime>(self, app: &AppHandle<R>) -> ToolStatus {
        let (version, error) = match self.version(app).await {
            Ok(version) => (Some(version), None),
            Err(e) => (None, Some(e.to_string())),
        };
        ToolStatus {
            name: self.name(),
            store: self.store(),
            version,
            error,
        }
    }
}

impl ToolStatus {
    pub fn ok(&self) -> bool {
        self.version.is_some()
    }
}

/// Primeira palavra com cara de versão: `legendary version "0.21.1", codename …`.
fn parse_version(output: &str) -> Option<String> {
    output
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()) && word.contains('.'))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::{Tool, parse_version};
    use crate::error::Fix;

    /// Frases copiadas do código das três ferramentas.
    #[test]
    fn recognizes_problems_the_person_can_solve() {
        let fix = |tool: Tool, line: &str| tool.diagnose(line).and_then(|e| e.fix());
        for (tool, line, expected) in [
            (
                Tool::Legendary,
                "[cli] CRITICAL:  ! Not enough available disk space! 1.00 GiB < 40.00 GiB",
                Some(Fix::Disk),
            ),
            (
                Tool::Legendary,
                "Potentially not enough available disk space! 1 GiB < 2 GiB",
                None,
            ),
            (
                Tool::Gogdl,
                "Unable to proceed, Not enough disk space",
                Some(Fix::Disk),
            ),
            (
                Tool::Nile,
                "ERROR [DOWNLOAD]: Not enough space available",
                Some(Fix::Disk),
            ),
            (
                Tool::Legendary,
                "[Core] ERROR: Stored credentials are no longer valid! Please login again.",
                Some(Fix::Login),
            ),
            (
                Tool::Legendary,
                "[Core] ERROR: HTTP request for login failed: X, please try again later.",
                Some(Fix::Retry),
            ),
            (Tool::Nile, "User not logged in", Some(Fix::Login)),
            (Tool::Legendary, "[cli] INFO: Login successful", None),
        ] {
            assert_eq!(fix(tool, line), expected, "{line}");
        }
    }

    #[test]
    fn parses_each_tool_output() {
        for (output, version) in [
            (
                "legendary version \"0.21.1\", codename \"Lowlife\"\r\n",
                "0.21.1",
            ),
            ("1.4.1\n", "1.4.1"),
            ("1.2.0 Robert Speedwagon\n", "1.2.0"),
        ] {
            assert_eq!(parse_version(output).as_deref(), Some(version));
        }
        assert_eq!(parse_version("erro"), None);
    }
}
