-- Comandos que a pessoa quer rodar antes e depois de um jogo.
ALTER TABLE game_groups ADD COLUMN before_command TEXT;
ALTER TABLE game_groups ADD COLUMN after_command TEXT;

-- Conquistas por cópia, como a loja informou na última consulta.
CREATE TABLE achievements (
    copy_id     INTEGER NOT NULL REFERENCES copies (id) ON DELETE CASCADE,
    key         TEXT NOT NULL,
    name        TEXT NOT NULL,
    description TEXT,
    icon_url    TEXT,
    -- Texto escondido até a pessoa conseguir, para não estragar a surpresa.
    hidden      INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
    unlocked    INTEGER NOT NULL DEFAULT 0 CHECK (unlocked IN (0, 1)),
    unlocked_at TEXT,
    PRIMARY KEY (copy_id, key)
) WITHOUT ROWID;
CREATE INDEX achievements_unlocked_at ON achievements (unlocked_at) WHERE unlocked_at IS NOT NULL;
ALTER TABLE copies ADD COLUMN achievements_at TEXT;
