//! O status no Discord: o jogo aberto pela Arcádia, contado ao Discord deste PC pelo
//! canal local dele. Vem desligado. Nada vai pela rede a partir da Arcádia.
//!
//! O Discord apaga o status quando o canal fecha, então basta guardar a ligação
//! enquanto o jogo estiver aberto.

use std::io::{self, Read, Write};

use serde_json::{Value, json};

/// O número público do aplicativo da Arcádia no portal do Discord. Vazio, nada é
/// enviado.
const APP_ID: &str = "1586816595550798006";
const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
/// Uma resposta do Discord maior que isso não é lida.
const MAX_ANSWER: u32 = 64 * 1024;

/// A ligação aberta. Soltar apaga o status.
#[cfg(windows)]
pub type Presence = std::fs::File;
#[cfg(not(windows))]
pub type Presence = std::os::unix::net::UnixStream;

/// Uma mensagem do canal: o tipo, o tamanho e o JSON.
fn send(pipe: &mut impl Write, op: u32, body: &Value) -> io::Result<()> {
    let body = body.to_string().into_bytes();
    let mut message = Vec::with_capacity(body.len() + 8);
    message.extend(op.to_le_bytes());
    message.extend((body.len() as u32).to_le_bytes());
    message.extend(body);
    pipe.write_all(&message)
}

fn receive(pipe: &mut impl Read) -> io::Result<(u32, Value)> {
    let mut head = [0; 8];
    pipe.read_exact(&mut head)?;
    let (op, length) = head.split_at(4);
    let op = u32::from_le_bytes(op.try_into().map_err(io::Error::other)?);
    let length = u32::from_le_bytes(length.try_into().map_err(io::Error::other)?);
    if length > MAX_ANSWER {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; length as usize];
    pipe.read_exact(&mut body)?;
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

fn hello(pipe: &mut (impl Read + Write), app: &str, title: &str, since: i64) -> io::Result<()> {
    send(pipe, HANDSHAKE, &json!({ "v": 1, "client_id": app }))?;
    let (op, answer) = receive(pipe)?;
    if op != FRAME || answer["evt"] != "READY" {
        return Err(io::ErrorKind::ConnectionRefused.into());
    }
    let set = json!({
        "cmd": "SET_ACTIVITY",
        "nonce": "arcadia",
        "args": { "pid": std::process::id(), "activity": activity(title, since) },
    });
    send(pipe, FRAME, &set)?;
    // Sem ler a resposta, o Discord pode não aplicar o pedido.
    receive(pipe).map(drop)
}

/// O Discord atende em um de dez canais, conforme quantos estão abertos.
#[cfg(windows)]
fn open(number: u8) -> io::Result<Presence> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\pipe\discord-ipc-{number}"))
}

#[cfg(not(windows))]
fn open(number: u8) -> io::Result<Presence> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
    Presence::connect(std::path::Path::new(&folder).join(format!("discord-ipc-{number}")))
}

/// Mostra o jogo. `None` sem o Discord aberto, o que não é um erro.
/// Espera a resposta: chame fora da linha principal.
pub fn show(title: &str, since: i64) -> Option<Presence> {
    if APP_ID.is_empty() {
        return None;
    }
    (0..10).find_map(|number| {
        let mut pipe = open(number).ok()?;
        hello(&mut pipe, APP_ID, title, since).ok()?;
        Some(pipe)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O que o Discord responderia, e o que recebeu.
    struct Fake {
        answers: io::Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }

    impl Read for Fake {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.answers.read(buffer)
        }
    }

    impl Write for Fake {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            self.sent.write(buffer)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn discord(answers: &[Value]) -> Fake {
        let mut bytes = Vec::new();
        for answer in answers {
            send(&mut bytes, FRAME, answer).unwrap();
        }
        Fake {
            answers: io::Cursor::new(bytes),
            sent: Vec::new(),
        }
    }

    #[test]
    fn greets_and_sets_the_game() {
        let mut pipe = discord(&[json!({"evt": "READY"}), json!({"cmd": "SET_ACTIVITY"})]);
        hello(&mut pipe, "123", "Celeste", 1_700_000_000).unwrap();
        let mut sent = io::Cursor::new(pipe.sent);
        let (op, handshake) = receive(&mut sent).unwrap();
        assert_eq!((op, &handshake["client_id"]), (HANDSHAKE, &json!("123")));
        let (op, set) = receive(&mut sent).unwrap();
        assert_eq!(op, FRAME);
        assert_eq!(
            set["args"]["activity"],
            json!({"details": "Celeste", "timestamps": {"start": 1_700_000_000}})
        );
    }

    #[test]
    fn gives_up_when_refused() {
        let mut pipe = discord(&[json!({"code": 4000, "message": "Invalid Client ID"})]);
        assert!(hello(&mut pipe, "0", "Celeste", 0).is_err());
        assert!(activity("A", 0).get("details").is_none());
    }
}
