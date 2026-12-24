-- Um grupo reúne as versões do mesmo jogo e ocupa uma capa na biblioteca. Cada
-- linha de `games` continua sendo uma versão, com uma cópia por loja.
CREATE TABLE game_groups (
    id               INTEGER PRIMARY KEY,
    title            TEXT NOT NULL,
    title_normalized TEXT NOT NULL,
    pinned_game_id   INTEGER REFERENCES games (id) ON DELETE SET NULL,
    favorite         INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    hidden           INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
    created_at       TEXT NOT NULL DEFAULT (datetime('now'))
);

-- `grouping.rs` preenche o grupo, o tipo e a edição ao fim de cada sincronização.
ALTER TABLE games ADD COLUMN group_id INTEGER REFERENCES game_groups (id) ON DELETE SET NULL;
ALTER TABLE games ADD COLUMN kind TEXT NOT NULL DEFAULT 'main'
    CHECK (kind IN ('main', 'edition', 'remaster', 'test', 'extra'));
ALTER TABLE games ADD COLUMN edition TEXT;
CREATE INDEX games_group_id ON games (group_id);

INSERT INTO game_groups (id, title, title_normalized, favorite, hidden)
SELECT id, title, title_normalized, favorite, hidden FROM games;
-- Daqui em diante `games.hidden` oculta só a versão, e o favorito é do grupo.
UPDATE games SET group_id = id, hidden = 0;
ALTER TABLE games DROP COLUMN favorite;

-- O que a pessoa juntou ou separou, pelo id da loja: vale mais que as regras e
-- sobrevive a desconectar a conta. O par é guardado em ordem (a < b).
CREATE TABLE group_decisions (
    a        TEXT NOT NULL,
    b        TEXT NOT NULL,
    together INTEGER NOT NULL CHECK (together IN (0, 1)),
    PRIMARY KEY (a, b),
    CHECK (a < b)
) WITHOUT ROWID;
