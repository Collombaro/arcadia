-- itch.io e jogos avulsos. O SQLite não altera um CHECK: as duas tabelas são
-- refeitas, com as chaves estrangeiras desligadas por `db::migrate`.
CREATE TABLE accounts_new (
    id           INTEGER PRIMARY KEY,
    store        TEXT NOT NULL
                 CHECK (store IN ('steam', 'gog', 'epic', 'amazon', 'itch', 'manual')),
    external_id  TEXT NOT NULL,
    username     TEXT,
    last_sync_at TEXT,
    created_at   TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (store, external_id)
);
INSERT INTO accounts_new
    SELECT id, store, external_id, username, last_sync_at, created_at FROM accounts;
DROP TABLE accounts;
ALTER TABLE accounts_new RENAME TO accounts;

CREATE TABLE copies_new (
    id               INTEGER PRIMARY KEY,
    game_id          INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    account_id       INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    store            TEXT NOT NULL
                     CHECK (store IN ('steam', 'gog', 'epic', 'amazon', 'itch', 'manual')),
    store_game_id    TEXT NOT NULL,
    installed        INTEGER NOT NULL DEFAULT 0 CHECK (installed IN (0, 1)),
    install_path     TEXT,
    version          TEXT,
    size_bytes       INTEGER,
    created_at       TEXT NOT NULL DEFAULT (datetime('now')),
    imported_minutes INTEGER NOT NULL DEFAULT 0,
    last_played_at   TEXT,
    achievements_at  TEXT,
    UNIQUE (account_id, store_game_id)
);
INSERT INTO copies_new
    SELECT id, game_id, account_id, store, store_game_id, installed, install_path, version,
           size_bytes, created_at, imported_minutes, last_played_at, achievements_at
      FROM copies;
DROP TABLE copies;
ALTER TABLE copies_new RENAME TO copies;
CREATE INDEX copies_game_id ON copies (game_id);
CREATE INDEX copies_store ON copies (store);
