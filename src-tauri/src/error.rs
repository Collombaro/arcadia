use serde::{Serialize, Serializer};

use crate::library::Store;

/// O que resolve um erro. A interface transforma em botão.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fix {
    Login,
    /// Baixar em outro disco.
    Disk,
    Retry,
    /// Conferir os arquivos do jogo e baixar o que falta.
    Verify,
    /// Baixar a atualização do jogo.
    Update,
    Reinstall,
    /// Escolher de novo o programa de um jogo avulso.
    Program,
}

impl Fix {
    pub fn as_str(self) -> &'static str {
        match self {
            Fix::Login => "login",
            Fix::Disk => "disk",
            Fix::Retry => "retry",
            Fix::Verify => "verify",
            Fix::Update => "update",
            Fix::Reinstall => "reinstall",
            Fix::Program => "program",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("erro no banco de dados: {0}")]
    Database(#[from] rusqlite::Error),
    #[error(
        "o banco está na versão {found}, mais nova que a suportada ({supported}). Atualize a Arcádia."
    )]
    DatabaseTooNew { found: u32, supported: u32 },
    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("erro do Tauri: {0}")]
    Tauri(#[from] tauri::Error),
    #[error("erro no cofre de credenciais: {0}")]
    Keyring(#[from] keyring::Error),
    #[error("a credencial guardada está incompleta; conecte a conta de novo")]
    CorruptCredential,
    #[error("não foi possível abrir a pasta: {0}")]
    Opener(#[from] tauri_plugin_opener::Error),
    #[error("sem resposta da loja: {}", http_reason(.0))]
    Http(reqwest::Error),
    #[error("resposta inesperada da {store}: {reason}")]
    Response { store: Store, reason: String },
    #[error("não foi possível renovar o login na {0}. Confira a internet ou conecte de novo.")]
    Session(Store),
    #[error("a {0} recusou o login. Tente conectar de novo.")]
    LoginRefused(Store),
    #[error("Código não reconhecido. Copie todo o texto da página que aparece depois do login.")]
    EpicCode,
    #[error("{0}")]
    Steam(&'static str),
    #[error("{0}")]
    Metadata(&'static str),
    #[error("{0}")]
    Action(String),
    #[error("Falta espaço no disco para este jogo.")]
    DiskFull,
    #[error("A loja não respondeu. Confira a internet.")]
    Offline,
    #[error("{0}")]
    Fixable(&'static str, Fix),
    #[error("já existe uma sincronização ou um login em andamento")]
    Busy,
    #[error("o modo de exemplo não conecta contas")]
    Demo,
    #[error("a ligação com a {store} falhou: {reason}")]
    Tool { store: Store, reason: String },
}

impl Error {
    /// O site respondeu que não atende este app.
    pub fn refused(&self) -> bool {
        matches!(self, Error::Http(e) if e.status() == Some(reqwest::StatusCode::FORBIDDEN))
    }

    pub fn fix(&self) -> Option<Fix> {
        match self {
            Error::Session(_) | Error::LoginRefused(_) | Error::CorruptCredential => {
                Some(Fix::Login)
            }
            Error::DiskFull => Some(Fix::Disk),
            Error::Io(e) if e.kind() == std::io::ErrorKind::StorageFull => Some(Fix::Disk),
            Error::Offline | Error::Http(_) => Some(Fix::Retry),
            Error::Fixable(_, fix) => Some(*fix),
            _ => None,
        }
    }
}

/// Um erro com o que o resolve, para as telas que oferecem o conserto.
#[derive(Debug, Serialize)]
pub struct Problem {
    message: String,
    fix: Option<Fix>,
}

impl From<Error> for Problem {
    fn from(e: Error) -> Self {
        Self {
            fix: e.fix(),
            message: e.to_string(),
        }
    }
}

/// O endereço fica de fora porque pode levar a chave da Steam.
impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Error::Http(e.without_url())
    }
}

fn http_reason(e: &reqwest::Error) -> String {
    match e.status() {
        Some(status) => format!("HTTP {}", status.as_u16()),
        None if e.is_timeout() => "tempo esgotado".into(),
        None if e.is_connect() => "sem conexão".into(),
        None => e.to_string(),
    }
}

pub type Result<T> = std::result::Result<T, Error>;

// O Tauri manda o erro para a interface como texto.
impl Serialize for Error {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
