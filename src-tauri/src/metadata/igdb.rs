//! IGDB: ano, gêneros, arte que falta e qual edição é de qual jogo. Por padrão quem
//! pergunta é o servidor da Arcádia (`server/`), que guarda a chave. Quem preferir usa
//! a própria (um app de desenvolvedor da Twitch), que fica no cofre.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use reqwest::{StatusCode, header::RETRY_AFTER};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::editions;
use crate::error::{Error, Result};
use crate::library::{Store, normalize_title};
use crate::stores::HTTP;

/// Endereço do servidor da Arcádia, sem barra no fim. Vazio: só com chave própria.
/// Pode ser público: o segredo fica no servidor.
const SERVER: &str = "https://arcadia.arcadia-hub.workers.dev";
/// Quantos títulos o servidor aceita por pedido.
pub const TITLES: usize = 10;
/// Quantas vezes esperar por um servidor ocupado antes de deixar para depois.
const PATIENCE: usize = 5;

const API: &str = "https://api.igdb.com/v4";
const TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
const IMAGES: &str = "https://images.igdb.com/igdb/image/upload";
/// O limite é de 4 pedidos por segundo.
const PACE: Duration = Duration::from_millis(270);
/// Resultados por página, o máximo do IGDB.
const PAGE: usize = 500;
const MAX_PAGES: usize = 6;
const FIELDS: &str = "fields name,first_release_date,genres.name,cover.image_id,\
    artworks.image_id,screenshots.image_id,version_parent,parent_game,game_type.type,\
    themes.name,game_modes.name,player_perspectives.name,platforms,total_rating_count,\
    external_games.uid,external_games.external_game_source.name";
/// Windows, Linux, DOS e Mac, no IGDB.
const PC: [i64; 4] = [6, 3, 13, 14];

/// O que a Arcádia guarda de um jogo do IGDB.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Info {
    /// Id do jogo que reúne as edições e remasters dele.
    pub key: i64,
    pub remake: bool,
    /// Jogo de serviço, sem um fim: o tempo para zerar não faz sentido.
    #[serde(default)]
    pub endless: bool,
    pub year: Option<i64>,
    pub genres: Vec<String>,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    /// O número do jogo na Steam, de onde vêm as artes que faltam às outras lojas.
    #[serde(default)]
    pub steam: Option<u32>,
}

#[derive(Deserialize)]
struct Image {
    image_id: String,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Kind {
    #[serde(rename = "type")]
    name: String,
}

#[derive(Deserialize)]
pub struct Game {
    id: i64,
    name: String,
    first_release_date: Option<i64>,
    #[serde(default)]
    genres: Vec<Named>,
    cover: Option<Image>,
    #[serde(default)]
    artworks: Vec<Image>,
    #[serde(default)]
    screenshots: Vec<Image>,
    version_parent: Option<i64>,
    parent_game: Option<i64>,
    game_type: Option<Kind>,
    #[serde(default)]
    themes: Vec<Named>,
    #[serde(default)]
    game_modes: Vec<Named>,
    #[serde(default)]
    player_perspectives: Vec<Named>,
    #[serde(default)]
    platforms: Vec<i64>,
    total_rating_count: Option<i64>,
    #[serde(default)]
    external_games: Vec<Listing>,
}

#[derive(Deserialize)]
struct Listing {
    #[serde(default)]
    uid: String,
    external_game_source: Option<Named>,
}

#[derive(Deserialize)]
struct External {
    uid: String,
    game: Option<Game>,
    external_game_source: Option<Named>,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

/// Gêneros do IGDB em português. Os que não estão aqui ficam como vieram.
fn genre(name: String) -> String {
    let translated = match name.as_str() {
        "Point-and-click" => "Apontar e clicar",
        "Fighting" => "Luta",
        "Shooter" => "Tiro",
        "Music" => "Música",
        "Platform" => "Plataforma",
        "Puzzle" => "Quebra-cabeça",
        "Racing" => "Corrida",
        "Real Time Strategy (RTS)" => "Estratégia em tempo real",
        "Role-playing (RPG)" => "RPG",
        "Simulator" => "Simulação",
        "Sport" => "Esporte",
        "Strategy" => "Estratégia",
        "Turn-based strategy (TBS)" => "Estratégia por turnos",
        "Tactical" => "Tática",
        "Hack and slash/Beat 'em up" => "Hack and slash",
        "Quiz/Trivia" => "Perguntas",
        "Adventure" => "Aventura",
        "Indie" => "Indie",
        "Arcade" => "Arcade",
        "Visual Novel" => "Visual novel",
        "Card & Board Game" => "Cartas e tabuleiro",
        _ => return name,
    };
    translated.to_owned()
}

/// O que as pessoas chamam de gênero e o IGDB guarda como tema ou modo de jogo.
fn extra_genre(name: &str) -> Option<&'static str> {
    Some(match name {
        "Action" => "Ação",
        "Horror" => "Terror",
        "Survival" => "Sobrevivência",
        "Open world" => "Mundo aberto",
        "Sandbox" => "Sandbox",
        "Stealth" => "Furtivo",
        "Science fiction" => "Ficção científica",
        "Fantasy" => "Fantasia",
        "Comedy" => "Comédia",
        "Mystery" => "Mistério",
        "Party" => "Festa",
        "4X (explore, expand, exploit, and exterminate)" => "4X",
        "Multiplayer" => "Multijogador",
        "Co-operative" => "Cooperativo",
        "Split screen" => "Tela dividida",
        "Battle Royale" => "Battle royale",
        "Massively Multiplayer Online (MMO)" => "MMO",
        _ => return None,
    })
}

fn genres(game: &Game) -> Vec<String> {
    let mut all: Vec<String> = game.genres.iter().map(|g| genre(g.name.clone())).collect();
    let extra = game.themes.iter().chain(&game.game_modes);
    all.extend(extra.filter_map(|named| extra_genre(&named.name).map(str::to_owned)));
    let seen_as = |view: &str| game.player_perspectives.iter().any(|p| p.name == view);
    if all.iter().any(|genre| genre == "Tiro") {
        if seen_as("First person") {
            all.push("FPS".into());
        }
        if seen_as("Third person") {
            all.push("Tiro em terceira pessoa".into());
        }
    }
    all
}

/// Feito para não acabar, ou só para jogar com os outros. Quem divide a tela sem
/// jogar sozinho costuma ter história, como It Takes Two.
fn endless(game: &Game) -> bool {
    let has = |mode: &str| game.game_modes.iter().any(|m| m.name == mode);
    let only_online = !game.game_modes.is_empty() && !has("Single player") && !has("Split screen");
    only_online
        || has("Battle Royale")
        || has("Massively Multiplayer Online (MMO)")
        || game.genres.iter().any(|genre| genre.name == "MOBA")
}

fn image(size: &str, image: &Image) -> String {
    format!("{IMAGES}/t_{size}/{}.jpg", image.image_id)
}

/// Ano, em UTC, de segundos desde 1970.
fn year(seconds: i64) -> i64 {
    // Basta o ano: a média de um ano gregoriano não erra além de horas na virada.
    1970 + seconds.div_euclid(31_556_952)
}

pub fn info(game: &Game) -> Info {
    let kind = game
        .game_type
        .as_ref()
        .map(|kind| kind.name.to_lowercase())
        .unwrap_or_default();
    let same_game = kind.contains("remaster") || kind.contains("expanded");
    Info {
        key: game
            .version_parent
            .or(game.parent_game.filter(|_| same_game))
            .unwrap_or(game.id),
        remake: kind.contains("remake"),
        endless: endless(game),
        year: game.first_release_date.map(year),
        genres: genres(game),
        // Com mais de um número, o menor é o do jogo; os outros são testes e pacotes.
        steam: game
            .external_games
            .iter()
            .filter(|copy| {
                let source = copy.external_game_source.as_ref();
                source.is_some_and(|source| source.name.eq_ignore_ascii_case("steam"))
            })
            .filter_map(|copy| copy.uid.parse().ok())
            .min(),
        cover_url: game.cover.as_ref().map(|i| image("cover_big_2x", i)),
        hero_url: game
            .artworks
            .first()
            .or(game.screenshots.first())
            .map(|i| image("1080p", i)),
    }
}

/// Entre os resultados de uma busca, o que tem o mesmo nome; um nome só parecido
/// não serve. Com o ano conhecido, fica o mais próximo. Sem ele, o de PC mais
/// conhecido e mais novo: há fliperamas dos anos 70 com o nome de jogos atuais.
fn best<'a>(found: &'a [Game], title: &str, known_year: Option<i64>) -> Option<&'a Game> {
    let wanted = normalize_title(title);
    let base = editions::parse(title).base;
    let distance = |game: &Game| match (known_year, game.first_release_date) {
        (Some(a), Some(b)) => (a - year(b)).abs(),
        _ => 100,
    };
    let order = |game: &&Game| {
        (
            distance(game),
            !game.platforms.iter().any(|id| PC.contains(id)),
            Reverse(game.total_rating_count.unwrap_or(0)),
            Reverse(game.first_release_date),
        )
    };
    let exact = found
        .iter()
        .filter(|game| normalize_title(&game.name) == wanted)
        .min_by_key(order);
    exact.or_else(|| {
        found
            .iter()
            .filter(|game| editions::parse(&game.name).base == base)
            .min_by_key(order)
    })
}

fn source_is(external: &External, store: Store) -> bool {
    let Some(source) = &external.external_game_source else {
        return false;
    };
    let name = source.name.to_lowercase();
    match store {
        Store::Steam => name == "steam",
        Store::Gog => name.starts_with("gog"),
        Store::Epic => name.starts_with("epic"),
        Store::Amazon => name.starts_with("amazon"),
        Store::Itch => name.starts_with("itch"),
        Store::Manual => false,
    }
}

/// O título sem o que atrapalha a busca ou sairia das aspas da consulta.
fn plain(text: &str) -> String {
    let clean: String = text
        .chars()
        .filter(|c| !matches!(c, '"' | '\\' | ';') && !matches!(c, '™' | '®' | '©'))
        .collect();
    clean.trim().to_owned()
}

/// Texto dentro de aspas na linguagem de consulta do IGDB.
fn quoted(text: &str) -> String {
    format!("\"{}\"", plain(text))
}

/// Segundos para terminar um jogo.
#[derive(Deserialize)]
struct Times {
    hastily: Option<i64>,
    normally: Option<i64>,
    completely: Option<i64>,
}

impl Times {
    /// Vale a história com um pouco além dela.
    fn minutes(&self) -> Option<i64> {
        let seconds = self.normally.or(self.hastily).or(self.completely)?;
        Some(seconds / 60)
    }
}

/// O servidor da Arcádia, se esta versão tem um.
pub fn server() -> Option<String> {
    // Para testar contra um servidor local.
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("ARCADIA_SERVER") {
        return Some(url);
    }
    Some(SERVER.to_owned()).filter(|url| !url.is_empty())
}

/// Por onde perguntar ao IGDB.
pub enum Client {
    Server(String),
    Own(OwnKey),
}

impl Client {
    /// Os jogos pelo id que a loja usa. Quem o IGDB não conhece fica de fora.
    pub async fn by_store_ids(
        &self,
        store: Store,
        ids: &[String],
    ) -> Result<HashMap<String, Info>> {
        match self {
            Self::Own(key) => key.by_store_ids(store, ids).await,
            Self::Server(url) => {
                let found: HashMap<String, Game> =
                    ask(url, "games", json!({ "store": store.as_str(), "ids": ids })).await?;
                Ok(found.into_iter().map(|(id, g)| (id, info(&g))).collect())
            }
        }
    }

    /// Minutos para terminar cada jogo.
    pub async fn time_to_beat(&self, ids: &[i64]) -> Result<HashMap<i64, i64>> {
        match self {
            Self::Own(key) => key.time_to_beat(ids).await,
            Self::Server(url) => {
                let found: HashMap<i64, Times> = ask(url, "times", json!({ "ids": ids })).await?;
                Ok(found
                    .into_iter()
                    .filter_map(|(id, times)| Some((id, times.minutes()?)))
                    .collect())
            }
        }
    }

    /// Procura até `TITLES` jogos pelo nome e pelo ano. Responde na mesma ordem.
    pub async fn by_titles(&self, wanted: &[(&str, Option<i64>)]) -> Result<Vec<Option<Info>>> {
        let titles = wanted.iter().map(|(title, _)| editions::clean_title(title));
        let found: Vec<Vec<Game>> = match self {
            Self::Own(key) => {
                let mut found = Vec::new();
                for title in titles {
                    found.push(key.search(title).await?);
                }
                found
            }
            Self::Server(url) => {
                let titles: Vec<String> = titles.map(plain).collect();
                ask(url, "search", json!({ "titles": titles })).await?
            }
        };
        Ok(wanted
            .iter()
            .zip(found)
            .map(|((title, year), games)| best(&games, title, *year).map(info))
            .collect())
    }

    /// Capas de todos os jogos e edições com este nome, para escolher à mão.
    pub async fn covers(&self, title: &str) -> Result<Vec<String>> {
        let title = editions::clean_title(title);
        let found: Vec<Game> = match self {
            Self::Own(key) => key.search(title).await?,
            Self::Server(url) => {
                let found: Vec<Vec<Game>> =
                    ask(url, "search", json!({ "titles": [plain(title)] })).await?;
                found.into_iter().flatten().collect()
            }
        };
        let base = editions::parse(title).base;
        Ok(found
            .iter()
            .filter(|game| editions::parse(&game.name).base == base)
            .filter_map(|game| info(game).cover_url)
            .collect())
    }
}

/// Pergunta ao servidor. Ocupado, ele diz quanto esperar.
async fn ask<T: serde::de::DeserializeOwned>(
    server: &str,
    question: &str,
    body: serde_json::Value,
) -> Result<T> {
    for _ in 0..PATIENCE {
        let response = HTTP
            .post(format!("{server}/v2/{question}"))
            .json(&body)
            .send()
            .await?;
        if response.status() != StatusCode::TOO_MANY_REQUESTS {
            if !response.status().is_success() {
                return Err(Error::Metadata(
                    "O servidor de informações dos jogos está fora do ar. A busca continua mais tarde.",
                ));
            }
            return Ok(response.json().await?);
        }
        // Sem o tempo, foi a cota do dia que acabou: esperar não resolve.
        let Some(wait) = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok()?.parse().ok())
        else {
            break;
        };
        tokio::time::sleep(Duration::from_secs(wait).min(Duration::from_secs(60))).await;
    }
    Err(Error::Metadata(
        "O servidor de informações dos jogos está ocupado. A busca continua mais tarde.",
    ))
}

/// A chave da própria pessoa, direto no IGDB.
pub struct OwnKey {
    id: String,
    token: String,
    last: Mutex<Instant>,
}

impl OwnKey {
    /// Troca as chaves por um token. É também o teste de que elas funcionam.
    pub async fn connect(id: &str, secret: &str) -> Result<Self> {
        let response = HTTP
            .post(TOKEN_URL)
            .query(&[
                ("client_id", id),
                ("client_secret", secret),
                ("grant_type", "client_credentials"),
            ])
            .send()
            .await?;
        if response.status().is_client_error() {
            return Err(Error::Metadata(
                "A Twitch recusou as chaves. Confira o Client ID e o Client Secret.",
            ));
        }
        let token: Token = response.error_for_status()?.json().await?;
        Ok(Self {
            id: id.to_owned(),
            token: token.access_token,
            last: Mutex::new(Instant::now()),
        })
    }

    async fn query<T: serde::de::DeserializeOwned>(
        &self,
        endpoint: &str,
        body: String,
    ) -> Result<Vec<T>> {
        let mut last = self.last.lock().await;
        tokio::time::sleep_until(*last + PACE).await;
        *last = Instant::now();
        let response = HTTP
            .post(format!("{API}/{endpoint}"))
            .header("Client-ID", &self.id)
            .bearer_auth(&self.token)
            .body(body)
            .send()
            .await?
            .error_for_status()?;
        Ok(response.json().await?)
    }

    async fn by_store_ids(&self, store: Store, ids: &[String]) -> Result<HashMap<String, Info>> {
        let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let list: Vec<String> = ids.iter().map(|id| quoted(id)).collect();
        let fields = FIELDS
            .replacen("fields ", "game.", 1)
            .replace(',', ",game.");
        let mut infos = HashMap::new();
        // O mesmo número existe em várias lojas, então a resposta pode passar de uma página.
        for page in 0..MAX_PAGES {
            let body = format!(
                "fields uid,external_game_source.name,{fields}; where uid = ({}); sort id asc; \
                 limit {PAGE}; offset {};",
                list.join(","),
                page * PAGE
            );
            let found: Vec<External> = self.query("external_games", body).await?;
            let last = found.len() < PAGE;
            infos.extend(
                found
                    .into_iter()
                    .filter(|e| wanted.contains(e.uid.as_str()) && source_is(e, store))
                    .filter_map(|e| Some((e.uid, info(&e.game?)))),
            );
            if last {
                break;
            }
        }
        Ok(infos)
    }

    async fn time_to_beat(&self, ids: &[i64]) -> Result<HashMap<i64, i64>> {
        #[derive(Deserialize)]
        struct Row {
            game_id: i64,
            #[serde(flatten)]
            times: Times,
        }
        let list: Vec<String> = ids.iter().map(i64::to_string).collect();
        let body = format!(
            "fields game_id,hastily,normally,completely; where game_id = ({}); limit {PAGE};",
            list.join(",")
        );
        let found: Vec<Row> = self.query("game_time_to_beats", body).await?;
        Ok(found
            .into_iter()
            .filter_map(|row| Some((row.game_id, row.times.minutes()?)))
            .collect())
    }

    async fn search(&self, title: &str) -> Result<Vec<Game>> {
        let body = format!("search {}; {FIELDS}; limit 20;", quoted(title));
        self.query("games", body).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn games(json: &str) -> Vec<Game> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn keeps_editions_and_remasters_together_but_not_remakes() {
        let list = games(
            r#"[{"id":1,"name":"Jogo","genres":[{"name":"Shooter"}],"first_release_date":1180000000},
                {"id":2,"name":"Jogo Definitive Edition","version_parent":1},
                {"id":3,"name":"Jogo Remastered","parent_game":1,"game_type":{"type":"Remaster"}},
                {"id":4,"name":"Jogo","parent_game":1,"game_type":{"type":"Remake"},"first_release_date":1679616000},
                {"id":5,"name":"Jogo: Outra Coisa","parent_game":1,"game_type":{"type":"Standalone Expansion"}}]"#,
        );
        let keys: Vec<_> = list.iter().map(|g| info(g).key).collect();
        assert_eq!(keys, [1, 1, 1, 4, 5]);
        assert!(info(&list[3]).remake);
        assert_eq!(info(&list[0]).year, Some(2007));
        assert_eq!(info(&list[0]).genres, ["Tiro"]);

        assert_eq!(best(&list, "Jogo™", Some(2023)).unwrap().id, 4);
        assert_eq!(best(&list, "JOGO", Some(2007)).unwrap().id, 1);
        assert_eq!(best(&list, "Jogo Remastered", None).unwrap().id, 3);
        assert!(best(&list, "Outro", None).is_none());
    }

    #[test]
    fn without_a_year_prefers_the_known_pc_game() {
        let list = games(
            r#"[{"id":1,"name":"Maneater","first_release_date":157766400,"platforms":[52]},
                {"id":2,"name":"Maneater","first_release_date":1590105600,"platforms":[6,48],"total_rating_count":90},
                {"id":3,"name":"Maneater","first_release_date":1700000000,"platforms":[6]}]"#,
        );
        assert_eq!(best(&list, "Maneater", None).unwrap().id, 2);
        assert_eq!(best(&list, "Maneater", Some(1975)).unwrap().id, 1);
        // Sem plataformas nem notas, vale o mais novo.
        let bare = games(
            r#"[{"id":1,"name":"A","first_release_date":1},{"id":2,"name":"A","first_release_date":9}]"#,
        );
        assert_eq!(best(&bare, "A", None).unwrap().id, 2);
    }

    #[test]
    fn themes_and_modes_complete_the_genres() {
        let list = games(
            r#"[{"id":1,"name":"Apex","genres":[{"name":"Shooter"}],"themes":[{"name":"Action"},{"name":"Erotic"}],
                 "game_modes":[{"name":"Multiplayer"},{"name":"Battle Royale"}],
                 "player_perspectives":[{"name":"First person"}],
                 "external_games":[{"uid":"99","external_game_source":{"name":"Steam"}},{"uid":"7","external_game_source":{"name":"Steam"}},
                                   {"uid":"5","external_game_source":{"name":"GOG"}},{"uid":"x"}]},
                {"id":2,"name":"Portal","game_modes":[{"name":"Single player"},{"name":"Multiplayer"}],
                 "player_perspectives":[{"name":"First person"}]},
                {"id":3,"name":"Sem dados"},
                {"id":4,"name":"It Takes Two","game_modes":[{"name":"Co-operative"},{"name":"Split screen"}]}]"#,
        );
        let apex = info(&list[0]);
        assert_eq!(
            apex.genres,
            ["Tiro", "Ação", "Multijogador", "Battle royale", "FPS"]
        );
        assert!(apex.endless);
        assert_eq!(apex.steam, Some(7));
        assert_eq!(info(&list[1]).genres, ["Multijogador"]);
        assert!(list[1..].iter().all(|game| !info(game).endless));
    }

    #[tokio::test]
    async fn asks_the_server_and_waits_when_it_is_busy() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = Client::Server(format!("http://{}", listener.local_addr().unwrap()));
        let replies = [
            ("429 Too Many Requests\r\nretry-after: 0", "{}"),
            (
                "200 OK",
                r#"[[{"id":1,"name":"Doom","first_release_date":755222400},
                     {"id":2,"name":"Doom","first_release_date":1463097600}], []]"#,
            ),
            ("200 OK", r#"{"7":{"normally":3600},"8":{}}"#),
            ("429 Too Many Requests", "{}"),
        ];
        let serve = async {
            let mut asked = Vec::new();
            for (status, body) in replies {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                // Cabeçalhos e corpo podem chegar em pedaços.
                while !request.ends_with(b"}") {
                    socket.read_buf(&mut request).await.unwrap();
                }
                asked.push(String::from_utf8(request).unwrap());
                let length = body.len();
                let reply = format!(
                    "HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
            asked
        };
        let ask = async {
            let titles = [("Doom™", Some(2016)), ("Nada", None)];
            let found = client.by_titles(&titles).await.unwrap();
            assert_eq!(found[0].as_ref().unwrap().key, 2);
            assert!(found[1].is_none());
            let times = client.time_to_beat(&[7, 8]).await.unwrap();
            assert_eq!(times, HashMap::from([(7, 60)]));
            // Sem prazo para voltar, não insiste.
            assert!(client.time_to_beat(&[9]).await.is_err());
        };
        let (asked, ()) = tokio::join!(serve, ask);
        assert!(asked[1].starts_with("POST /v2/search "));
        assert!(asked[1].ends_with(r#"{"titles":["Doom","Nada"]}"#));
        assert!(asked[2].ends_with(r#"{"ids":[7,8]}"#));
    }

    #[test]
    fn builds_queries_that_cannot_break_out_of_the_quotes() {
        assert_eq!(quoted("A \"B\"; C™"), "\"A B C\"");
    }
}
