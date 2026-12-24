-- A busca por nome podia ficar com um jogo antigo de mesmo nome, e os gêneros não
-- traziam temas nem modos. Tudo o que veio do IGDB é perguntado de novo.
DELETE FROM metadata_cache WHERE source = 'igdb';
UPDATE games SET igdb_id = NULL, igdb_remake = 0, genres = '[]', beat_minutes = NULL;
UPDATE games SET cover_url = NULL WHERE cover_url LIKE 'https://images.igdb.com/%';
UPDATE games SET banner_url = NULL WHERE banner_url LIKE 'https://images.igdb.com/%';
UPDATE games SET hero_url = NULL WHERE hero_url LIKE 'https://images.igdb.com/%';
-- A Epic e os jogos avulsos não informam o ano: ali ele só podia vir do IGDB.
UPDATE games SET release_year = NULL
 WHERE NOT EXISTS (SELECT 1 FROM copies c
                    WHERE c.game_id = games.id AND c.store NOT IN ('epic', 'manual'));

-- A Steam recusava o login do app nas conquistas, e isso ficou guardado como
-- "nenhuma conquista".
UPDATE copies SET achievements_at = NULL
 WHERE store = 'steam'
   AND NOT EXISTS (SELECT 1 FROM achievements a WHERE a.copy_id = copies.id);

-- A Epic, a GOG e a Amazon mandam uma imagem só, que aparecia cortada em cada lugar.
-- Estas são as artes feitas para cada formato, da página do mesmo jogo na Steam ou
-- do IGDB, e valem mais que as da loja.
ALTER TABLE games ADD COLUMN tall_art TEXT;
ALTER TABLE games ADD COLUMN banner_art TEXT;
ALTER TABLE games ADD COLUMN wide_art TEXT;
ALTER TABLE games ADD COLUMN art_checked INTEGER NOT NULL DEFAULT 0 CHECK (art_checked IN (0, 1));

-- Quando o jogo foi instalado, para destacar o que acabou de chegar. O que já estava
-- no PC na primeira sincronização não conta.
ALTER TABLE copies ADD COLUMN installed_at TEXT;
UPDATE copies SET installed_at = (
    SELECT max(d.created_at) FROM downloads d
     WHERE d.copy_id = copies.id AND d.action = 'install' AND d.state = 'done')
 WHERE installed;
CREATE TRIGGER copies_installed AFTER UPDATE OF installed ON copies
WHEN NEW.installed <> OLD.installed
BEGIN
    UPDATE copies SET installed_at = iif(NEW.installed, datetime('now'), NULL) WHERE id = NEW.id;
END;
