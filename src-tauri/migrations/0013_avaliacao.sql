-- As notas do "Onde parei?" ficavam presas à sessão. Agora a pessoa escreve, corrige e
-- apaga quando quiser.
CREATE TABLE notes (
    id      INTEGER PRIMARY KEY,
    game_id INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    at      TEXT NOT NULL DEFAULT (datetime('now')),
    note    TEXT NOT NULL
);
CREATE INDEX notes_game ON notes (game_id);
INSERT INTO notes (game_id, at, note)
SELECT c.game_id, p.started_at, p.note
  FROM play_sessions p JOIN copies c ON c.id = p.copy_id
 WHERE p.note IS NOT NULL;
UPDATE play_sessions SET note = NULL;

-- Quanto já veio, quanto é ao todo e a pasta que o download criou, para apagar o que
-- sobrar de um cancelado. O que foi cancelado não fica mais na lista.
ALTER TABLE downloads ADD COLUMN done_bytes INTEGER;
ALTER TABLE downloads ADD COLUMN total_bytes INTEGER;
ALTER TABLE downloads ADD COLUMN created_dir TEXT;
DELETE FROM downloads WHERE state = 'cancelled';

-- O tamanho que a loja informa antes de instalar.
ALTER TABLE copies ADD COLUMN download_bytes INTEGER;
ALTER TABLE copies ADD COLUMN disk_bytes INTEGER;
ALTER TABLE copies ADD COLUMN sizes_at TEXT;
