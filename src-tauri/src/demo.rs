//! `arcadia --exemplo`: abre com uma biblioteca fictícia, num banco separado e
//! refeito a cada vez. Serve para avaliar o visual sem conectar contas.

use rusqlite::Connection;

use crate::error::Result;
use crate::found::Found;
use crate::grouping;
use crate::library::{Store, normalize_title};
use crate::settings;

/// Ferramentas de desenvolvimento ficam fora da versão do usuário.
pub const DEV_TOOLS: bool = cfg!(any(feature = "dev", debug_assertions));

pub fn requested() -> bool {
    DEV_TOOLS && std::env::args_os().any(|arg| arg == "--exemplo")
}

struct Sample {
    steam_id: u32,
    title: &'static str,
    year: u32,
    stores: &'static [Store],
    installed: bool,
    /// Dias desde a última vez e horas jogadas.
    played: Option<(u32, u32)>,
}

const fn sample(
    steam_id: u32,
    title: &'static str,
    year: u32,
    stores: &'static [Store],
    installed: bool,
    played: Option<(u32, u32)>,
) -> Sample {
    Sample {
        steam_id,
        title,
        year,
        stores,
        installed,
        played,
    }
}

use Store::{Epic, Gog, Steam};

const SAMPLES: &[Sample] = &[
    sample(
        292030,
        "The Witcher 3: Wild Hunt",
        2015,
        &[Gog, Steam],
        true,
        Some((1, 84)),
    ),
    sample(1145360, "Hades", 2020, &[Steam, Epic], true, Some((3, 41))),
    sample(504230, "Celeste", 2018, &[Steam], true, Some((9, 12))),
    sample(
        413150,
        "Stardew Valley",
        2016,
        &[Steam, Gog],
        false,
        Some((26, 133)),
    ),
    sample(620, "Portal 2", 2011, &[Steam], false, Some((70, 19))),
    sample(
        367520,
        "Hollow Knight",
        2017,
        &[Gog],
        false,
        Some((140, 38)),
    ),
    sample(
        870780,
        "Control Ultimate Edition",
        2020,
        &[Epic, Gog],
        false,
        None,
    ),
    sample(553420, "TUNIC", 2022, &[Epic], false, None),
    sample(632470, "Disco Elysium", 2019, &[Gog], false, None),
    sample(753640, "Outer Wilds", 2019, &[Epic], false, None),
    sample(268910, "Cuphead", 2017, &[Steam], false, None),
    sample(1091500, "Cyberpunk 2077", 2020, &[Gog], false, None),
];

pub fn seed(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    for (index, store) in [Steam, Gog, Epic].into_iter().enumerate() {
        tx.execute(
            "INSERT INTO accounts (id, store, external_id) VALUES (?1, ?2, 'exemplo')",
            (index as i64 + 1, store.as_str()),
        )?;
    }
    for game in SAMPLES {
        let art = |file: &str| {
            let id = game.steam_id;
            format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{id}/{file}")
        };
        tx.execute(
            "INSERT INTO games
                 (id, title, title_normalized, release_year, cover_url, banner_url, hero_url)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (
                game.steam_id,
                game.title,
                normalize_title(game.title),
                game.year,
                art("library_600x900.jpg"),
                art("header.jpg"),
                art("library_hero.jpg"),
            ),
        )?;
        for (index, store) in game.stores.iter().enumerate() {
            tx.execute(
                "INSERT INTO copies (game_id, account_id, store, store_game_id, installed)
                 SELECT ?1, id, store, ?1, ?3 FROM accounts WHERE store = ?2",
                (game.steam_id, store.as_str(), game.installed && index == 0),
            )?;
        }
        if let Some((days, hours)) = game.played {
            tx.execute(
                "INSERT INTO play_sessions (copy_id, started_at, ended_at)
                 SELECT min(id), datetime('now', ?2), datetime('now', ?3)
                   FROM copies WHERE game_id = ?1",
                (
                    game.steam_id,
                    format!("-{} hours", days * 24 + hours),
                    format!("-{} hours", days * 24),
                ),
            )?;
        }
    }
    // Um download que parou, para ver o botão de conserto.
    tx.execute(
        "INSERT INTO downloads (copy_id, target_dir, action, state, progress, error, fix, done_bytes, total_bytes)
         SELECT id, 'C:\\Games\\Arcadia\\Epic', 'install', 'failed', 0.4, ?1, 'disk', 17179869184, 42949672960
           FROM copies WHERE store = 'epic' AND NOT installed LIMIT 1",
        [crate::error::Error::DiskFull.to_string()],
    )?;
    tx.execute(
        "INSERT INTO downloads (copy_id, target_dir, state, progress, done_bytes, total_bytes)
         SELECT id, 'C:\\Games\\Arcadia\\GOG', 'paused', 0.42, 3617587200, 8589934592
           FROM copies WHERE store = 'gog' AND NOT installed LIMIT 1",
        [],
    )?;
    for (id, title) in [
        ("378649", "The Witcher 3: Wild Hunt - Hearts of Stone"),
        ("378648", "The Witcher 3: Wild Hunt - Blood and Wine"),
    ] {
        tx.execute(
            "INSERT INTO dlcs (account_id, store_game_id, dlc_id, title)
             SELECT account_id, store_game_id, ?1, ?2 FROM copies
              WHERE game_id = 292030 AND store = 'steam'",
            (id, title),
        )?;
    }
    // Dois jogos que só a Família Steam tem.
    for (id, title, copies) in [
        (1174180, "Red Dead Redemption 2", 2),
        (275850, "No Man's Sky", 1),
    ] {
        tx.execute(
            "INSERT INTO games (id, title, title_normalized, release_year, cover_url, banner_url, hero_url)
             SELECT ?1, ?2, ?3, 2019, 'https://cdn.cloudflare.steamstatic.com/steam/apps/' || ?1 || '/library_600x900.jpg',
                    NULL, NULL",
            (id, title, normalize_title(title)),
        )?;
        tx.execute(
            "INSERT INTO copies (game_id, account_id, store, store_game_id, family_copies)
             VALUES (?1, 1, 'steam', ?1, ?2)",
            (id, copies),
        )?;
    }
    grouping::regroup(&tx)?;
    // Durações, conquistas, compras e sessões espalhadas, para as telas novas.
    tx.execute_batch(
        "UPDATE games SET beat_minutes = 300 + (id % 37) * 60;
         UPDATE copies SET download_bytes = 1073741824 * (1 + id % 9), disk_bytes = 1073741824 * (2 + id % 9 * 2),
                           sizes_at = datetime('now')
          WHERE NOT installed AND store <> 'steam';
         UPDATE copies SET disk_bytes = 1073741824000 WHERE game_id = 1091500;
         INSERT INTO notes (game_id, at, note) VALUES
             (292030, datetime('now', '-1 days'), 'Antes de falar com o Barão, em Velen.'),
             (292030, datetime('now', '-9 days'), 'Falta a caçada do grifo.');
         UPDATE copies SET installed_at = datetime('now') WHERE game_id = 504230 AND installed;
         INSERT INTO play_sessions (copy_id, started_at, ended_at)
             SELECT c.id, datetime('now', '-' || (n.d * 24 + 3) || ' hours'),
                    datetime('now', '-' || (n.d * 24 + 3) || ' hours', '+' || (20 + n.d * 7) || ' minutes')
               FROM (SELECT min(id) AS id FROM copies WHERE game_id = 1145360) c,
                    (SELECT 1 AS d UNION SELECT 2 UNION SELECT 5 UNION SELECT 8 UNION SELECT 13
                     UNION SELECT 34 UNION SELECT 40) n;
         INSERT INTO achievements (copy_id, key, name, description, hidden, unlocked, unlocked_at)
             SELECT c.id, n.k, n.name, n.text, n.hidden, n.done,
                    CASE WHEN n.done THEN datetime('now', '-' || n.k || ' days') END
               FROM (SELECT min(id) AS id FROM copies WHERE game_id = 1145360) c,
                    (SELECT 1 AS k, 'Primeira fuga' AS name, 'Saia pela primeira vez.' AS text,
                            0 AS hidden, 1 AS done
                     UNION SELECT 2, 'Colecionador', 'Junte todas as armas.', 0, 1
                     UNION SELECT 3, 'Segredo', 'Texto escondido.', 1, 0
                     UNION SELECT 4, 'Jardineiro', 'Plante tudo.', 0, 0) n;
         UPDATE copies SET achievements_at = datetime('now')
          WHERE id IN (SELECT copy_id FROM achievements);",
    )?;
    tx.commit()?;
    Ok(())
}

/// Jogos "achados no disco" para a faixa do exemplo. Nenhuma pasta existe.
pub fn found(conn: &Connection) -> Result<Vec<Found>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, g.title, c.store FROM copies c JOIN games g ON g.id = c.game_id
          WHERE NOT c.installed AND c.store_game_id IN ('553420', '632470', '753640')
          ORDER BY g.title",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let ignored = settings::ignored_found(conn)?;
    let mut list = Vec::new();
    for row in rows {
        let (copy_id, title, store) = row?;
        let Some(store) = Store::parse(&store) else {
            continue;
        };
        let path = format!("C:\\Games\\Arcadia\\{store}\\{title}");
        if !ignored.contains(&(copy_id, path.clone())) {
            list.push(Found {
                copy_id,
                title,
                store,
                path,
            });
        }
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::library::{GameFilter, list_games};

    #[test]
    fn seeds_playable_history() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        seed(&mut db.lock()).unwrap();
        let games = list_games(&db.lock(), &GameFilter::default(), 0, 100)
            .unwrap()
            .games;
        assert_eq!(games.len(), SAMPLES.len());
        assert_eq!(found(&db.lock()).unwrap().len(), 3);
        let witcher = games.iter().find(|g| g.version_id == 292030).unwrap();
        assert_eq!((witcher.played_minutes, witcher.copies.len()), (84 * 60, 2));
        assert!(witcher.last_played_at.is_some());
        let unplayed = games.iter().find(|g| g.version_id == 553420).unwrap();
        assert_eq!(
            (unplayed.played_minutes, &unplayed.last_played_at),
            (0, &None)
        );
    }
}
