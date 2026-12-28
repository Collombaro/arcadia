//! O status no Discord: o jogo aberto pela Arcádia, contado ao Discord deste PC pelo
//! canal local dele. Vem desligado. Nada vai pela rede a partir da Arcádia.
//!
//! O Discord apaga o status quando o canal fecha, então basta guardar a ligação
//! enquanto o jogo estiver aberto.

use std::io;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// O número público do aplicativo da Arcádia no portal do Discord. Vazio, nada é
/// enviado.
const APP_ID: &str = "1586816595550798006";
const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
/// Uma resposta do Discord maior que isso não é lida.
const MAX_ANSWER: u32 = 64 * 1024;
/// Um Discord travado não pode segurar o acompanhamento do jogo.
const PATIENCE: Duration = Duration::from_secs(5);

/// A ligação aberta. Soltar apaga o status.
#[cfg(windows)]
pub type Presence = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(not(windows))]
pub type Presence = tokio::net::UnixStream;

/// Uma mensagem do canal: o tipo, o tamanho e o JSON.
async fn send(pipe: &mut (impl AsyncWrite + Unpin), op: u32, body: &Value) -> io::Result<()> {
    let body = body.to_string().into_bytes();
    let mut message = Vec::with_capacity(body.len() + 8);
    message.extend(op.to_le_bytes());
    message.extend((body.len() as u32).to_le_bytes());
    message.extend(body);
    pipe.write_all(&message).await
}

async fn receive(pipe: &mut (impl AsyncRead + Unpin)) -> io::Result<(u32, Value)> {
    let mut head = [0; 8];
    pipe.read_exact(&mut head).await?;
    let (op, length) = head.split_at(4);
    let op = u32::from_le_bytes(op.try_into().map_err(io::Error::other)?);
    let length = u32::from_le_bytes(length.try_into().map_err(io::Error::other)?);
    if length > MAX_ANSWER {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; length as usize];
    pipe.read_exact(&mut body).await?;
    Ok((op, serde_json::from_slice(&body)?))
}

/// O que aparece no perfil: o nome do jogo e há quanto tempo ele está aberto.
fn activity(title: &str, since: i64) -> Value {
    let mut activity = json!({ "timestamps": { "start": since } });
    // O Discord recusa textos com menos de 2 ou mais de 128 caracteres.
    let title: String = title.trim().chars().take(128).collect();
    if title.chars().count() >= 2 {
        activity["details"] = title.into();
    }
    activity
}

async fn hello(
    pipe: &mut (impl AsyncRead + AsyncWrite + Unpin),
    app: &str,
    title: &str,
    since: i64,
) -> io::Result<()> {
    send(pipe, HANDSHAKE, &json!({ "v": 1, "client_id": app })).await?;
    let (op, answer) = receive(pipe).await?;
    if op != FRAME || answer["evt"] != "READY" {
        return Err(io::ErrorKind::ConnectionRefused.into());
    }
    set(pipe, title, since).await
}

async fn set(
    pipe: &mut (impl AsyncRead + AsyncWrite + Unpin),
    title: &str,
    since: i64,
) -> io::Result<()> {
    let set = json!({
        "cmd": "SET_ACTIVITY",
        "nonce": "arcadia",
        "args": { "pid": std::process::id(), "activity": activity(title, since) },
    });
    send(pipe, FRAME, &set).await?;
    // Sem ler a resposta, o Discord pode não aplicar o pedido.
    receive(pipe).await.map(drop)
}

/// O Discord atende em um de dez canais, conforme quantos estão abertos.
#[cfg(windows)]
async fn open(number: u8) -> io::Result<Presence> {
    tokio::net::windows::named_pipe::ClientOptions::new()
        .open(format!(r"\\.\pipe\discord-ipc-{number}"))
}

#[cfg(not(windows))]
async fn open(number: u8) -> io::Result<Presence> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
    Presence::connect(std::path::Path::new(&folder).join(format!("discord-ipc-{number}"))).await
}

async fn connect(title: &str, since: i64) -> Option<Presence> {
    if APP_ID.is_empty() {
        return None;
    }
    for number in 0..10 {
        let Ok(mut pipe) = open(number).await else {
            continue;
        };
        if hello(&mut pipe, APP_ID, title, since).await.is_ok() {
            return Some(pipe);
        }
    }
    None
}

/// Mostra o jogo, ou confere se ele continua lá. Sem o Discord aberto `shown` fica
/// vazio, o que não é um erro, e a próxima chamada tenta de novo. Passado o prazo,
/// a ligação é fechada.
pub async fn keep(shown: &mut Option<Presence>, title: &str, since: i64) {
    // Tirada daqui enquanto é usada: se o prazo vencer, ela é solta junto.
    let open = shown.take();
    let renew = async {
        if let Some(mut pipe) = open
            && set(&mut pipe, title, since).await.is_ok()
        {
            return Some(pipe);
        }
        connect(title, since).await
    };
    *shown = tokio::time::timeout(PATIENCE, renew).await.ok().flatten();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::async_runtime::block_on;

    /// Uma ponta para a Arcádia, a outra já com o que o Discord responderia.
    async fn discord(answers: &[Value]) -> (tokio::io::DuplexStream, tokio::io::DuplexStream) {
        let (ours, mut theirs) = tokio::io::duplex(4096);
        for answer in answers {
            send(&mut theirs, FRAME, answer).await.unwrap();
        }
        (ours, theirs)
    }

    #[test]
    fn greets_and_sets_the_game() {
        block_on(async {
            let answers = [json!({"evt": "READY"}), json!({"cmd": "SET_ACTIVITY"})];
            let (mut pipe, mut other) = discord(&answers).await;
            hello(&mut pipe, "123", "Celeste", 1_700_000_000)
                .await
                .unwrap();
            let (op, handshake) = receive(&mut other).await.unwrap();
            assert_eq!((op, &handshake["client_id"]), (HANDSHAKE, &json!("123")));
            let (op, set) = receive(&mut other).await.unwrap();
            assert_eq!(op, FRAME);
            assert_eq!(
                set["args"]["activity"],
                json!({"details": "Celeste", "timestamps": {"start": 1_700_000_000}})
            );
        });
    }

    #[test]
    fn gives_up_when_refused() {
        block_on(async {
            let refusal = [json!({"code": 4000, "message": "Invalid Client ID"})];
            let (mut pipe, _other) = discord(&refusal).await;
            assert!(hello(&mut pipe, "0", "Celeste", 0).await.is_err());
        });
        assert!(activity("A", 0).get("details").is_none());
    }
}
