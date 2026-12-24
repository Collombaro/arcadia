//! Junta as versões do mesmo jogo num grupo. O resultado depende só dos jogos e
//! das escolhas da pessoa, então pode ser refeito a cada sincronização.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension};

use crate::editions::{self, Kind, Parsed};
use crate::error::Result;
use crate::library::normalize_title;

/// Edições do mesmo jogo saem perto uma da outra. Mais que isso, pergunta antes.
const MAX_YEARS_APART: i64 = 3;

struct Version {
    id: i64,
    title: String,
    normalized: String,
    year: Option<i64>,
    group: Option<i64>,
    /// Cópias como `loja:id`, a forma usada em `group_decisions`.
    copies: Vec<String>,
    parsed: Parsed,
    /// Chave do IGDB e se é um remake.
    igdb: Option<(i64, bool)>,
}

impl Version {
    fn shares_store(&self, other: &Version) -> bool {
        let store = |key: &str| key.split(':').next().map(str::to_owned);
        self.copies
            .iter()
            .any(|a| other.copies.iter().any(|b| store(a) == store(b)))
    }
}

/// Dois jogos que podem ser o mesmo, para a pessoa decidir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Suggestion {
    pub game: i64,
    pub other: i64,
}

fn read_versions(conn: &Connection) -> Result<Vec<Version>> {
    let mut stmt = conn.prepare_cached(
        "SELECT g.id, g.title, g.title_normalized, g.release_year, g.group_id,
                coalesce(group_concat(c.store || ':' || c.store_game_id, char(10)), ''),
                g.igdb_id, g.igdb_remake
           FROM games g LEFT JOIN copies c ON c.game_id = g.id
          GROUP BY g.id ORDER BY g.id",
    )?;
    let versions = stmt.query_map([], |row| {
        let title: String = row.get(1)?;
        let copies: String = row.get(5)?;
        Ok(Version {
            id: row.get(0)?,
            normalized: row.get(2)?,
            year: row.get(3)?,
            group: row.get(4)?,
            copies: copies.lines().map(str::to_owned).collect(),
            parsed: editions::parse(&title),
            igdb: row
                .get::<_, Option<i64>>(6)?
                .map(|key| Ok::<_, rusqlite::Error>((key, row.get(7)?)))
                .transpose()?,
            title,
        })
    })?;
    Ok(versions.collect::<rusqlite::Result<_>>()?)
}

/// Índices de `versions` reunidos em conjuntos, sem juntar o que foi separado.
struct Sets {
    set_of: Vec<usize>,
    apart: HashSet<(usize, usize)>,
}

impl Sets {
    fn same(&self, a: usize, b: usize) -> bool {
        self.set_of[a] == self.set_of[b]
    }

    fn join(&mut self, a: usize, b: usize) {
        let (from, to) = (self.set_of[b], self.set_of[a]);
        let refused = self.apart.iter().any(|&(x, y)| {
            let sets = (self.set_of[x], self.set_of[y]);
            sets == (from, to) || sets == (to, from)
        });
        if from != to && !refused {
            for set in self.set_of.iter_mut().filter(|set| **set == from) {
                *set = to;
            }
        }
    }
}

fn read_decisions(conn: &Connection, versions: &[Version]) -> Result<Vec<(usize, usize, bool)>> {
    let by_copy: HashMap<&str, usize> = versions
        .iter()
        .enumerate()
        .flat_map(|(i, v)| v.copies.iter().map(move |copy| (copy.as_str(), i)))
        .collect();
    let mut stmt = conn.prepare_cached("SELECT a, b, together FROM group_decisions")?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get(2)?,
        ))
    })?;
    let mut decisions = Vec::new();
    for row in rows {
        let (a, b, together) = row?;
        // Uma loja desconectada deixa a escolha guardada para quando voltar.
        if let (Some(&a), Some(&b)) = (by_copy.get(a.as_str()), by_copy.get(b.as_str()))
            && a != b
        {
            decisions.push((a, b, together));
        }
    }
    Ok(decisions)
}

/// O que as regras dizem sobre dois jogos de mesmo nome.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Join,
    Ask,
}

fn compare(a: &Version, b: &Version, repeated: bool) -> Verdict {
    let (ka, kb) = (a.parsed.kind, b.parsed.kind);
    // Um remake tem o nome do original e é outro jogo.
    if let (Some((x, remade_a)), Some((y, remade_b))) = (a.igdb, b.igdb)
        && x != y
        && (remade_a || remade_b)
    {
        return Verdict::Ask;
    }
    if a.parsed.vague || b.parsed.vague {
        return Verdict::Ask;
    }
    if ka.is_side() || kb.is_side() {
        // O teste e a trilha acompanham o jogo na loja onde foram comprados.
        return if a.shares_store(b) {
            Verdict::Join
        } else {
            Verdict::Ask
        };
    }
    // Uma loja não vende o mesmo jogo duas vezes com o mesmo nome.
    if a.normalized == b.normalized {
        return Verdict::Ask;
    }
    let remaster = ka == Kind::Remaster || kb == Kind::Remaster;
    match (a.year, b.year) {
        _ if remaster && !repeated => Verdict::Join,
        (Some(x), Some(y)) if (x - y).abs() <= MAX_YEARS_APART => Verdict::Join,
        (Some(_), Some(_)) => Verdict::Ask,
        // Sem ano, um nome que já serve a dois jogos não diz qual é.
        _ if repeated => Verdict::Ask,
        _ => Verdict::Join,
    }
}

fn arrange(conn: &Connection, versions: &[Version]) -> Result<(Sets, Vec<Suggestion>)> {
    let decisions = read_decisions(conn, versions)?;
    let mut sets = Sets {
        set_of: (0..versions.len()).collect(),
        apart: HashSet::new(),
    };
    for &(a, b, _) in decisions.iter().filter(|d| d.2) {
        sets.join(a, b);
    }
    let apart = decisions.iter().filter(|d| !d.2).map(|d| (d.0, d.1));
    sets.apart = apart.collect();

    // O que o IGDB diz ser o mesmo jogo fica junto, com qualquer nome.
    let mut by_key: HashMap<i64, usize> = HashMap::new();
    for (i, version) in versions.iter().enumerate() {
        if let Some((key, _)) = version.igdb
            && !version.parsed.kind.is_side()
        {
            let first = *by_key.entry(key).or_insert(i);
            sets.join(first, i);
        }
    }

    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, version) in versions.iter().enumerate() {
        if !version.parsed.base.is_empty() {
            by_name.entry(&version.parsed.base).or_default().push(i);
        }
    }
    let mut doubts = Vec::new();
    for members in by_name.values().filter(|members| members.len() > 1) {
        let games: Vec<_> = members
            .iter()
            .copied()
            .filter(|&i| !versions[i].parsed.kind.is_side())
            .collect();
        let mut names = HashSet::new();
        let repeated = games
            .iter()
            .any(|&i| !names.insert(&versions[i].normalized));
        let sides = members.iter().filter(|i| !games.contains(i));
        // Os jogos primeiro; testes e extras só se ligam a um jogo.
        let pairs = games
            .iter()
            .enumerate()
            .flat_map(|(n, &a)| games[n + 1..].iter().map(move |&b| (a, b)))
            .chain(sides.flat_map(|&b| games.iter().map(move |&a| (a, b))));
        for (a, b) in pairs {
            match compare(&versions[a], &versions[b], repeated) {
                Verdict::Join => sets.join(a, b),
                Verdict::Ask => doubts.push((a, b)),
            }
        }
    }

    // "Dandara: Trials of Fear Edition": edição de nome desconhecido, ao lado do jogo.
    for (i, version) in versions.iter().enumerate() {
        let Some(name) = version.parsed.base.strip_suffix(" edition") else {
            continue;
        };
        let game = name
            .match_indices(' ')
            .rev()
            .find_map(|(end, _)| by_name.get(&name[..end]))
            .and_then(|members| {
                members
                    .iter()
                    .find(|&&m| !versions[m].parsed.kind.is_side())
            });
        doubts.extend(game.map(|&game| (game, i)));
    }

    // Uma pergunta por par de grupos, só sobre o que continua separado.
    let mut asked = HashSet::new();
    let mut suggestions = Vec::new();
    for (a, b) in doubts {
        let decided = sets.apart.contains(&(a, b)) || sets.apart.contains(&(b, a));
        let pair = (
            sets.set_of[a].min(sets.set_of[b]),
            sets.set_of[a].max(sets.set_of[b]),
        );
        if !sets.same(a, b) && !decided && asked.insert(pair) {
            suggestions.push(Suggestion {
                game: versions[a].id,
                other: versions[b].id,
            });
        }
    }
    Ok((sets, suggestions))
}

pub fn suggestions(conn: &Connection) -> Result<Vec<Suggestion>> {
    Ok(arrange(conn, &read_versions(conn)?)?.1)
}

/// Refaz os grupos. Cada um mantém o favorito, o oculto e a versão fixada.
pub fn regroup(conn: &Connection) -> Result<()> {
    let versions = read_versions(conn)?;
    let (sets, _) = arrange(conn, &versions)?;
    let mut members: BTreeMap<usize, Vec<&Version>> = BTreeMap::new();
    for (i, version) in versions.iter().enumerate() {
        members.entry(sets.set_of[i]).or_default().push(version);
    }

    let mut taken = HashSet::new();
    let mut update_group = conn.prepare_cached(
        "UPDATE game_groups SET title = ?2, title_normalized = ?3
          WHERE id = ?1 AND title <> ?2",
    )?;
    let mut update_game = conn.prepare_cached(
        "UPDATE games SET group_id = ?2, kind = ?3, edition = ?4
          WHERE id = ?1 AND (group_id, kind, edition) IS NOT (?2, ?3, ?4)",
    )?;
    for versions in members.values() {
        let title = group_title(versions);
        let normalized = normalize_title(title);
        // O grupo da versão mais importante fica; os outros se juntam a ele.
        let mut old: Vec<_> = versions.to_vec();
        old.sort_by_key(|v| (v.parsed.kind.is_side(), v.parsed.kind != Kind::Main, v.id));
        let old: Vec<i64> = old.iter().filter_map(|v| v.group).collect();
        let group = match old.iter().find(|group| !taken.contains(*group)) {
            Some(&group) => {
                update_group.execute((group, title, &normalized))?;
                group
            }
            None => {
                conn.prepare_cached(
                    "INSERT INTO game_groups (title, title_normalized) VALUES (?1, ?2)",
                )?
                .execute((title, &normalized))?;
                conn.last_insert_rowid()
            }
        };
        taken.insert(group);
        for other in old.iter().filter(|other| **other != group) {
            conn.prepare_cached(
                "UPDATE game_groups SET favorite = max(favorite, o.starred)
                   FROM (SELECT favorite AS starred FROM game_groups WHERE id = ?2) o
                  WHERE id = ?1",
            )?
            .execute((group, other))?;
        }
        for version in versions {
            // "The Jackbox Party Pack" é um jogo; uma trilha sonora sozinha não é.
            let kind = match version.parsed.kind {
                Kind::Extra if version.parsed.vague && versions.len() == 1 => Kind::Main,
                kind => kind,
            };
            update_game.execute((version.id, group, kind.as_str(), &version.parsed.edition))?;
        }
    }
    conn.execute(
        "DELETE FROM game_groups
          WHERE NOT EXISTS (SELECT 1 FROM games g WHERE g.group_id = game_groups.id)",
        [],
    )?;
    conn.execute(
        "UPDATE game_groups SET pinned_game_id = NULL
          WHERE pinned_game_id IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM games g
                             WHERE g.id = pinned_game_id AND g.group_id = game_groups.id)",
        [],
    )?;
    Ok(())
}

/// O nome do jogo sem a edição. Um jogo sozinho fica com o nome inteiro.
fn group_title<'a>(versions: &[&'a Version]) -> &'a str {
    if let [only] = versions {
        return &only.title;
    }
    let plain = versions.iter().find(|v| v.parsed.kind == Kind::Main);
    let version = plain
        .or_else(|| versions.iter().find(|v| !v.parsed.kind.is_side()))
        .unwrap_or(&versions[0]);
    editions::clean_title(&version.title)
}

fn copies_of(conn: &Connection, game: i64) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare_cached("SELECT store || ':' || store_game_id FROM copies WHERE game_id = ?1")?;
    let copies = stmt.query_map([game], |row| row.get(0))?;
    Ok(copies.collect::<rusqlite::Result<_>>()?)
}

fn members_of(conn: &Connection, game: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id FROM games WHERE group_id = (SELECT group_id FROM games WHERE id = ?1)",
    )?;
    let ids = stmt.query_map([game], |row| row.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

fn decide(conn: &Connection, game: i64, other: i64, together: bool) -> Result<()> {
    let others = copies_of(conn, other)?;
    for a in copies_of(conn, game)? {
        for b in &others {
            conn.prepare_cached(
                "INSERT INTO group_decisions (a, b, together) VALUES (min(?1, ?2), max(?1, ?2), ?3)
                 ON CONFLICT (a, b) DO UPDATE SET together = excluded.together",
            )?
            .execute((&a, b, together))?;
        }
    }
    Ok(())
}

fn forget(conn: &Connection, game: i64, other: i64, together: bool) -> Result<()> {
    let others = copies_of(conn, other)?;
    for a in copies_of(conn, game)? {
        for b in &others {
            conn.prepare_cached(
                "DELETE FROM group_decisions
                  WHERE a = min(?1, ?2) AND b = max(?1, ?2) AND together = ?3",
            )?
            .execute((&a, b, together))?;
        }
    }
    Ok(())
}

/// Junta os grupos dos dois jogos.
pub fn join(conn: &mut Connection, game: i64, other: i64) -> Result<()> {
    let tx = conn.transaction()?;
    for a in members_of(&tx, game)? {
        for b in members_of(&tx, other)? {
            forget(&tx, a, b, false)?;
            // Todos os pares: cada versão pode mudar de regra ou de loja depois.
            decide(&tx, a, b, true)?;
        }
    }
    regroup(&tx)?;
    Ok(tx.commit()?)
}

/// Tira a versão do grupo.
pub fn split(conn: &mut Connection, game: i64) -> Result<()> {
    let tx = conn.transaction()?;
    for other in members_of(&tx, game)? {
        if other != game {
            decide(&tx, game, other, false)?;
        }
    }
    regroup(&tx)?;
    Ok(tx.commit()?)
}

/// Responde a uma sugestão com "manter separados".
pub fn keep_apart(conn: &mut Connection, game: i64, other: i64) -> Result<()> {
    let tx = conn.transaction()?;
    for a in members_of(&tx, game)? {
        for b in members_of(&tx, other)? {
            if a != b {
                decide(&tx, a, b, false)?;
            }
        }
    }
    regroup(&tx)?;
    Ok(tx.commit()?)
}

/// Grupo de uma versão, depois de juntar ou separar.
pub fn group_of(conn: &Connection, game: i64) -> Result<Option<i64>> {
    Ok(conn
        .query_row("SELECT group_id FROM games WHERE id = ?1", [game], |row| {
            row.get(0)
        })
        .optional()?
        .flatten())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    type Row<'a> = (&'a str, &'a str, Option<i64>);

    /// Cada linha é `(lojas, título, ano)`, com as lojas como na lista `SGEA`.
    fn library(rows: &[Row]) -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        {
            let conn = db.lock();
            conn.execute_batch(
                "INSERT INTO accounts (id, store, external_id) VALUES
                   (1,'steam','a'),(2,'gog','b'),(3,'epic','c'),(4,'amazon','d')",
            )
            .unwrap();
            for (i, (stores, title, year)) in rows.iter().enumerate() {
                conn.execute(
                    "INSERT INTO games (id, title, title_normalized, release_year)
                     VALUES (?1, ?2, ?3, ?4)",
                    (i as i64 + 1, title, normalize_title(title), year),
                )
                .unwrap();
                for store in stores.chars() {
                    let id = "SGEA".find(store).unwrap() as i64 + 1;
                    conn.execute(
                        "INSERT INTO copies (game_id, account_id, store, store_game_id)
                         SELECT ?1, id, store, 'x' || ?1 FROM accounts WHERE id = ?2",
                        (i as i64 + 1, id),
                    )
                    .unwrap();
                }
            }
            regroup(&conn).unwrap();
        }
        (dir, db)
    }

    /// Grupos com mais de uma versão: nome e títulos.
    fn groups(conn: &Connection) -> Vec<(String, Vec<String>)> {
        let mut stmt = conn
            .prepare(
                "SELECT gr.title, group_concat(g.title, '|' ORDER BY g.id)
                   FROM game_groups gr JOIN games g ON g.group_id = gr.id
                  GROUP BY gr.id HAVING count(*) > 1 ORDER BY min(g.id)",
            )
            .unwrap();
        stmt.query_map([], |row| {
            let titles: String = row.get(1)?;
            Ok((row.get(0)?, titles.split('|').map(str::to_owned).collect()))
        })
        .unwrap()
        .map(|row| row.unwrap())
        .collect()
    }

    fn asked(conn: &Connection) -> Vec<(i64, i64)> {
        let list = suggestions(conn).unwrap();
        list.iter().map(|s| (s.game, s.other)).collect()
    }

    #[test]
    fn groups_editions_tests_and_extras() {
        let (_dir, db) = library(&[
            ("G", "BioShock™", Some(2007)),
            ("G", "BioShock™ Remastered", Some(2016)),
            ("E", "BioShock: Legacy Edition", None),
            ("G", "BioShock Infinite Complete Edition", Some(2013)),
            ("S", "Fallout 76", Some(2020)),
            ("S", "Fallout 76 Public Test Server", Some(2022)),
            ("EA", "Q.U.B.E. 2", Some(2018)),
            ("E", "Q.U.B.E. 2 Soundtrack", None),
            ("E", "Control", None),
            ("G", "Control Ultimate Edition", Some(2020)),
            ("S", "Só o Teste Playtest", None),
        ]);
        let conn = db.lock();
        let names: Vec<_> = groups(&conn)
            .into_iter()
            .map(|(title, versions)| (title, versions.len()))
            .collect();
        let expected = [
            ("BioShock™", 3),
            ("Fallout 76", 2),
            ("Q.U.B.E. 2", 2),
            ("Control", 2),
        ];
        assert_eq!(names, expected.map(|(title, n)| (title.to_owned(), n)));
        assert_eq!(asked(&conn), []);
    }

    #[test]
    fn asks_when_the_name_is_not_enough() {
        let (_dir, db) = library(&[
            ("G", "Thief™ Gold", Some(1998)),
            ("G", "THIEF: Definitive Edition", Some(2014)),
            ("E", "Death Stranding", None),
            ("E", "Death Stranding Pack", None),
            // Outra loja: a trilha pode ser de uma compra diferente.
            ("S", "Hades", Some(2020)),
            ("E", "Hades Soundtrack", None),
            ("S", "Prey", Some(2006)),
            ("S", "Prey", Some(2017)),
            ("A", "Dandara", Some(2018)),
            ("E", "Dandara: Trials of Fear Edition", None),
        ]);
        let conn = db.lock();
        assert_eq!(groups(&conn), []);
        assert_eq!(asked(&conn), [(3, 4), (5, 6), (7, 8), (1, 2), (9, 10)]);
    }

    #[test]
    fn choices_survive_a_new_sync() {
        let (_dir, db) = library(&[
            ("E", "Control", None),
            ("G", "Control Ultimate Edition", Some(2020)),
            ("G", "Thief™ Gold", Some(1998)),
            ("G", "THIEF: Definitive Edition", Some(2014)),
        ]);
        let conn = &mut *db.lock();
        conn.execute("UPDATE game_groups SET favorite = 1", [])
            .unwrap();
        split(conn, 2).unwrap();
        assert_eq!((groups(conn), asked(conn)), (vec![], vec![(3, 4)]));
        join(conn, 3, 4).unwrap();
        for _ in 0..2 {
            regroup(conn).unwrap();
            assert_eq!(groups(conn).len(), 1);
            assert_eq!(asked(conn), []);
        }
        // A loja sai e volta, com outros ids no banco.
        conn.execute_batch(
            "CREATE TEMP TABLE volta AS SELECT * FROM copies WHERE store = 'gog';
             DELETE FROM copies WHERE store = 'gog';",
        )
        .unwrap();
        regroup(conn).unwrap();
        conn.execute("INSERT INTO copies SELECT * FROM volta", [])
            .unwrap();
        regroup(conn).unwrap();
        assert_eq!(groups(conn).len(), 1);
        assert_ne!(group_of(conn, 1).unwrap(), group_of(conn, 2).unwrap());

        join(conn, 1, 2).unwrap();
        assert_eq!(group_of(conn, 1).unwrap(), group_of(conn, 2).unwrap());
        split(conn, 4).unwrap();
        assert_eq!(asked(conn), []);
        let favorites: i64 = conn
            .query_row("SELECT count(*) FROM game_groups WHERE favorite", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(favorites >= 2);
    }

    /// Confere as regras numa biblioteca de verdade: `ARCADIA_TITULOS` aponta para
    /// um arquivo com `lojas|ano|título` por linha.
    #[test]
    fn prints_the_groups_of_a_real_library() {
        let Ok(path) = std::env::var("ARCADIA_TITULOS") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let rows: Vec<Row> = text
            .lines()
            .map(|line| {
                let mut parts = line.splitn(3, '|');
                let (stores, year) = (parts.next().unwrap(), parts.next().unwrap());
                (stores, parts.next().unwrap(), year.parse().ok())
            })
            .collect();
        let (_dir, db) = library(&rows);
        let conn = db.lock();
        for (title, versions) in groups(&conn) {
            println!("{title}: {versions:?}");
        }
        for (a, b) in asked(&conn) {
            println!("? {} / {}", rows[a as usize - 1].1, rows[b as usize - 1].1);
        }
    }
}
