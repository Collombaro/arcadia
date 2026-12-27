-- Coleções trazidas de outro programa. Presas à versão do jogo, que não muda quando os
-- grupos são refeitos.
CREATE TABLE collections (
    game_id INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    name    TEXT NOT NULL,
    PRIMARY KEY (game_id, name)
) WITHOUT ROWID;

-- O total que outro programa contava para a cópia, e quando foi trazido. Vale o maior
-- entre ele, somado ao que se jogou depois, e o que a loja e a Arcádia contam. A
-- sincronização não mexe nestas colunas.
ALTER TABLE copies ADD COLUMN outside_minutes INTEGER NOT NULL DEFAULT 0;
ALTER TABLE copies ADD COLUMN outside_at TEXT;
