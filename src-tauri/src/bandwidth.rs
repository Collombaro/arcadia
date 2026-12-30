//! Limite de velocidade dos downloads da Epic, GOG e Amazon. As ferramentas das lojas
//! passam por um proxy local, que segura a descida. O HTTPS atravessa sem ser aberto,
//! e nenhum endereço é registrado.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine};
use futures_util::stream::{FuturesUnordered, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, lookup_host};
use tokio::time::{Instant, sleep, sleep_until, timeout};

use crate::logs;

/// 0,2 MB/s, em KB/s.
pub const MIN_KB: u32 = 205;
/// Blocos pequenos: com 16 conexões, nenhuma espera perto dos 10 s das ferramentas.
const BLOCK: usize = 16 * 1024;
/// Quanto um atraso do relógio pode ser recuperado depois.
const SLACK: Duration = Duration::from_millis(20);
const MAX_HEAD: usize = 8 * 1024;
const WAIT: Duration = Duration::from_secs(10);
/// Nome e conexão juntos: o gogdl desiste da conexão em 5 s.
const CONNECT_WAIT: Duration = Duration::from_secs(4);
/// Sem resposta nesse tempo, o próximo endereço também é tentado.
const STAGGER: Duration = Duration::from_millis(300);

static LIMITER: LazyLock<Arc<Limiter>> = LazyLock::new(Arc::default);
/// Endereço do proxy já aberto, com o segredo desta execução. Nunca vai para o registro.
static ADDRESS: Mutex<Option<String>> = Mutex::new(None);

/// Um só para todas as conexões: cada bloco reserva o seu tempo na fila.
struct Limiter {
    /// Em KB/s. Zero: sem limite.
    rate: AtomicU32,
    next: Mutex<Instant>,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            rate: AtomicU32::new(0),
            next: Mutex::new(Instant::now()),
        }
    }
}

impl Limiter {
    fn set(&self, limit: Option<u32>) {
        let rate = limit.map_or(0, |kb| kb.max(MIN_KB));
        if self.rate.swap(rate, Ordering::Relaxed) != rate {
            // As reservas feitas na velocidade antiga não atrasam a nova.
            *self.next.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        }
    }

    async fn take(&self, bytes: usize) {
        let rate = self.rate.load(Ordering::Relaxed);
        if rate == 0 {
            return;
        }
        let cost = Duration::from_secs_f64(bytes as f64 / (f64::from(rate) * 1024.0));
        let until = {
            let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            *next = (*next).max(now.checked_sub(SLACK).unwrap_or(now)) + cost;
            *next
        };
        sleep_until(until).await;
    }
}

/// Vale na hora, também para as conexões abertas.
pub fn set_limit(limit: Option<u32>) {
    LIMITER.set(limit);
}

pub fn enabled() -> bool {
    LIMITER.rate.load(Ordering::Relaxed) != 0
}

/// Com um proxy já configurado, trocá-lo poderia deixar a pessoa sem internet.
pub fn system_proxy() -> bool {
    let variable = [
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "https_proxy",
        "http_proxy",
        "all_proxy",
    ]
    .iter()
    .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    variable || windows_proxy()
}

#[cfg(windows)]
fn windows_proxy() -> bool {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};

    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
    else {
        return false;
    };
    key.get_value::<u32, _>("ProxyEnable")
        .is_ok_and(|on| on != 0)
        || key
            .get_value::<String, _>("AutoConfigURL")
            .is_ok_and(|url| !url.is_empty())
}

#[cfg(not(windows))]
fn windows_proxy() -> bool {
    false
}

/// O proxy por onde um download deve passar, aberto no primeiro uso. `None`: sem
/// limite, com proxy do sistema ou sem conseguir abrir.
pub fn proxy() -> Option<String> {
    if !enabled() || system_proxy() {
        return None;
    }
    let mut address = ADDRESS.lock().unwrap_or_else(|e| e.into_inner());
    if address.is_none() {
        match open(LIMITER.clone()) {
            Ok(opened) => *address = Some(opened),
            Err(e) => logs::error("limite de velocidade", &e.to_string()),
        }
    }
    address.clone()
}

fn open(limiter: Arc<Limiter>) -> std::io::Result<String> {
    let mut random = [0u8; 24];
    getrandom::fill(&mut random).map_err(std::io::Error::other)?;
    let secret: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let expected: Arc<str> = format!(
        "Basic {}",
        BASE64_STANDARD.encode(format!("arcadia:{secret}"))
    )
    .into();
    tauri::async_runtime::spawn(async move {
        let listener = match TcpListener::from_std(listener) {
            Ok(listener) => listener,
            Err(e) => return logs::error("limite de velocidade", &e.to_string()),
        };
        loop {
            match listener.accept().await {
                Ok((client, _)) => {
                    let (limiter, expected) = (limiter.clone(), expected.clone());
                    tauri::async_runtime::spawn(async move {
                        // Uma conexão que cai é a ferramenta que tenta de novo.
                        let _ = serve(client, &limiter, &expected).await;
                    });
                }
                Err(_) => sleep(Duration::from_secs(1)).await,
            }
        }
    });
    Ok(format!("http://arcadia:{secret}@127.0.0.1:{port}"))
}

/// O cabeçalho do pedido e o que já veio depois dele.
async fn read_head(client: &mut TcpStream) -> std::io::Result<(String, Vec<u8>)> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 1024];
    loop {
        let read = client.read(&mut buffer).await?;
        if read == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        data.extend_from_slice(&buffer[..read]);
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = data.split_off(end + 4);
            data.truncate(end);
            let head = String::from_utf8(data).map_err(std::io::Error::other)?;
            return Ok((head, rest));
        }
        if data.len() > MAX_HEAD {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
    }
}

struct Request {
    /// `servidor:porta`.
    target: String,
    /// O que mandar ao servidor. `None`: é um `CONNECT`.
    head: Option<String>,
    /// Quanto do que o cliente mandar ainda é deste pedido.
    body: u64,
}

fn parse(head: &str) -> Option<Request> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, url, version) = (first.next()?, first.next()?, first.next()?);
    if method == "CONNECT" {
        return Some(Request {
            target: url.to_owned(),
            head: None,
            body: u64::MAX,
        });
    }
    let rest = url.strip_prefix("http://")?;
    let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let authority = authority.rsplit('@').next()?;
    let has_port = authority
        .rsplit_once(':')
        .is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    let target = if has_port {
        authority.to_owned()
    } else {
        format!("{authority}:80")
    };
    let slash = if path.starts_with('/') { "" } else { "/" };
    let mut forward = format!("{method} {slash}{path} {version}\r\n");
    let mut body = 0;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        let is = |other: &str| name.eq_ignore_ascii_case(other);
        if is("Proxy-Authorization") || is("Proxy-Connection") || is("Connection") {
            continue;
        }
        if is("Content-Length") {
            body = value.trim().parse().ok()?;
        } else if is("Transfer-Encoding") {
            body = u64::MAX;
        }
        forward.push_str(line);
        forward.push_str("\r\n");
    }
    // Um pedido por conexão: o seguinte pode ser para outro servidor.
    forward.push_str("Connection: close\r\n\r\n");
    Some(Request {
        target,
        head: Some(forward),
        body,
    })
}

fn authorized(head: &str, expected: &str) -> bool {
    head.split("\r\n")
        .filter_map(|line| line.split_once(':'))
        .any(|(name, value)| {
            name.eq_ignore_ascii_case("Proxy-Authorization") && value.trim() == expected
        })
}

async fn refuse(client: &mut TcpStream, status: &str) -> std::io::Result<()> {
    let answer = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    client.write_all(answer.as_bytes()).await
}

/// Tenta os endereços em paralelo, um depois do outro: um IPv6 sem saída não pode
/// impedir o IPv4. Vale o primeiro que conectar.
async fn first_connected<T, F>(
    addresses: Vec<SocketAddr>,
    connect: impl Fn(SocketAddr) -> F,
) -> std::io::Result<T>
where
    F: Future<Output = std::io::Result<T>>,
{
    let mut waiting = addresses.into_iter();
    let mut trying = FuturesUnordered::new();
    let mut failure = std::io::Error::from(std::io::ErrorKind::NotFound);
    loop {
        if let Some(address) = waiting.next() {
            trying.push(connect(address));
        }
        if trying.is_empty() {
            return Err(failure);
        }
        tokio::select! {
            Some(result) = trying.next() => match result {
                Ok(connected) => return Ok(connected),
                Err(e) => failure = e,
            },
            () = sleep(STAGGER), if !waiting.as_slice().is_empty() => {}
        }
    }
}

async fn connect(target: &str) -> std::io::Result<TcpStream> {
    let addresses = lookup_host(target).await?.collect();
    first_connected(addresses, TcpStream::connect).await
}

async fn serve(mut client: TcpStream, limiter: &Limiter, expected: &str) -> std::io::Result<()> {
    let (head, early) = timeout(WAIT, read_head(&mut client)).await??;
    if !authorized(&head, expected) {
        return refuse(
            &mut client,
            "407 Proxy Authentication Required\r\nProxy-Authenticate: Basic",
        )
        .await;
    }
    let Some(request) = parse(&head) else {
        return refuse(&mut client, "400 Bad Request").await;
    };
    let Ok(Ok(mut server)) = timeout(CONNECT_WAIT, connect(&request.target)).await else {
        return refuse(&mut client, "502 Bad Gateway").await;
    };
    let tunnel = request.head.is_none();
    match &request.head {
        Some(head) => server.write_all(head.as_bytes()).await?,
        None => {
            client
                .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                .await?
        }
    }
    let early = &early[..early
        .len()
        .min(usize::try_from(request.body).unwrap_or(usize::MAX))];
    server.write_all(early).await?;
    let remaining = request.body - early.len() as u64;

    let (client_read, mut client_write) = client.split();
    let (mut server_read, mut server_write) = server.split();
    let down = async {
        let mut buffer = vec![0u8; BLOCK];
        loop {
            let read = server_read.read(&mut buffer).await?;
            if read == 0 {
                return client_write.shutdown().await;
            }
            limiter.take(read).await;
            client_write.write_all(&buffer[..read]).await?;
        }
    };
    let up = async {
        let sent = tokio::io::copy(&mut client_read.take(remaining), &mut server_write).await;
        // Num `http://`, o pedido acaba antes da resposta.
        if !tunnel && sent.is_ok() {
            std::future::pending::<()>().await;
        }
        sent.map(drop)
    };
    tokio::select! {
        result = down => result,
        result = up => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um servidor local que responde `size` bytes e devolve o pedido que recebeu.
    async fn origin(size: usize) -> (u16, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sender, requests) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let sender = sender.clone();
                tokio::spawn(async move {
                    let (head, _) = read_head(&mut socket).await.unwrap();
                    let _ = sender.send(head);
                    let _ = socket.write_all(&vec![7u8; size]).await;
                });
            }
        });
        (port, requests)
    }

    fn proxy_with(limit: Option<u32>) -> (Arc<Limiter>, u16, String) {
        let limiter = Arc::new(Limiter::default());
        limiter.set(limit);
        let address = open(limiter.clone()).unwrap();
        let (secret, port) = address
            .strip_prefix("http://")
            .unwrap()
            .split_once("@127.0.0.1:")
            .unwrap();
        let auth = format!("Basic {}", BASE64_STANDARD.encode(secret));
        (limiter, port.parse().unwrap(), auth)
    }

    async fn send(port: u16, request: &str) -> TcpStream {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        socket.write_all(request.as_bytes()).await.unwrap();
        socket
    }

    async fn tunnel(port: u16, auth: &str, origin: u16) -> TcpStream {
        let mut socket = send(
            port,
            &format!("CONNECT 127.0.0.1:{origin} HTTP/1.1\r\nProxy-Authorization: {auth}\r\n\r\n"),
        )
        .await;
        let (head, _) = read_head(&mut socket).await.unwrap();
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        socket.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
        socket
    }

    async fn drain(mut socket: TcpStream) -> usize {
        let mut data = Vec::new();
        socket.read_to_end(&mut data).await.unwrap();
        data.len()
    }

    fn assert_speed(bytes: usize, elapsed: Duration, kb: u32) {
        let measured = bytes as f64 / 1024.0 / elapsed.as_secs_f64();
        let ratio = measured / f64::from(kb);
        assert!((0.9..=1.1).contains(&ratio), "{measured:.0} KB/s de {kb}");
    }

    #[tokio::test]
    async fn keeps_the_speed_at_the_limit() {
        for kb in [MIN_KB, 5120] {
            let size = kb as usize * 1024 * 2;
            let (origin, _requests) = origin(size).await;
            let (_, port, auth) = proxy_with(Some(kb));
            let socket = tunnel(port, &auth, origin).await;
            let started = Instant::now();
            assert_eq!(drain(socket).await, size);
            assert_speed(size, started.elapsed(), kb);
        }
    }

    #[tokio::test]
    async fn two_connections_share_the_limit() {
        let size = 1024 * 1024;
        let (origin, _requests) = origin(size).await;
        let (_, port, auth) = proxy_with(Some(1024));
        let first = tunnel(port, &auth, origin).await;
        let second = tunnel(port, &auth, origin).await;
        let started = Instant::now();
        let (a, b) = tokio::join!(drain(first), drain(second));
        assert_eq!((a, b), (size, size));
        assert_speed(a + b, started.elapsed(), 1024);
    }

    #[tokio::test]
    async fn a_new_limit_applies_to_an_open_connection() {
        let size = 3 * 1024 * 1024;
        let (origin, _requests) = origin(size).await;
        let (limiter, port, auth) = proxy_with(Some(MIN_KB));
        let mut socket = tunnel(port, &auth, origin).await;
        let mut block = vec![0u8; 64 * 1024];
        socket.read_exact(&mut block).await.unwrap();
        let started = Instant::now();
        limiter.set(Some(2048));
        // O que ainda vinha na velocidade antiga não entra na medida.
        socket.read_exact(&mut block).await.unwrap();
        let rest = drain(socket).await;
        assert_eq!(2 * block.len() + rest, size);
        // Com folga para uma máquina ocupada: bem acima da antiga, sem passar da nova.
        let measured = rest as f64 / 1024.0 / started.elapsed().as_secs_f64();
        let range = f64::from(4 * MIN_KB)..=2048.0 * 1.1;
        assert!(range.contains(&measured), "{measured:.0} KB/s");
    }

    #[tokio::test]
    async fn another_address_is_tried_when_the_first_one_does_not_work() {
        let (origin, _requests) = origin(1).await;
        let good = SocketAddr::from(([127, 0, 0, 1], origin));
        let bad = SocketAddr::from(([127, 0, 0, 2], origin));
        for silent in [false, true] {
            let connect = |address| async move {
                if address == good {
                    TcpStream::connect(address).await
                } else if silent {
                    std::future::pending().await
                } else {
                    Err(std::io::ErrorKind::ConnectionRefused.into())
                }
            };
            let connected = first_connected(vec![bad, good], connect);
            let socket = timeout(CONNECT_WAIT, connected).await.unwrap().unwrap();
            assert_eq!(socket.peer_addr().unwrap(), good);
        }
    }

    #[tokio::test]
    async fn refuses_without_the_secret() {
        let (origin, mut requests) = origin(1).await;
        let (_, port, _) = proxy_with(Some(MIN_KB));
        for extra in ["", "Proxy-Authorization: Basic YXJjYWRpYTpvdXRybw==\r\n"] {
            let request = format!("CONNECT 127.0.0.1:{origin} HTTP/1.1\r\n{extra}\r\n");
            let mut socket = send(port, &request).await;
            let (head, _) = read_head(&mut socket).await.unwrap();
            assert!(head.starts_with("HTTP/1.1 407"), "{head}");
        }
        assert!(requests.try_recv().is_err());
    }

    #[tokio::test]
    async fn forwards_plain_http() {
        let (origin, mut requests) = origin(1000).await;
        let (_, port, auth) = proxy_with(Some(5120));
        let request = format!(
            "GET http://127.0.0.1:{origin}/a/b?c=1 HTTP/1.1\r\nHost: x\r\n\
             Proxy-Authorization: {auth}\r\nConnection: keep-alive\r\n\r\n"
        );
        assert_eq!(drain(send(port, &request).await).await, 1000);
        assert_eq!(
            requests.recv().await.unwrap(),
            "GET /a/b?c=1 HTTP/1.1\r\nHost: x\r\nConnection: close"
        );
    }

    #[test]
    fn uses_the_default_port_of_http() {
        let target = |url: &str| parse(&format!("GET {url} HTTP/1.1")).map(|r| r.target);
        assert_eq!(target("http://exemplo/a").as_deref(), Some("exemplo:80"));
        assert_eq!(target("http://[::1]/a").as_deref(), Some("[::1]:80"));
        assert_eq!(target("http://[::1]:81").as_deref(), Some("[::1]:81"));
        assert_eq!(target("ftp://exemplo/a"), None);
    }
}
