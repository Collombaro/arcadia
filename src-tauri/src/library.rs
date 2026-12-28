//! Consultas da biblioteca.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, named_params};
use serde::{Deserialize, Serialize};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::error::{Error, Result};
use crate::{editions, fuzzy, grouping};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Store {
    Steam,
    Gog,
    Epic,
    Amazon,
    Itch,
    /// Jogo que a pessoa adicionou pelo executável: outras lojas e jogos soltos.
    Manual,
}

impl Store {
    pub const ALL: [Store; 6] = [
        Store::Steam,
        Store::Gog,
        Store::Epic,
        Store::Amazon,
        Store::Itch,
        Store::Manual,
    ];

    pub fn parse(text: &str) -> Option<Self> {
        Store::ALL.into_iter().find(|store| store.as_str() == text)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Store::Steam => "steam",
            Store::Gog => "gog",
            Store::Epic => "epic",
            Store::Amazon => "amazon",
            Store::Itch => "itch",
            Store::Manual => "manual",
        }
    }
}

impl std::fmt::Display for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Store::Steam => "Steam",
            Store::Gog => "GOG",
            Store::Epic => "Epic",
            Store::Amazon => "Amazon",
            Store::Itch => "itch.io",
            Store::Manual => "Avulsos",
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Copy {
    pub id: i64,
    pub store: Store,
    pub installed: bool,
    /// Cópias de outros membros da Família Steam. 0 é uma cópia da pessoa.
    #[serde(default)]
    pub family: u32,
}

/// Um jogo na biblioteca: o grupo de versões, com a arte da versão padrão.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    /// Id do grupo.
    pub id: i64,
    pub title: String,
    /// Versão que o botão Jogar usa.
    pub version_id: i64,
    pub versions: i64,
    pub hidden_versions: i64,
    pub release_year: Option<i64>,
    pub cover_url: Option<String>,
    pub banner_url: Option<String>,
    pub hero_url: Option<String>,
    /// UTC, no formato do SQLite. Vale o fim da sessão, ou o início se o jogo
    /// ainda está aberto.
    pub last_played_at: Option<String>,
    /// Soma de todas as versões.
    pub played_minutes: i64,
    /// Minutos para terminar, quando o IGDB sabe.
    pub beat_minutes: Option<i64>,
    pub favorite: bool,
    pub hidden: bool,
    /// Instalado há pouco e ainda não jogado desde então.
    pub fresh: bool,
    pub copies: Vec<Copy>,
}

/// Uma edição do jogo, com uma cópia por loja.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub id: i64,
    pub title: String,
    /// `main`, `edition`, `remaster`, `test` ou `extra`.
    pub kind: String,
    pub edition: Option<String>,
    pub release_year: Option<i64>,
    pub hero_url: Option<String>,
    pub last_played_at: Option<String>,
    pub played_minutes: i64,
    pub hidden: bool,
    pub pinned: bool,
    pub copies: Vec<Copy>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Name,
    Recent,
    Playtime,
    Release,
    /// Do mais curto para o mais longo.
    Length,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameFilter {
    pub search: String,
    pub store: Option<Store>,
    pub installed: bool,
    pub favorite: bool,
    /// A mesma edição em mais de uma loja.
    pub duplicated: bool,
    /// Mostra só o que foi ocultado.
    pub hidden: bool,
    pub year: Option<i64>,
    pub genre: Option<String>,
    pub collection: Option<String>,
    /// Quanto falta para terminar, em minutos: do primeiro até antes do segundo.
    pub length: Option<(i64, i64)>,
    pub sort: Sort,
    /// Mostra o que é só da Família Steam, em vez dos jogos da pessoa.
    pub family: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct GamePage {
    /// Quantos jogos o filtro encontra ao todo.
    pub total: u32,
    pub games: Vec<Game>,
}

/// Jogos em cada fileira.
const SHELF: u32 = 12;

#[derive(Debug, Serialize)]
pub struct Shelves {
    /// Baixados há pouco, à espera da primeira partida.
    pub fresh: Vec<Game>,
    pub recent: Vec<Game>,
    pub unplayed: Vec<Game>,
}

/// Opções dos filtros, só com o que existe na biblioteca.
#[derive(Debug, Serialize)]
pub struct Facets {
    pub years: Vec<i64>,
    pub genres: Vec<String>,
    /// Coleções trazidas de outro programa.
    pub collections: Vec<String>,
    /// Se a duração de algum jogo é conhecida.
    pub lengths: bool,
}

/// Um DLC que a conta tem, na loja em que está.
#[derive(Debug, Serialize)]
pub struct Dlc {
    pub title: String,
    pub store: Store,
    /// Item da biblioteca que acompanha o jogo, como a trilha sonora. `None` nas DLCs.
    pub version: Option<i64>,
}

/// Os DLCs de todas as versões de um jogo.
pub fn dlcs(conn: &Connection, group: i64) -> Result<Vec<Dlc>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT d.title, c.store, NULL FROM dlcs d
           JOIN copies c ON c.account_id = d.account_id AND c.store_game_id = d.store_game_id
           JOIN games g ON g.id = c.game_id
          WHERE g.group_id = ?1
          UNION ALL
         SELECT g.title, c.store, g.id FROM copies c JOIN games g ON g.id = c.game_id
          WHERE g.group_id = ?1 AND g.kind = 'extra'
          ORDER BY 2, 1",
    )?;
    let rows = stmt.query_map([group], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get(2)?,
        ))
    })?;
    let mut list = Vec::new();
    for row in rows {
        let (title, store, version) = row?;
        if let Some(store) = Store::parse(&store) {
            list.push(Dlc {
                title,
                store,
                version,
            });
        }
    }
    Ok(list)
}

/// A mesma edição em mais de uma loja.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Duplicate {
    pub group_id: i64,
    pub title: String,
    pub stores: Vec<Store>,
}

#[derive(Debug, Serialize)]
pub struct Candidate {
    pub id: i64,
    /// Id do grupo na biblioteca.
    pub game: i64,
    pub title: String,
    pub year: Option<i64>,
    pub stores: Vec<Store>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreSummary {
    pub store: Store,
    pub games: i64,
    pub connected: bool,
    pub username: Option<String>,
    pub last_sync_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LibrarySummary {
    pub total: i64,
    /// Jogos que só outros membros da Família Steam têm, sem contar os ocultos.
    /// `None`: nenhum, nem oculto.
    pub family: Option<i64>,
    pub stores: Vec<StoreSummary>,
}

/// Minúsculas, sem acentos nem símbolos, com espaços simples.
/// `Pokémon™: Baldur's Gate` vira `pokemon baldurs gate`.
pub fn normalize_title(title: &str) -> String {
    let cleaned: String = title
        .chars()
        // Fora antes do NFKD, que transformaria ™ em "TM".
        .filter(|c| !matches!(c, '™' | '®' | '©' | '\'' | '’' | '‘'))
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cada palavra digitada vira um prefixo: `bald gat` acha "Baldur's Gate".
fn fts_query(search: &str) -> String {
    normalize_title(search)
        .split(' ')
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{word}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Versões que combinam com a busca. Se nenhuma tem o texto, aceita erros de
/// digitação.
fn search(conn: &Connection, text: &str) -> Result<Vec<i64>> {
    let query = fts_query(text);
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached("SELECT rowid FROM games_fts WHERE games_fts MATCH ?1")?;
    let exact: Vec<i64> = stmt
        .query_map([&query], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if !exact.is_empty() {
        return Ok(exact);
    }
    let wanted = normalize_title(text);
    let mut stmt = conn.prepare_cached("SELECT id, title_normalized FROM games")?;
    let titles = stmt.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
    let mut close = Vec::new();
    for title in titles {
        let (id, title) = title?;
        if fuzzy::matches(&wanted, &title) {
            close.push(id);
        }
    }
    Ok(close)
}

/// Uma linha por versão, com o que vem das cópias e das sessões. `{here}` escolhe
/// quais cópias contam no tempo de jogo e no que está instalado.
const VERSIONS_OF: &str = "
    SELECT g.*, coalesce(g.custom_cover, g.tall_art, g.cover_url) AS art,
           coalesce(g.banner_art, g.banner_url) AS banner, coalesce(g.wide_art, g.hero_url) AS hero,
           (SELECT max(at) FROM (
               SELECT coalesce(p.ended_at, p.started_at) AS at
                 FROM play_sessions p JOIN copies c ON c.id = p.copy_id
                WHERE c.game_id = g.id AND {here}
               UNION ALL
               SELECT c.last_played_at FROM copies c WHERE c.game_id = g.id AND {here})
           ) AS last_played_at,
           (SELECT coalesce(sum(max(
                   c.imported_minutes + iif(c.store <> 'steam' OR c.imported_minutes = 0,
                       (SELECT coalesce(sum(unixepoch(p.ended_at) - unixepoch(p.started_at)), 0) / 60
                          FROM play_sessions p WHERE p.copy_id = c.id), 0),
                   iif(c.outside_minutes = 0, 0, c.outside_minutes
                       + (SELECT coalesce(sum(unixepoch(p.ended_at)
                                     - max(unixepoch(p.started_at), unixepoch(c.outside_at))), 0) / 60
                            FROM play_sessions p
                           WHERE p.copy_id = c.id
                             AND unixepoch(p.ended_at) > unixepoch(c.outside_at))))), 0)
              FROM copies c WHERE c.game_id = g.id AND {here}) AS played_minutes,
           (SELECT coalesce(max(c.installed), 0) FROM copies c
             WHERE c.game_id = g.id AND {here}) AS installed,
           (SELECT max(c.installed_at) FROM copies c
             WHERE c.game_id = g.id AND {here} AND c.installed
               AND c.installed_at > datetime('now', '-30 days')) AS installed_at,
           (SELECT count(DISTINCT c.store) FROM copies c
             WHERE c.game_id = g.id AND c.family_copies = 0) AS stores
      FROM games g";

/// Os minutos jogados de uma versão, por cópia: o número dela, a loja e quanto.
pub fn copy_minutes(conn: &Connection, game: i64) -> Result<Vec<(i64, String, i64)>> {
    let one_copy = VERSIONS_OF.replace("{here}", "c.id = o.id");
    let sql = format!(
        "SELECT o.id, o.store, (SELECT played_minutes FROM ({one_copy} WHERE g.id = o.game_id))
           FROM copies o WHERE o.game_id = ?1 ORDER BY o.id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([game], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Todas as cópias contam.
fn versions_everywhere() -> String {
    VERSIONS_OF.replace("{here}", "true")
}

/// Na aba de uma loja (`:store`), só as cópias dela.
fn versions_in_store() -> String {
    VERSIONS_OF.replace("{here}", "(:store IS NULL OR c.store = :store)")
}

/// A ordem em que o botão Jogar escolhe a versão: fixada, última jogada,
/// instalada e a mais completa ou recente. Testes e extras ficam no fim.
const DEFAULT_ORDER: &str = "v.id IS gr.pinned_game_id DESC,
    v.kind IN ('test', 'extra'), v.last_played_at DESC NULLS LAST, v.installed DESC,
    v.kind = 'main', v.release_year DESC NULLS LAST, v.id";

const COPY_JSON: &str = "json_object('id', c.id, 'store', c.store,
    'installed', json(iif(c.installed, 'true', 'false')), 'family', c.family_copies)";

/// Baixado há pouco e não jogado depois disso.
const FRESH: &str = "(r.group_installed_at IS NOT NULL
    AND coalesce(r.group_last_played, '') < r.group_installed_at)";

/// Todos os parâmetros de `read_games`. Os ausentes não filtram.
#[derive(Default)]
struct Selection<'a> {
    /// Versões achadas pela busca.
    found: Option<Vec<i64>>,
    filter: Option<&'a GameFilter>,
    store: Option<Store>,
    group: Option<i64>,
    /// `Some(true)`: já jogados; `Some(false)`: nunca abertos.
    played: Option<bool>,
    /// Só os baixados há pouco.
    fresh: bool,
    /// O texto da busca, para trazer antes os nomes que começam com ele.
    starts: Option<String>,
}

/// Lê grupos. A versão que representa cada um é a achada pela busca, a da aba da
/// loja ou a padrão, nessa ordem. Na aba de uma loja, só contam as cópias dela.
fn read_games(
    conn: &Connection,
    selection: &Selection,
    order: &str,
    offset: u32,
    limit: u32,
) -> Result<GamePage> {
    let none = GameFilter::default();
    let filter = selection.filter.unwrap_or(&none);
    let mut stmt = conn.prepare_cached(&format!(
        "WITH v AS MATERIALIZED ({}),
              found AS MATERIALIZED (SELECT value AS id FROM json_each(:found)),
              ranked AS (
            SELECT v.*, gr.title AS group_title, gr.title_normalized AS group_name,
                   gr.favorite, gr.hidden AS group_hidden,
                   row_number() OVER (
                       PARTITION BY v.group_id
                       ORDER BY v.id IN (SELECT id FROM found) DESC,
                                EXISTS (SELECT 1 FROM copies c
                                         WHERE c.game_id = v.id AND c.store = :store) DESC,
                                {DEFAULT_ORDER}) AS place,
                   sum(v.kind <> 'extra' AND (:store IS NULL OR EXISTS (SELECT 1 FROM copies c
                                WHERE c.game_id = v.id AND c.store = :store))) OVER game AS versions,
                   max(v.last_played_at) OVER game AS group_last_played,
                   sum(v.played_minutes) OVER game AS group_minutes,
                   nullif(max(v.beat_minutes) OVER game, 0) AS group_beat,
                   max(v.installed) OVER game AS group_installed,
                   max(v.installed_at) OVER game AS group_installed_at,
                   max(EXISTS (SELECT 1 FROM copies c
                                WHERE c.game_id = v.id AND c.family_copies = 0)) OVER game AS has_own,
                   max(v.stores) OVER game AS group_stores,
                   max(v.release_year IS :year) OVER game AS in_year,
                   max(v.id IN (SELECT id FROM found)) OVER game AS is_found,
                   max(EXISTS (SELECT 1 FROM copies c
                                WHERE c.game_id = v.id AND c.store = :store
                                  AND (c.family_copies = 0 OR NOT :own_only))) OVER game AS in_store,
                   max(EXISTS (SELECT 1 FROM json_each(v.genres)
                                WHERE value = :genre)) OVER game AS in_genre,
                   max(EXISTS (SELECT 1 FROM collections k
                                WHERE k.game_id = v.id AND k.name = :collection))
                       OVER game AS in_collection,
                   min(v.hidden) OVER game AS all_hidden
              FROM v JOIN game_groups gr ON gr.id = v.group_id
             WHERE v.hidden = 0 OR :hidden
            WINDOW game AS (PARTITION BY v.group_id))
         SELECT r.*, count(*) OVER () AS total, {FRESH} AS fresh,
                (SELECT count(*) FROM games g
                  WHERE g.group_id = r.group_id AND g.hidden AND g.kind <> 'extra') AS hidden_versions,
                (SELECT json_group_array({COPY_JSON})
                   FROM copies c JOIN games g ON g.id = c.game_id
                  WHERE g.group_id = r.group_id AND (g.hidden = 0 OR :hidden)
                    AND (g.kind <> 'extra' OR r.kind = 'extra')
                    AND (:store IS NULL OR c.store = :store)) AS copies
           FROM ranked r
          WHERE r.place = 1
            AND (:group IS NULL OR r.group_id = :group)
            AND (:group IS NOT NULL OR (r.group_hidden OR r.all_hidden) = :hidden)
            -- Trilha sonora ou conteúdo extra sem o jogo: só aparece para quem procura.
            AND (r.kind <> 'extra' OR :found IS NOT NULL OR :group IS NOT NULL OR :hidden)
            AND (:found IS NULL OR r.is_found)
            AND (:store IS NULL OR r.in_store)
            AND (NOT :own_only OR r.has_own)
            AND (NOT :family OR NOT r.has_own)
            AND (:year IS NULL OR r.in_year)
            AND (:genre IS NULL OR r.in_genre)
            AND (:collection IS NULL OR r.in_collection)
            AND (:length_from IS NULL
                 OR (r.group_beat - r.group_minutes >= :length_from
                     AND r.group_beat - r.group_minutes < :length_to))
            AND (NOT :installed OR r.group_installed)
            AND (NOT :favorite OR r.favorite)
            AND (NOT :fresh OR {FRESH})
            AND (NOT :duplicated OR r.group_stores > 1)
            AND (:played IS NULL
                 OR (:played AND r.group_last_played IS NOT NULL)
                 -- Jogos antigos da Steam têm horas, mas não a data.
                 OR (NOT :played AND r.group_last_played IS NULL AND r.group_minutes = 0
                     AND r.kind NOT IN ('test', 'extra')
                     -- Jogado em outra loja também não é novidade.
                     AND NOT EXISTS (
                         SELECT 1 FROM copies c JOIN games g ON g.id = c.game_id
                          WHERE g.group_id = r.group_id
                            AND (c.imported_minutes + c.outside_minutes > 0 OR c.last_played_at IS NOT NULL
                                 OR EXISTS (SELECT 1 FROM play_sessions p WHERE p.copy_id = c.id)))))
          ORDER BY (:starts IS NOT NULL
                    AND r.group_name NOT GLOB :starts || '*'
                    AND r.group_name NOT GLOB 'the ' || :starts || '*'),
                   {order}, r.group_name, r.group_id
          LIMIT :limit OFFSET :offset",
        versions_in_store()
    ))?;
    let mut total = 0;
    let rows = stmt.query_map(
        named_params! {
            ":found": selection.found.as_ref().map(|ids| serde_json::json!(ids).to_string()),
            ":store": selection.store.map(Store::as_str),
            ":group": selection.group,
            ":played": selection.played,
            ":year": filter.year,
            ":genre": filter.genre,
            ":collection": filter.collection,
            ":length_from": filter.length.map(|(from, _)| from),
            ":length_to": filter.length.map(|(_, to)| to),
            ":hidden": filter.hidden,
            ":installed": filter.installed,
            ":favorite": filter.favorite,
            // Na busca por nome, quem começa com o texto vem antes. `normalize_title` só
            // deixa letras e números, então não há curinga para escapar.
            ":starts": selection.starts,
            ":fresh": selection.fresh,
            ":duplicated": filter.duplicated,
            // Buscando, ou abrindo um jogo, vale tudo; nas listas, só o que é seu.
            ":own_only": !filter.family && selection.found.is_none() && selection.group.is_none(),
            ":family": filter.family,
            ":limit": limit,
            ":offset": offset,
        },
        |row| {
            total = row.get("total")?;
            Ok(Game {
                id: row.get("group_id")?,
                title: row.get("group_title")?,
                version_id: row.get("id")?,
                versions: row.get("versions")?,
                hidden_versions: row.get("hidden_versions")?,
                release_year: row.get("release_year")?,
                cover_url: row.get("art")?,
                banner_url: row.get("banner")?,
                hero_url: row.get("hero")?,
                last_played_at: row.get("group_last_played")?,
                played_minutes: row.get("group_minutes")?,
                beat_minutes: row.get("group_beat")?,
                favorite: row.get("favorite")?,
                hidden: row.get::<_, bool>("group_hidden")? || row.get::<_, bool>("all_hidden")?,
                fresh: row.get("fresh")?,
                copies: json_column(row, "copies")?,
            })
        },
    )?;
    let games = rows.collect::<rusqlite::Result<_>>()?;
    Ok(GamePage { total, games })
}

fn json_column<T: serde::de::DeserializeOwned>(
    row: &rusqlite::Row,
    name: &str,
) -> rusqlite::Result<T> {
    let text: String = row.get(name)?;
    serde_json::from_str(&text).map_err(|e| {
        let column = row.as_ref().column_index(name).unwrap_or_default();
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e))
    })
}

/// Uma página da biblioteca.
pub fn list_games(
    conn: &Connection,
    filter: &GameFilter,
    offset: u32,
    limit: u32,
) -> Result<GamePage> {
    let text = filter.search.trim();
    let selection = Selection {
        found: match text {
            "" => None,
            _ => Some(search(conn, text)?),
        },
        filter: Some(filter),
        store: filter.store,
        starts: (matches!(filter.sort, Sort::Name) && !text.is_empty())
            .then(|| normalize_title(text)),
        ..Selection::default()
    };
    let order = match filter.sort {
        Sort::Name => "r.group_name",
        Sort::Recent => "r.group_last_played DESC NULLS LAST",
        Sort::Playtime => "r.group_minutes DESC",
        Sort::Release => "r.release_year DESC NULLS LAST",
        Sort::Length => "r.group_beat ASC NULLS LAST",
    };
    read_games(conn, &selection, order, offset, limit)
}

/// Um jogo sorteado entre os que o filtro encontra. `except` é o que está na
/// tela, para sortear de novo não repetir o mesmo.
pub fn random_game(
    conn: &Connection,
    filter: &GameFilter,
    except: Option<i64>,
) -> Result<Option<Game>> {
    let text = filter.search.trim();
    let selection = Selection {
        found: match text {
            "" => None,
            _ => Some(search(conn, text)?),
        },
        filter: Some(filter),
        store: filter.store,
        ..Selection::default()
    };
    let games = read_games(conn, &selection, "random()", 0, 2)?.games;
    let mut games = games.into_iter();
    let first = games.next();
    Ok(match (&first, except) {
        (Some(game), Some(id)) if game.id == id => games.next().or(first),
        _ => first,
    })
}

pub fn game(conn: &Connection, group: i64, store: Option<Store>) -> Result<Option<Game>> {
    // Um jogo oculto continua no destaque até a pessoa sair dele.
    let filter = GameFilter {
        hidden: true,
        ..GameFilter::default()
    };
    let shown = Selection {
        store,
        group: Some(group),
        ..Selection::default()
    };
    let all = Selection {
        filter: Some(&filter),
        store,
        group: Some(group),
        ..Selection::default()
    };
    let game = read_games(conn, &shown, "r.group_id", 0, 1)?.games.pop();
    match game {
        Some(game) => Ok(Some(game)),
        None => Ok(read_games(conn, &all, "r.group_id", 0, 1)?.games.pop()),
    }
}

/// As fileiras do topo da biblioteca.
pub fn shelves(conn: &Connection, store: Option<Store>) -> Result<Shelves> {
    let read = |played: Option<bool>, order| {
        let selection = Selection {
            store,
            played,
            fresh: played.is_none(),
            ..Selection::default()
        };
        Ok::<_, Error>(read_games(conn, &selection, order, 0, SHELF)?.games)
    };
    Ok(Shelves {
        fresh: read(None, "r.group_installed_at DESC")?,
        recent: read(Some(true), "r.group_last_played DESC")?,
        // Outros a cada dia, e de preferência os que dão para terminar numa semana.
        unplayed: read(
            Some(false),
            "coalesce(r.group_beat, 100000) > 900,
             r.group_id * (CAST(julianday('now', 'localtime') AS INTEGER) * 7919 % 100003) % 100003",
        )?,
    })
}

/// As versões de um grupo, na ordem em que o botão Jogar as escolhe. As ocultas
/// vêm no fim.
pub fn versions(conn: &Connection, group: i64) -> Result<Vec<Version>> {
    let mut stmt = conn.prepare_cached(&format!(
        "WITH v AS ({} WHERE g.group_id = ?1)
         SELECT v.*, v.id IS gr.pinned_game_id AS pinned,
                (SELECT json_group_array({COPY_JSON})
                   FROM copies c WHERE c.game_id = v.id) AS copies
           FROM v JOIN game_groups gr ON gr.id = v.group_id
          WHERE v.kind <> 'extra'
             OR NOT EXISTS (SELECT 1 FROM v AS o WHERE o.kind <> 'extra')
          ORDER BY v.hidden, {DEFAULT_ORDER}",
        versions_everywhere()
    ))?;
    let versions = stmt.query_map([group], |row| {
        Ok(Version {
            id: row.get("id")?,
            title: row.get("title")?,
            kind: row.get("kind")?,
            edition: row.get("edition")?,
            release_year: row.get("release_year")?,
            hero_url: row.get("hero")?,
            last_played_at: row.get("last_played_at")?,
            played_minutes: row.get("played_minutes")?,
            hidden: row.get("hidden")?,
            pinned: row.get("pinned")?,
            copies: json_column(row, "copies")?,
        })
    })?;
    Ok(versions.collect::<rusqlite::Result<_>>()?)
}

pub fn facets(conn: &Connection) -> Result<Facets> {
    // O ano que vem ainda vale: jogos em pré-venda. Mais que isso é erro da loja.
    let mut years = conn.prepare_cached(
        "SELECT DISTINCT release_year FROM games
          WHERE release_year BETWEEN 1950 AND strftime('%Y') + 1 ORDER BY 1 DESC",
    )?;
    let mut genres = conn
        .prepare_cached("SELECT DISTINCT j.value FROM games g, json_each(g.genres) j ORDER BY 1")?;
    let mut collections =
        conn.prepare_cached("SELECT DISTINCT name FROM collections ORDER BY name COLLATE NOCASE")?;
    Ok(Facets {
        collections: collections
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?,
        years: years
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?,
        genres: genres
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?,
        lengths: conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM games WHERE beat_minutes > 0)",
            [],
            |row| row.get(0),
        )?,
    })
}

pub fn set_favorite(conn: &Connection, group: i64, favorite: bool) -> Result<()> {
    conn.execute(
        "UPDATE game_groups SET favorite = ?2 WHERE id = ?1",
        (group, favorite),
    )?;
    Ok(())
}

pub fn set_hidden(conn: &mut Connection, group: i64, hidden: bool) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE game_groups SET hidden = ?2 WHERE id = ?1",
        (group, hidden),
    )?;
    if !hidden {
        // Mostrar um jogo com todas as versões ocultas mostra as versões também.
        tx.execute(
            "UPDATE games SET hidden = 0
              WHERE group_id = ?1
                AND NOT EXISTS (SELECT 1 FROM games g WHERE g.group_id = ?1 AND g.hidden = 0)",
            [group],
        )?;
    }
    Ok(tx.commit()?)
}

pub fn set_version_hidden(conn: &mut Connection, version: i64, hidden: bool) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE games SET hidden = ?2 WHERE id = ?1",
        (version, hidden),
    )?;
    if hidden {
        tx.execute(
            "UPDATE game_groups SET pinned_game_id = NULL WHERE pinned_game_id = ?1",
            [version],
        )?;
    }
    Ok(tx.commit()?)
}

pub fn pin_version(conn: &Connection, version: i64, pinned: bool) -> Result<()> {
    conn.execute(
        "UPDATE game_groups SET pinned_game_id = iif(?2, ?1, NULL)
          WHERE id = (SELECT group_id FROM games WHERE id = ?1)",
        (version, pinned),
    )?;
    Ok(())
}

const STORES_JSON: &str = "(SELECT json_group_array(DISTINCT c.store) FROM copies c
       WHERE c.game_id = g.id AND c.family_copies = 0)";

pub fn duplicates(conn: &Connection) -> Result<Vec<Duplicate>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT g.group_id, g.title, {STORES_JSON} AS stores
           FROM games g JOIN game_groups gr ON gr.id = g.group_id
          WHERE g.hidden = 0 AND gr.hidden = 0 AND g.kind <> 'extra'
            AND (SELECT count(DISTINCT c.store) FROM copies c
                  WHERE c.game_id = g.id AND c.family_copies = 0) > 1
          ORDER BY g.title_normalized, g.id"
    ))?;
    let duplicates = stmt.query_map([], |row| {
        Ok(Duplicate {
            group_id: row.get(0)?,
            title: row.get(1)?,
            stores: json_column(row, "stores")?,
        })
    })?;
    Ok(duplicates.collect::<rusqlite::Result<_>>()?)
}

pub fn candidate(conn: &Connection, version: i64) -> Result<Candidate> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT g.id, coalesce(g.group_id, 0), g.title, g.release_year, {STORES_JSON} AS stores
               FROM games g WHERE g.id = ?1"
        ))?
        .query_row([version], |row| {
            Ok(Candidate {
                id: row.get(0)?,
                game: row.get(1)?,
                title: row.get(2)?,
                year: row.get(3)?,
                stores: json_column(row, "stores")?,
            })
        })?)
}

/// Minutos jogados de cada jogo, somando versões e lojas.
pub fn played_by_group(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let sql = format!(
        "SELECT gr.title, sum(v.played_minutes)
           FROM ({}) v JOIN game_groups gr ON gr.id = v.group_id
          GROUP BY gr.id",
        versions_everywhere()
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Resposta do "Já tenho?".
#[derive(Debug, Serialize)]
pub struct Owned {
    /// O jogo do título digitado, em qualquer edição.
    pub same: Vec<Candidate>,
    /// Títulos parecidos, que podem ser outro jogo.
    pub similar: Vec<Candidate>,
}

const OWNED_LIMIT: usize = 8;

/// Procura também entre os ocultos: a compra continua valendo.
pub fn owned(conn: &Connection, title: &str) -> Result<Owned> {
    let wanted = editions::parse(title).base;
    let (mut same, mut similar) = (Vec::new(), Vec::new());
    if !wanted.is_empty() {
        let mut groups = HashSet::new();
        let mut stmt = conn.prepare_cached(
            "SELECT id, title, group_id FROM games g
              WHERE EXISTS (SELECT 1 FROM copies c WHERE c.game_id = g.id AND c.family_copies = 0)",
        )?;
        let games = stmt.query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<i64>>(2)?,
            ))
        })?;
        let games: Vec<(i64, String, Option<i64>)> = games.collect::<rusqlite::Result<_>>()?;
        for (_, title, group) in &games {
            if editions::parse(title).base == wanted {
                groups.insert(*group);
            }
        }
        let found = search(conn, &wanted)?;
        for (id, _, group) in &games {
            if groups.contains(group) {
                same.push(candidate(conn, *id)?);
            } else if found.contains(id) && similar.len() < OWNED_LIMIT {
                similar.push(candidate(conn, *id)?);
            }
        }
    }
    Ok(Owned { same, similar })
}

pub fn summary(conn: &Connection) -> Result<LibrarySummary> {
    let total = conn.query_row(
        "SELECT count(*) FROM game_groups gr
          WHERE hidden = 0
            AND EXISTS (SELECT 1 FROM games g
                         WHERE g.group_id = gr.id AND g.hidden = 0 AND g.kind <> 'extra')",
        [],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare_cached(
        "SELECT (SELECT count(DISTINCT g.group_id)
                   FROM copies c JOIN games g ON g.id = c.game_id
                                 JOIN game_groups gr ON gr.id = g.group_id
                  WHERE c.store = ?1 AND c.family_copies = 0 AND g.hidden = 0 AND gr.hidden = 0
                    AND g.kind <> 'extra'),
                a.id IS NOT NULL, a.username, a.last_sync_at
           FROM (SELECT 1) LEFT JOIN accounts a ON a.store = ?1
          LIMIT 1",
    )?;
    let stores = Store::ALL
        .into_iter()
        .map(|store| {
            stmt.query_row([store.as_str()], |row| {
                Ok(StoreSummary {
                    store,
                    games: row.get(0)?,
                    connected: row.get(1)?,
                    username: row.get(2)?,
                    last_sync_at: row.get(3)?,
                })
            })
        })
        .collect::<rusqlite::Result<_>>()?;
    let family = conn.query_row(
        "SELECT sum(gr.hidden = 0 AND EXISTS (SELECT 1 FROM games g
                                                WHERE g.group_id = gr.id AND g.hidden = 0))
           FROM game_groups gr
          WHERE EXISTS (SELECT 1 FROM games g WHERE g.group_id = gr.id)
            AND NOT EXISTS (SELECT 1 FROM games g JOIN copies c ON c.game_id = g.id
                             WHERE g.group_id = gr.id AND c.family_copies = 0)",
        [],
        |r| r.get(0),
    )?;
    Ok(LibrarySummary {
        total,
        family,
        stores,
    })
}

/// Conta conectada. A v1 usa uma por loja.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: i64,
    pub external_id: String,
}

/// Acrescenta um jogo que nenhuma loja lista. `exe` é o programa que o abre.
pub fn add_manual(conn: &mut Connection, title: &str, exe: &std::path::Path) -> Result<()> {
    let title = title.trim();
    let normalized = normalize_title(title);
    if normalized.is_empty() {
        return Err(Error::Action("Escreva o nome do jogo.".into()));
    }
    if !exe.is_file() {
        return Err(Error::Action("Não achei esse arquivo.".into()));
    }
    let folder = exe
        .parent()
        .ok_or_else(|| Error::Action("O programa precisa estar numa pasta.".into()))?;
    let store = Store::Manual.as_str();
    let tx = conn.transaction()?;
    let taken: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM installs WHERE store = ?1 AND path = ?2)",
        (store, exe.to_string_lossy()),
        |row| row.get(0),
    )?;
    if taken {
        return Err(Error::Action("Esse programa já foi adicionado.".into()));
    }
    tx.execute(
        "INSERT OR IGNORE INTO accounts (store, external_id) VALUES (?1, 'local')",
        [store],
    )?;
    let account: i64 =
        tx.query_row("SELECT id FROM accounts WHERE store = ?1", [store], |row| {
            row.get(0)
        })?;
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM games g WHERE title_normalized = ?1
                AND NOT EXISTS (SELECT 1 FROM copies c WHERE c.game_id = g.id AND c.store = ?2)
              ORDER BY id LIMIT 1",
            (&normalized, store),
            |row| row.get(0),
        )
        .optional()?;
    let game = match existing {
        Some(game) => game,
        None => {
            tx.execute(
                "INSERT INTO games (title, title_normalized) VALUES (?1, ?2)",
                (title, &normalized),
            )?;
            tx.last_insert_rowid()
        }
    };
    // Um número que não volta a ser usado, mesmo depois de remover um jogo.
    let id: String = tx.query_row("SELECT lower(hex(randomblob(8)))", [], |row| row.get(0))?;
    tx.execute(
        "INSERT INTO copies (game_id, account_id, store, store_game_id, installed, install_path)
         VALUES (?1, ?2, ?3, ?4, 1, ?5)",
        (game, account, store, &id, folder.to_string_lossy()),
    )?;
    tx.execute(
        "INSERT INTO installs (store, store_game_id, path) VALUES (?1, ?2, ?3)",
        (store, &id, exe.to_string_lossy()),
    )?;
    grouping::regroup(&tx)?;
    Ok(tx.commit()?)
}

/// `Beat Cop (GOG)`, para mensagens.
pub fn copy_name(conn: &Connection, copy: i64) -> Result<String> {
    let (title, store): (String, String) = conn.query_row(
        "SELECT g.title, c.store FROM copies c JOIN games g ON g.id = c.game_id WHERE c.id = ?1",
        [copy],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(match Store::parse(&store) {
        Some(store) => format!("{title} ({store})"),
        None => title,
    })
}

/// Aponta um jogo avulso para o programa no lugar novo.
pub fn replace_program(conn: &Connection, copy: i64, exe: &std::path::Path) -> Result<()> {
    let folder = exe
        .parent()
        .filter(|_| exe.is_file())
        .ok_or_else(|| Error::Action("Não achei esse arquivo.".into()))?;
    conn.execute(
        "UPDATE installs SET path = ?2
          WHERE store = 'manual' AND store_game_id =
                (SELECT store_game_id FROM copies WHERE id = ?1 AND store = 'manual')",
        (copy, exe.to_string_lossy()),
    )?;
    conn.execute(
        "UPDATE copies SET install_path = ?2, installed = 1 WHERE id = ?1 AND store = 'manual'",
        (copy, folder.to_string_lossy()),
    )?;
    Ok(())
}

/// Corrige o nome de um jogo avulso. As artes e os dados são procurados de novo.
pub fn rename_manual(conn: &mut Connection, copy: i64, title: &str) -> Result<()> {
    let title = title.trim();
    let normalized = normalize_title(title);
    if normalized.is_empty() {
        return Err(Error::Action("Escreva o nome do jogo.".into()));
    }
    let tx = conn.transaction()?;
    let game: i64 = tx.query_row(
        "SELECT game_id FROM copies WHERE id = ?1 AND store = 'manual'",
        [copy],
        |row| row.get(0),
    )?;
    let shared: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM copies WHERE game_id = ?1 AND id <> ?2)",
        [game, copy],
        |row| row.get(0),
    )?;
    if shared {
        // O outro nome é da loja: esta cópia ganha o próprio.
        tx.execute(
            "INSERT INTO games (title, title_normalized) VALUES (?1, ?2)",
            (title, &normalized),
        )?;
        let own = tx.last_insert_rowid();
        tx.execute("UPDATE copies SET game_id = ?2 WHERE id = ?1", [copy, own])?;
    } else {
        tx.execute(
            "UPDATE games
                SET title = ?2, title_normalized = ?3, igdb_id = NULL, cover_url = NULL,
                    banner_url = NULL, hero_url = NULL, tall_art = NULL, banner_art = NULL,
                    wide_art = NULL, art_checked = 0, release_year = NULL
              WHERE id = ?1",
            (game, title, &normalized),
        )?;
    }
    grouping::regroup(&tx)?;
    Ok(tx.commit()?)
}

/// Tira um jogo avulso da biblioteca. Nada é apagado do disco.
pub fn remove_manual(conn: &mut Connection, copy: i64) -> Result<()> {
    let store = Store::Manual.as_str();
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM installs WHERE store = ?1 AND store_game_id =
             (SELECT store_game_id FROM copies WHERE id = ?2 AND store = ?1)",
        (store, copy),
    )?;
    tx.execute(
        "DELETE FROM copies WHERE id = ?1 AND store = ?2",
        (copy, store),
    )?;
    tx.execute(
        "DELETE FROM accounts WHERE store = ?1
            AND NOT EXISTS (SELECT 1 FROM copies c WHERE c.account_id = accounts.id)",
        [store],
    )?;
    delete_orphans(&tx)?;
    grouping::regroup(&tx)?;
    Ok(tx.commit()?)
}

/// Jogo como a loja informa, antes de virar cópia.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Imported {
    pub store_game_id: String,
    pub title: String,
    pub release_year: Option<i64>,
    pub cover_url: Option<String>,
    pub banner_url: Option<String>,
    pub hero_url: Option<String>,
    pub minutes: i64,
    /// Segundos desde 1970, em UTC.
    pub last_played: Option<i64>,
    /// DLCs deste jogo que a conta tem: id e nome.
    pub dlcs: Vec<(String, String)>,
    /// Quantos outros membros da Família Steam têm o jogo. 0: é da conta.
    pub family: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Installed {
    pub path: String,
    pub version: Option<String>,
    pub size_bytes: Option<i64>,
}

/// Jogos instalados, pelo id que a loja usa.
pub type InstalledMap = HashMap<String, Installed>;

pub fn account(conn: &Connection, store: Store) -> Result<Option<Account>> {
    Ok(conn
        .query_row(
            "SELECT id, external_id FROM accounts WHERE store = ?1",
            [store.as_str()],
            |row| {
                Ok(Account {
                    id: row.get(0)?,
                    external_id: row.get(1)?,
                })
            },
        )
        .optional()?)
}

/// Grava a conta da loja. Entrar de novo na mesma conta mantém a biblioteca;
/// entrar em outra troca tudo.
pub fn save_account(
    conn: &mut Connection,
    store: Store,
    external_id: &str,
    username: Option<&str>,
) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM accounts WHERE store = ?1 AND external_id <> ?2",
        (store.as_str(), external_id),
    )?;
    delete_orphans(&tx)?;
    grouping::regroup(&tx)?;
    tx.execute(
        "INSERT INTO accounts (store, external_id, username) VALUES (?1, ?2, ?3)
         ON CONFLICT (store, external_id) DO UPDATE SET username = excluded.username",
        (store.as_str(), external_id, username),
    )?;
    Ok(tx.commit()?)
}

pub fn remove_account(conn: &mut Connection, store: Store) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM accounts WHERE store = ?1", [store.as_str()])?;
    delete_orphans(&tx)?;
    grouping::regroup(&tx)?;
    Ok(tx.commit()?)
}

fn delete_orphans(conn: &Connection) -> Result<()> {
    conn.execute(
        "DELETE FROM games WHERE NOT EXISTS (SELECT 1 FROM copies c WHERE c.game_id = games.id)",
        [],
    )?;
    Ok(())
}

/// Ids da loja que já têm capa, para não buscar a arte de novo.
pub fn ids_with_cover(conn: &Connection, account_id: i64) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare(
        "SELECT c.store_game_id FROM copies c JOIN games g ON g.id = c.game_id
          WHERE c.account_id = ?1 AND g.cover_url IS NOT NULL",
    )?;
    let ids = stmt.query_map([account_id], |row| row.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// Deixa as cópias da conta iguais à lista da loja. Uma cópia nova entra no jogo
/// de mesmo título que ainda não tenha cópia dessa loja, ou cria um jogo.
/// Os jogos da família já guardados, para uma consulta que falhou não os apagar.
pub fn family_games(conn: &Connection, account_id: i64) -> Result<Vec<Imported>> {
    let mut stmt = conn.prepare(
        "SELECT c.store_game_id, g.title, c.family_copies
           FROM copies c JOIN games g ON g.id = c.game_id
          WHERE c.account_id = ?1 AND c.family_copies > 0",
    )?;
    let games = stmt.query_map([account_id], |row| {
        Ok(Imported {
            store_game_id: row.get(0)?,
            title: row.get(1)?,
            family: row.get(2)?,
            ..Imported::default()
        })
    })?;
    Ok(games.collect::<rusqlite::Result<_>>()?)
}

/// Marca o que está instalado agora, sem perguntar nada à loja. Diz se algo mudou.
pub fn update_installed(conn: &Connection, store: Store, installed: &InstalledMap) -> Result<bool> {
    let copies: Vec<(i64, String, bool, Option<String>)> = conn
        .prepare_cached(
            "SELECT id, store_game_id, installed, install_path FROM copies WHERE store = ?1",
        )?
        .query_map([store.as_str()], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut changed = false;
    for (id, game, was, path) in copies {
        let now = installed.get(&game);
        if was == now.is_some() && path.as_ref() == now.map(|local| &local.path) {
            continue;
        }
        if now.is_none() && path.as_deref().is_some_and(crate::installs::unplugged) {
            continue;
        }
        changed = true;
        conn.prepare_cached(
            "UPDATE copies SET installed = ?2, install_path = ?3, version = ?4, size_bytes = ?5
              WHERE id = ?1",
        )?
        .execute((
            id,
            now.is_some(),
            now.map(|local| &local.path),
            now.and_then(|local| local.version.as_ref()),
            now.and_then(|local| local.size_bytes),
        ))?;
    }
    Ok(changed)
}

pub fn import(
    conn: &mut Connection,
    store: Store,
    account_id: i64,
    games: &[Imported],
    installed: &InstalledMap,
) -> Result<()> {
    let tx = conn.transaction()?;
    let before: i64 = tx.query_row(
        "SELECT count(*) FROM copies WHERE account_id = ?1",
        [account_id],
        |row| row.get(0),
    )?;
    if games.is_empty() && before > 0 {
        return Err(Error::Response {
            store,
            reason: "a lista de jogos veio vazia. A biblioteca anterior foi mantida.".into(),
        });
    }

    let mut kept = HashSet::new();
    for game in games {
        let normalized = normalize_title(&game.title);
        let existing: Option<(i64, i64)> = tx
            .prepare_cached(
                "SELECT id, game_id FROM copies WHERE account_id = ?1 AND store_game_id = ?2",
            )?
            .query_row((account_id, &game.store_game_id), |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?;
        let same_title = || {
            tx.prepare_cached(
                "SELECT id FROM games g
                  WHERE title_normalized = ?1 AND ?1 <> ''
                    AND NOT EXISTS (SELECT 1 FROM copies c WHERE c.game_id = g.id AND c.store = ?2)
                  ORDER BY id LIMIT 1",
            )?
            .query_row((&normalized, store.as_str()), |row| row.get(0))
            .optional()
        };
        let game_id = match existing {
            Some((_, game_id)) => {
                // Com mais de uma cópia, o título pode ter vindo de outra loja.
                tx.prepare_cached(
                    "UPDATE games SET title = ?2, title_normalized = ?3
                      WHERE id = ?1 AND title <> ?2
                        AND (SELECT count(*) FROM copies WHERE game_id = ?1) = 1",
                )?
                .execute((game_id, &game.title, &normalized))?;
                game_id
            }
            None => match same_title()? {
                Some(game_id) => game_id,
                None => {
                    tx.prepare_cached(
                        "INSERT INTO games (title, title_normalized) VALUES (?1, ?2)",
                    )?
                    .execute((&game.title, &normalized))?;
                    tx.last_insert_rowid()
                }
            },
        };
        tx.prepare_cached(
            // A arte da própria loja se renova; a de outra loja só preenche o que falta.
            "UPDATE games
                SET release_year = coalesce(release_year, ?2),
                    cover_url = iif(only_copy, coalesce(?3, cover_url), coalesce(cover_url, ?3)),
                    banner_url = iif(only_copy, coalesce(?4, banner_url), coalesce(banner_url, ?4)),
                    hero_url = iif(only_copy, coalesce(?5, hero_url), coalesce(hero_url, ?5))
               FROM (SELECT count(*) <= 1 AS only_copy FROM copies WHERE game_id = ?1)
              WHERE id = ?1",
        )?
        .execute((
            game_id,
            game.release_year,
            &game.cover_url,
            &game.banner_url,
            &game.hero_url,
        ))?;

        let local = installed.get(&game.store_game_id);
        let copy_id: i64 = tx
            .prepare_cached(
                "INSERT INTO copies (game_id, account_id, store, store_game_id, installed,
                                     install_path, version, size_bytes, imported_minutes,
                                     last_played_at, family_copies)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, datetime(?10, 'unixepoch'), ?11)
                 ON CONFLICT (account_id, store_game_id) DO UPDATE SET
                     installed = excluded.installed, install_path = excluded.install_path,
                     version = excluded.version, size_bytes = excluded.size_bytes,
                     imported_minutes = excluded.imported_minutes,
                     last_played_at = excluded.last_played_at,
                     family_copies = excluded.family_copies
                 RETURNING id",
            )?
            .query_row(
                (
                    game_id,
                    account_id,
                    store.as_str(),
                    &game.store_game_id,
                    local.is_some(),
                    local.map(|i| &i.path),
                    local.and_then(|i| i.version.as_ref()),
                    local.and_then(|i| i.size_bytes),
                    game.minutes,
                    game.last_played,
                    game.family,
                ),
                |row| row.get(0),
            )?;
        kept.insert(copy_id);
        for (dlc, title) in &game.dlcs {
            tx.prepare_cached(
                "INSERT INTO dlcs (account_id, store_game_id, dlc_id, title) VALUES (?1,?2,?3,?4)
                 ON CONFLICT (account_id, dlc_id) DO UPDATE SET
                     store_game_id = excluded.store_game_id, title = excluded.title",
            )?
            .execute((account_id, &game.store_game_id, dlc, title))?;
        }
    }

    let all: Vec<i64> = tx
        .prepare("SELECT id FROM copies WHERE account_id = ?1")?
        .query_map([account_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in all.iter().filter(|id| !kept.contains(id)) {
        tx.execute(
            "INSERT INTO removed (store, title)
             SELECT c.store, g.title FROM copies c JOIN games g ON g.id = c.game_id
              WHERE c.id = ?1 AND c.family_copies = 0",
            [id],
        )?;
        tx.execute("DELETE FROM copies WHERE id = ?1", [id])?;
    }
    delete_orphans(&tx)?;
    grouping::regroup(&tx)?;
    tx.execute(
        "UPDATE accounts SET last_sync_at = datetime('now') WHERE id = ?1",
        [account_id],
    )?;
    Ok(tx.commit()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn seeded() -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        {
            let conn = db.lock();
            conn.execute_batch(
                "INSERT INTO accounts (id, store, external_id) VALUES (1,'steam','a'),(2,'gog','b');",
            )
            .unwrap();
            for (id, title) in [(1, "Baldur's Gate 3"), (2, "Pokémon™ Ação"), (3, "Oculto")] {
                conn.execute(
                    "INSERT INTO games (id, title, title_normalized) VALUES (?1, ?2, ?3)",
                    (id, title, normalize_title(title)),
                )
                .unwrap();
            }
            conn.execute_batch(
                "INSERT INTO copies (game_id, account_id, store, store_game_id, installed) VALUES
                   (1,1,'steam','1086940',1),(1,2,'gog','145',0),(2,1,'steam','9',0),(3,1,'steam','8',0);",
            )
            .unwrap();
            grouping::regroup(&conn).unwrap();
            // O id do grupo acompanha o do jogo num banco novo.
            conn.execute("UPDATE game_groups SET hidden = 1 WHERE id = 3", [])
                .unwrap();
        }
        (dir, db)
    }

    fn ids(db: &Database, search: &str, store: Option<Store>) -> Vec<i64> {
        let filter = GameFilter {
            search: search.into(),
            store,
            ..GameFilter::default()
        };
        list_games(&db.lock(), &filter, 0, 100)
            .unwrap()
            .games
            .iter()
            .map(|g| g.id)
            .collect()
    }

    #[test]
    fn keeps_family_games_apart() {
        let (_dir, db) = seeded();
        let mut conn = db.lock();
        conn.execute(
            "UPDATE copies SET family_copies = 2 WHERE store_game_id = '9'",
            [],
        )
        .unwrap();
        let list = |conn: &Connection, family: bool, search: &str| {
            let filter = GameFilter {
                family,
                search: search.into(),
                ..GameFilter::default()
            };
            let page = list_games(conn, &filter, 0, 100).unwrap();
            page.games.iter().map(|g| g.id).collect::<Vec<_>>()
        };
        assert_eq!(list(&conn, false, ""), [1]);
        assert_eq!(list(&conn, true, ""), [2]);
        let steam = GameFilter {
            store: Some(Store::Steam),
            ..GameFilter::default()
        };
        assert_eq!(list_games(&conn, &steam, 0, 100).unwrap().total, 1);
        // A busca acha os dois jeitos de ter.
        assert_eq!(list(&conn, false, "pokemon"), [2]);
        assert!(owned(&conn, "Pokémon Ação").unwrap().same.is_empty());
        let summary = summary(&conn).unwrap();
        assert_eq!((summary.family, summary.stores[0].games), (Some(1), 1));
        // Ocultar todos não tira a opção, por onde se volta atrás.
        conn.execute("UPDATE game_groups SET hidden = 1", [])
            .unwrap();
        assert_eq!(super::summary(&conn).unwrap().family, Some(0));
        // Sair da família não conta como jogo que sumiu.
        let account = 1;
        let mine = Imported {
            store_game_id: "1086940".into(),
            title: "Baldur's Gate 3".into(),
            ..Imported::default()
        };
        assert_eq!(family_games(&conn, account).unwrap()[0].family, 2);
        import(
            &mut conn,
            Store::Steam,
            account,
            &[mine],
            &InstalledMap::new(),
        )
        .unwrap();
        let removed: Vec<String> = conn
            .prepare("SELECT title FROM removed")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(removed, ["Oculto"]);
    }

    #[test]
    fn adds_and_removes_a_loose_game() {
        let (dir, db) = seeded();
        let mut conn = db.lock();
        let exe = dir.path().join("jogo.exe");
        std::fs::write(&exe, "").unwrap();
        assert!(add_manual(&mut conn, "  ", &exe).is_err());
        assert!(add_manual(&mut conn, "X", &dir.path().join("nada.exe")).is_err());
        // O mesmo nome de um jogo da Steam vira outra cópia dele.
        add_manual(&mut conn, "Baldurs Gate 3", &exe).unwrap();
        assert!(add_manual(&mut conn, "Outro", &exe).is_err());
        let copy: i64 = conn
            .query_row("SELECT id FROM copies WHERE store = 'manual'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let shared: i64 = conn
            .query_row(
                "SELECT count(*) FROM copies WHERE game_id = (SELECT game_id FROM copies WHERE id = ?1)",
                [copy],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(shared, 3);
        // O programa mudou de lugar.
        let moved = dir.path().join("novo.exe");
        assert!(replace_program(&conn, copy, &moved).is_err());
        std::fs::write(&moved, "").unwrap();
        replace_program(&conn, copy, &moved).unwrap();
        let path: String = conn
            .query_row(
                "SELECT path FROM installs WHERE store = 'manual'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(path, moved.to_string_lossy());
        remove_manual(&mut conn, copy).unwrap();
        assert!(account(&conn, Store::Manual).unwrap().is_none());
        add_manual(&mut conn, "Outro", &exe).unwrap();
    }

    #[test]
    fn filters_by_length_and_draws_a_game() {
        let (_dir, db) = seeded();
        let conn = db.lock();
        conn.execute_batch(
            "UPDATE games SET beat_minutes = 600 WHERE id = 1;
             UPDATE games SET beat_minutes = 0 WHERE id = 2;",
        )
        .unwrap();
        let with = |length| GameFilter {
            length,
            ..GameFilter::default()
        };
        let list = |filter: &GameFilter| list_games(&conn, filter, 0, 10).unwrap().games;
        assert_eq!(list(&with(Some((300, 900))))[0].beat_minutes, Some(600));
        assert!(list(&with(Some((0, 600)))).is_empty());
        // 0 é "o IGDB não sabe": não vale como duração.
        assert_eq!(list(&with(None))[1].beat_minutes, None);
        assert!(facets(&conn).unwrap().lengths);

        for _ in 0..20 {
            let drawn = random_game(&conn, &with(None), Some(1)).unwrap().unwrap();
            assert_eq!(drawn.id, 2);
        }
        // Só um jogo no filtro: melhor repetir do que não responder.
        let only = with(Some((300, 900)));
        assert_eq!(random_game(&conn, &only, Some(1)).unwrap().unwrap().id, 1);

        // O que já foi jogado desconta: faltam 100 minutos.
        conn.execute_batch("UPDATE copies SET imported_minutes = 500 WHERE store = 'steam'")
            .unwrap();
        assert!(list(&with(Some((300, 900)))).is_empty());
        assert_eq!(list(&with(Some((1, 121))))[0].id, 1);
    }

    #[test]
    fn normalizes_titles() {
        assert_eq!(
            normalize_title("Pokémon™: Baldur’s  Gate®"),
            "pokemon baldurs gate"
        );
        assert_eq!(normalize_title("!!!"), "");
        assert_eq!(normalize_title("Ведьмак 3"), "ведьмак 3");
    }

    #[test]
    fn searches_by_prefix_without_accents() {
        let (_dir, db) = seeded();
        for search in ["baldur's", "baldurs", "BALD gat", "gate 3"] {
            assert_eq!(ids(&db, search, None), [1], "{search}");
        }
        assert_eq!(ids(&db, "acao", None), [2]);
        assert_eq!(ids(&db, "  ", None), [1, 2]);
        for search in ["!!!", "\" OR *", "NOT xyz", "oculto"] {
            assert!(ids(&db, search, None).is_empty(), "{search}");
        }
    }

    #[test]
    fn a_store_tab_counts_only_its_own_copy() {
        let (_dir, db) = seeded();
        let conn = db.lock();
        conn.execute_batch(
            "UPDATE copies SET imported_minutes = 90, last_played_at = '2026-01-01'
              WHERE game_id = 1 AND store = 'steam';",
        )
        .unwrap();
        let steam = shelves(&conn, Some(Store::Steam)).unwrap().recent;
        assert_eq!((steam[0].id, steam[0].played_minutes), (1, 90));
        assert_eq!(steam[0].copies.len(), 1);
        // Jogado só na Steam: na GOG não é recente, nem novidade.
        let gog = shelves(&conn, Some(Store::Gog)).unwrap();
        assert!(gog.recent.is_empty() && gog.unplayed.is_empty());
        let there = game(&conn, 1, Some(Store::Gog)).unwrap().unwrap();
        assert_eq!((there.played_minutes, there.last_played_at), (0, None));
        assert_eq!(there.copies[0].store, Store::Gog);
        assert!(!there.copies[0].installed);
        let everywhere = game(&conn, 1, None).unwrap().unwrap();
        assert_eq!(
            (everywhere.played_minutes, everywhere.copies.len()),
            (90, 2)
        );
    }

    #[test]
    fn pages_the_library_and_fills_the_shelves() {
        let (_dir, db) = seeded();
        let conn = db.lock();
        let page = |offset| {
            let page = list_games(&conn, &GameFilter::default(), offset, 1).unwrap();
            let ids: Vec<_> = page.games.iter().map(|g| g.id).collect();
            (page.total, ids)
        };
        assert_eq!(page(0), (2, vec![1]));
        assert_eq!(page(1), (2, vec![2]));
        assert_eq!(page(2).1, [0; 0]);
        assert_eq!(game(&conn, 2, None).unwrap().unwrap().id, 2);
        assert!(game(&conn, 3, None).unwrap().unwrap().hidden);
        assert!(game(&conn, 4, None).unwrap().is_none());

        let ids = |games: &[Game]| games.iter().map(|g| g.id).collect::<Vec<_>>();
        let before = shelves(&conn, None).unwrap();
        // A ordem dos não jogados muda a cada dia: aqui só importa quem está.
        let mut unplayed = ids(&before.unplayed);
        unplayed.sort();
        assert_eq!((ids(&before.recent), unplayed), (vec![], vec![1, 2]));
        conn.execute_batch(
            "UPDATE copies SET last_played_at = '2026-01-01 10:00:00' WHERE game_id IN (2, 3);
             UPDATE copies SET imported_minutes = 5 WHERE store_game_id = '1086940';",
        )
        .unwrap();
        let after = shelves(&conn, None).unwrap();
        assert_eq!(
            (ids(&after.recent), ids(&after.unplayed)),
            (vec![2], vec![])
        );
        assert!(shelves(&conn, Some(Store::Gog)).unwrap().recent.is_empty());
    }

    #[test]
    fn highlights_what_was_just_installed() {
        let (_dir, db) = seeded();
        let conn = db.lock();
        let fresh = |store| -> Vec<i64> {
            let games = shelves(&conn, store).unwrap().fresh;
            assert!(games.iter().all(|game| game.fresh));
            games.iter().map(|game| game.id).collect()
        };
        // O que já estava instalado na primeira sincronização não é novidade.
        conn.execute_batch("UPDATE copies SET installed = 0")
            .unwrap();
        assert_eq!(fresh(None), [0; 0]);
        let here = InstalledMap::from([("1086940".to_owned(), Installed::default())]);
        update_installed(&conn, Store::Steam, &here).unwrap();
        assert_eq!((fresh(None), fresh(Some(Store::Gog))), (vec![1], vec![]));
        conn.execute_batch(
            "INSERT INTO play_sessions (copy_id, started_at, ended_at)
             SELECT id, datetime('now', '+1 minute'), datetime('now', '+2 minutes')
               FROM copies WHERE store = 'steam' AND store_game_id = '1086940'",
        )
        .unwrap();
        assert_eq!(fresh(None), [0; 0]);
    }

    #[test]
    fn shows_one_game_per_group() {
        let (_dir, db) = seeded();
        let conn = &mut *db.lock();
        conn.execute_batch(
            "INSERT INTO games (id, title, title_normalized, release_year, genres) VALUES
               (4, 'Pokémon Ação Remastered', 'pokemon acao remastered', 2020, '[\"RPG\"]'),
               (5, 'Pokémon Ação Playtest', 'pokemon acao playtest', 2024, '[]');
             INSERT INTO copies (game_id, account_id, store, store_game_id, installed,
                                 imported_minutes, last_played_at) VALUES
               (4,2,'gog','40',0,60,NULL), (5,1,'steam','50',1,30,'2026-01-01 10:00:00');",
        )
        .unwrap();
        grouping::regroup(conn).unwrap();
        let find = |conn: &Connection, filter: GameFilter| {
            list_games(conn, &filter, 0, 100).unwrap().games
        };
        let search = |text: &str| GameFilter {
            search: text.into(),
            ..GameFilter::default()
        };

        let games = find(conn, search("pokemon"));
        assert_eq!(games.len(), 1);
        // O teste conta nas horas e nunca é a versão padrão, nem jogado ou instalado.
        assert_eq!(
            (
                games[0].title.as_str(),
                games[0].version_id,
                games[0].versions,
                games[0].played_minutes
            ),
            ("Pokémon™ Ação", 4, 3, 90)
        );
        assert_eq!(find(conn, search("pokemon playtest"))[0].version_id, 5);
        let steam = GameFilter {
            store: Some(Store::Steam),
            ..search("pokmon")
        };
        assert_eq!(find(conn, steam)[0].version_id, 2);
        assert_eq!(summary(conn).unwrap().total, 2);

        for filter in [
            GameFilter {
                year: Some(2020),
                ..GameFilter::default()
            },
            GameFilter {
                genre: Some("RPG".into()),
                ..GameFilter::default()
            },
        ] {
            assert_eq!(find(conn, filter).len(), 1);
        }
        let sorted = |sort| {
            let filter = GameFilter {
                sort,
                ..GameFilter::default()
            };
            find(conn, filter)[0].id
        };
        assert_eq!((sorted(Sort::Name), sorted(Sort::Playtime)), (1, 2));
        assert_eq!((sorted(Sort::Recent), sorted(Sort::Release)), (2, 2));
        let facets = facets(conn).unwrap();
        assert_eq!(
            (facets.years, facets.genres),
            (vec![2024, 2020], vec!["RPG".into()])
        );

        pin_version(conn, 2, true).unwrap();
        let list = versions(conn, 2).unwrap();
        assert_eq!(list.iter().map(|v| v.id).collect::<Vec<_>>(), [2, 4, 5]);
        assert!(list[0].pinned);
        set_version_hidden(conn, 2, true).unwrap();
        let shown = game(conn, 2, None).unwrap().unwrap();
        assert_eq!(
            (shown.version_id, shown.versions, shown.hidden),
            (4, 2, false)
        );
        assert_eq!(versions(conn, 2).unwrap().len(), 3);

        set_favorite(conn, 2, true).unwrap();
        let favorites = GameFilter {
            favorite: true,
            ..GameFilter::default()
        };
        assert_eq!(find(conn, favorites).len(), 1);
        set_hidden(conn, 2, true).unwrap();
        let hidden = GameFilter {
            hidden: true,
            ..GameFilter::default()
        };
        assert_eq!(find(conn, hidden).len(), 2);
        assert_eq!(summary(conn).unwrap().total, 1);
    }

    #[test]
    fn answers_whether_the_game_is_owned() {
        let (_dir, db) = seeded();
        let conn = &*db.lock();
        let ids = |list: &[Candidate]| list.iter().map(|c| c.id).collect::<Vec<_>>();
        let same = owned(conn, "Baldurs Gate 3: Deluxe Edition").unwrap();
        assert_eq!((ids(&same.same), ids(&same.similar)), (vec![1], vec![]));
        assert_eq!(same.same[0].stores.len(), 2);
        let similar = owned(conn, "Baldur's Gate").unwrap();
        assert_eq!(
            (ids(&similar.same), ids(&similar.similar)),
            (vec![], vec![1])
        );
        assert_eq!(ids(&owned(conn, "oculto").unwrap().same), [3]);
        assert!(owned(conn, "Hades").unwrap().similar.is_empty());
        assert_eq!(duplicates(conn).unwrap().len(), 1);
    }

    #[test]
    fn filters_by_store_and_lists_copies() {
        let (_dir, db) = seeded();
        assert_eq!(ids(&db, "", Some(Store::Gog)), [1]);
        assert!(ids(&db, "pokemon", Some(Store::Gog)).is_empty());
        let games = list_games(&db.lock(), &GameFilter::default(), 0, 100)
            .unwrap()
            .games;
        assert_eq!(games[0].copies.len(), 2);
        assert!(
            games[0]
                .copies
                .iter()
                .any(|c| c.store == Store::Steam && c.installed)
        );
        let summary = summary(&db.lock()).unwrap();
        assert_eq!(summary.total, 2);
        let counts: Vec<_> = summary
            .stores
            .iter()
            .map(|s| (s.games, s.connected))
            .collect();
        assert_eq!(
            counts,
            [
                (2, true),
                (1, true),
                (0, false),
                (0, false),
                (0, false),
                (0, false)
            ]
        );
    }

    #[test]
    fn index_follows_updates_and_deletes() {
        let (_dir, db) = seeded();
        db.lock()
            .execute(
                "UPDATE games SET title = 'Hades', title_normalized = 'hades' WHERE id = 1",
                [],
            )
            .unwrap();
        assert!(ids(&db, "baldurs", None).is_empty());
        assert_eq!(ids(&db, "hades", None), [1]);
        db.lock()
            .execute("DELETE FROM accounts WHERE id = 1", [])
            .unwrap();
        db.lock()
            .execute("DELETE FROM games WHERE id = 1", [])
            .unwrap();
        assert!(ids(&db, "hades", None).is_empty());
        let copies: i64 = db
            .lock()
            .query_row("SELECT count(*) FROM copies", [], |r| r.get(0))
            .unwrap();
        assert_eq!(copies, 0);
    }

    fn imported(id: &str, title: &str) -> Imported {
        Imported {
            store_game_id: id.into(),
            title: title.into(),
            ..Imported::default()
        }
    }

    #[test]
    fn imports_and_joins_the_same_title() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = &mut *db.lock();
        save_account(conn, Store::Steam, "s", Some("José")).unwrap();
        save_account(conn, Store::Gog, "g", None).unwrap();
        let steam = account(conn, Store::Steam).unwrap().unwrap().id;
        let gog = account(conn, Store::Gog).unwrap().unwrap().id;

        let hades = Imported {
            cover_url: Some("capa".into()),
            minutes: 90,
            last_played: Some(1_700_000_000),
            ..imported("1", "Hades™")
        };
        let installed = InstalledMap::from([(
            "1".into(),
            Installed {
                path: "D:/Hades".into(),
                ..Installed::default()
            },
        )]);
        // Dois jogos de mesmo nome na mesma loja continuam separados.
        let games = [hades, imported("2", "Prey"), imported("3", "Prey")];
        for _ in 0..2 {
            import(conn, Store::Steam, steam, &games, &installed).unwrap();
        }
        import(
            conn,
            Store::Gog,
            gog,
            &[imported("9", "hades"), imported("8", "Celeste")],
            &InstalledMap::new(),
        )
        .unwrap();

        let list = list_games(conn, &GameFilter::default(), 0, 100)
            .unwrap()
            .games;
        let titles: Vec<_> = list
            .iter()
            .map(|g| (g.title.as_str(), g.copies.len()))
            .collect();
        assert_eq!(
            titles,
            [("Celeste", 1), ("Hades™", 2), ("Prey", 1), ("Prey", 1)]
        );
        assert_eq!(list[1].played_minutes, 90);
        assert_eq!(
            list[1].last_played_at.as_deref(),
            Some("2023-11-14 22:13:20")
        );
        assert!(
            list[1]
                .copies
                .iter()
                .any(|c| c.installed && c.store == Store::Steam)
        );
        assert_eq!(
            ids_with_cover(conn, steam).unwrap(),
            HashSet::from(["1".into()])
        );

        // Lista vazia não apaga a biblioteca; jogo que saiu da lista sai daqui.
        assert!(import(conn, Store::Steam, steam, &[], &InstalledMap::new()).is_err());
        import(
            conn,
            Store::Steam,
            steam,
            &games[1..2],
            &InstalledMap::new(),
        )
        .unwrap();
        assert_eq!(summary(conn).unwrap().total, 3);

        // A mesma conta mantém os jogos; outra conta troca.
        save_account(conn, Store::Gog, "g", Some("jg")).unwrap();
        assert_eq!(summary(conn).unwrap().stores[1].games, 2);
        save_account(conn, Store::Gog, "outra", None).unwrap();
        assert_eq!(summary(conn).unwrap().total, 1);
        remove_account(conn, Store::Steam).unwrap();
        let summary = summary(conn).unwrap();
        assert_eq!((summary.total, summary.stores[0].connected), (0, false));
    }
}
