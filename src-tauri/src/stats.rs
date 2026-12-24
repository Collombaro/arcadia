//! Estatísticas e retrospectiva da semana, do mês e do ano, pelas sessões que a
//! própria Arcádia mediu. As horas que a Steam informa não têm data e ficam fora.

use rusqlite::{Connection, OptionalExtension, named_params};
use serde::{Deserialize, Serialize};

use crate::error::Result;

const TOP: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    Week,
    Month,
    Year,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Played {
    pub group_id: i64,
    pub title: String,
    pub cover_url: Option<String>,
    pub minutes: i64,
    pub sessions: i64,
    /// A primeira sessão deste jogo foi neste período.
    pub new: bool,
}

#[derive(Debug, Serialize)]
pub struct Longest {
    pub title: String,
    pub minutes: i64,
    pub day: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recap {
    /// Primeiro e último dia, AAAA-MM-DD, no fuso do computador.
    pub from: String,
    pub to: String,
    pub minutes: i64,
    /// O mesmo período logo antes, para comparar.
    pub previous_minutes: i64,
    pub sessions: i64,
    pub days_played: i64,
    pub games_played: usize,
    pub new_games: usize,
    pub achievements: i64,
    pub longest: Option<Longest>,
    pub top: Vec<Played>,
    /// Minutos que as lojas informam de todos os tempos, sem data. Não entram na conta.
    pub store_minutes: i64,
    /// Minutos por loja, da mais usada para a menos.
    pub stores: Vec<(String, i64)>,
    /// Minutos por dia (semana e mês) ou por mês (ano), incluindo os vazios.
    pub buckets: Vec<(String, i64)>,
    /// Dia da primeira sessão medida: antes dela não há o que mostrar.
    pub first_day: Option<String>,
}

/// Sessões com o dia local em que começaram. Uma que passa da meia-noite conta no
/// dia em que a pessoa sentou para jogar.
const SESSIONS: &str = "
    SELECT p.id, date(p.started_at, 'localtime') AS day, c.store, g.group_id,
           max(0, unixepoch(p.ended_at) - unixepoch(p.started_at)) AS seconds
      FROM play_sessions p
      JOIN copies c ON c.id = p.copy_id
      JOIN games g ON g.id = c.game_id
     WHERE p.ended_at IS NOT NULL AND g.group_id IS NOT NULL";

/// Primeiro dia do período e o primeiro dia depois dele. `back` volta períodos.
fn bounds(conn: &Connection, period: Period, back: u32, today: &str) -> Result<(String, String)> {
    let (start, step, unit) = match period {
        // A semana começa na segunda.
        Period::Week => ("date(?1, '-6 days', 'weekday 1'", 7, "days"),
        Period::Month => ("date(?1, 'start of month'", 1, "months"),
        Period::Year => ("date(?1, 'start of year'", 1, "years"),
    };
    let from = i64::from(back) * -step;
    let sql = format!(
        "SELECT {start}, '{from} {unit}'), {start}, '{} {unit}')",
        from + step
    );
    Ok(conn.query_row(&sql, [today], |row| Ok((row.get(0)?, row.get(1)?)))?)
}

fn total(conn: &Connection, from: &str, until: &str) -> Result<i64> {
    let sql = format!(
        "SELECT coalesce(sum(seconds), 0) / 60 FROM ({SESSIONS}) WHERE day >= ?1 AND day < ?2"
    );
    Ok(conn.query_row(&sql, [from, until], |row| row.get(0))?)
}

pub fn recap(conn: &Connection, period: Period, back: u32) -> Result<Recap> {
    let today: String = conn.query_row("SELECT date('now', 'localtime')", [], |row| row.get(0))?;
    recap_on(conn, period, back, &today)
}

fn recap_on(conn: &Connection, period: Period, back: u32, today: &str) -> Result<Recap> {
    let (from, until) = bounds(conn, period, back, today)?;
    let (before, _) = bounds(conn, period, back + 1, today)?;
    let range = named_params! { ":from": from, ":until": until };

    let (sessions, days_played) = conn.query_row(
        &format!(
            "SELECT count(*), count(DISTINCT day) FROM ({SESSIONS})
              WHERE day >= :from AND day < :until"
        ),
        range,
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut stmt = conn.prepare(&format!(
        "WITH s AS ({SESSIONS})
         SELECT s.group_id, gr.title,
                (SELECT coalesce(g.custom_cover, g.tall_art, g.cover_url) FROM games g
                  WHERE g.group_id = s.group_id
                    AND coalesce(g.custom_cover, g.tall_art, g.cover_url) IS NOT NULL
                  ORDER BY g.id IS gr.pinned_game_id DESC, g.kind = 'main' DESC, g.id LIMIT 1),
                sum(s.seconds) / 60 AS minutes, count(*),
                (SELECT min(day) FROM s first WHERE first.group_id = s.group_id) >= :from
           FROM s JOIN game_groups gr ON gr.id = s.group_id
          WHERE s.day >= :from AND s.day < :until
          GROUP BY s.group_id ORDER BY sum(s.seconds) DESC, gr.title_normalized"
    ))?;
    let mut top: Vec<Played> = stmt
        .query_map(range, |row| {
            Ok(Played {
                group_id: row.get(0)?,
                title: row.get(1)?,
                cover_url: row.get(2)?,
                minutes: row.get(3)?,
                sessions: row.get(4)?,
                new: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let games_played = top.len();
    let new_games = top.iter().filter(|game| game.new).count();
    top.truncate(TOP);

    let longest = conn
        .query_row(
            &format!(
                "SELECT gr.title, s.seconds / 60, s.day FROM ({SESSIONS}) s
                   JOIN game_groups gr ON gr.id = s.group_id
                  WHERE s.day >= :from AND s.day < :until AND s.seconds >= 60
                  ORDER BY s.seconds DESC, s.id LIMIT 1"
            ),
            range,
            |row| {
                Ok(Longest {
                    title: row.get(0)?,
                    minutes: row.get(1)?,
                    day: row.get(2)?,
                })
            },
        )
        .optional()?;
    let stores = conn
        .prepare(&format!(
            "SELECT store, sum(seconds) / 60 FROM ({SESSIONS})
              WHERE day >= :from AND day < :until
              GROUP BY store ORDER BY sum(seconds) DESC"
        ))?
        .query_map(range, |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // O ano vai em 12 meses; a semana e o mês, dia a dia.
    let (step, length) = match period {
        Period::Year => ("+1 month", 7),
        Period::Week | Period::Month => ("+1 day", 10),
    };
    let buckets = conn
        .prepare(&format!(
            "WITH RECURSIVE marks (at) AS (
                 SELECT :from UNION ALL
                 SELECT date(at, '{step}') FROM marks WHERE date(at, '{step}') < :until),
                  s AS ({SESSIONS})
             SELECT substr(at, 1, {length}),
                    (SELECT coalesce(sum(seconds), 0) / 60 FROM s
                      WHERE substr(day, 1, {length}) = substr(at, 1, {length}))
               FROM marks ORDER BY at"
        ))?
        .query_map(named_params! { ":from": from, ":until": until }, |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let achievements = conn.query_row(
        "SELECT count(*) FROM achievements
          WHERE date(unlocked_at, 'localtime') >= :from
            AND date(unlocked_at, 'localtime') < :until",
        range,
        |row| row.get(0),
    )?;
    Ok(Recap {
        minutes: total(conn, &from, &until)?,
        previous_minutes: total(conn, &before, &from)?,
        store_minutes: conn.query_row(
            "SELECT coalesce(sum(imported_minutes), 0) FROM copies",
            [],
            |row| row.get(0),
        )?,
        to: conn.query_row("SELECT date(?1, '-1 day')", [&until], |row| row.get(0))?,
        first_day: conn.query_row(&format!("SELECT min(day) FROM ({SESSIONS})"), [], |row| {
            row.get(0)
        })?,
        from,
        sessions,
        days_played,
        games_played,
        new_games,
        achievements,
        longest,
        top,
        stores,
        buckets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::grouping;

    #[test]
    fn finds_the_start_of_each_period() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = db.lock();
        let at = |period, back, today| {
            let (from, until) = bounds(&conn, period, back, today).unwrap();
            format!("{from} {until}")
        };
        // 21/12/2026 é segunda; domingo ainda é a semana anterior.
        assert_eq!(at(Period::Week, 0, "2026-12-21"), "2026-12-21 2026-12-28");
        assert_eq!(at(Period::Week, 0, "2026-12-20"), "2026-12-14 2026-12-21");
        assert_eq!(at(Period::Week, 1, "2026-12-22"), "2026-12-14 2026-12-21");
        assert_eq!(at(Period::Month, 1, "2026-03-31"), "2026-02-01 2026-03-01");
        assert_eq!(at(Period::Year, 0, "2026-12-22"), "2026-01-01 2027-01-01");
    }

    #[test]
    fn sums_the_period_and_compares_with_the_previous() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let conn = db.lock();
        conn.execute_batch(
            "INSERT INTO accounts (id, store, external_id) VALUES (1,'steam','a'),(2,'gog','b');
             INSERT INTO games (id, title, title_normalized) VALUES (1,'Hades','hades'),(2,'Celeste','celeste');
             INSERT INTO copies (id, game_id, account_id, store, store_game_id) VALUES
                 (1,1,1,'steam','1'),(2,1,2,'gog','2'),(3,2,1,'steam','3');
             INSERT INTO play_sessions (copy_id, started_at, ended_at) VALUES
                 (1,'2026-11-10 12:00:00','2026-11-10 13:00:00'),
                 (1,'2026-12-02 12:00:00','2026-12-02 14:00:00'),
                 (2,'2026-12-02 15:00:00','2026-12-02 15:30:00'),
                 (3,'2026-12-05 12:00:00','2026-12-05 13:00:00'),
                 (3,'2026-12-06 12:00:00',NULL);
             INSERT INTO achievements (copy_id, key, name, unlocked, unlocked_at)
                 VALUES (1,'x','X',1,'2026-12-02 12:30:00'),(1,'y','Y',0,NULL);",
        )
        .unwrap();
        grouping::regroup(&conn).unwrap();
        let month = recap_on(&conn, Period::Month, 0, "2026-12-22").unwrap();
        assert_eq!((month.minutes, month.previous_minutes), (210, 60));
        assert_eq!((month.sessions, month.days_played), (3, 2));
        assert_eq!((month.games_played, month.new_games), (2, 1));
        assert_eq!(
            (month.top[0].title.as_str(), month.top[0].minutes),
            ("Hades", 150)
        );
        assert!(!month.top[0].new && month.top[1].new);
        assert_eq!(month.stores[0], ("steam".into(), 180));
        assert_eq!(month.buckets.len(), 31);
        assert_eq!(month.buckets[1], ("2026-12-02".into(), 150));
        assert_eq!(month.longest.unwrap().minutes, 120);
        assert_eq!(month.achievements, 1);
        assert_eq!(month.to, "2026-12-31");
        assert_eq!(month.first_day.as_deref(), Some("2026-11-10"));

        let year = recap_on(&conn, Period::Year, 0, "2026-12-22").unwrap();
        assert_eq!(year.buckets.len(), 12);
        assert_eq!(year.buckets[10], ("2026-11".into(), 60));
        let empty = recap_on(&conn, Period::Week, 0, "2026-12-22").unwrap();
        assert_eq!((empty.minutes, empty.buckets.len()), (0, 7));
        assert!(empty.longest.is_none());
    }
}
