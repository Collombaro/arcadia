-- Contas conectadas. A v1 usa uma por loja, mas o esquema aceita várias.
CREATE TABLE accounts (
    id           INTEGER PRIMARY KEY,
    store        TEXT NOT NULL CHECK (store IN ('steam', 'gog', 'epic', 'amazon')),
    external_id  TEXT NOT NULL,
    username     TEXT,
    last_sync_at TEXT,
    created_at   TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (store, external_id)
);

-- Um registro por jogo, independente da loja.
CREATE TABLE games (
    id               INTEGER PRIMARY KEY,
    title            TEXT NOT NULL,
    title_normalized TEXT NOT NULL,
    igdb_id          INTEGER,
    release_year     INTEGER,
    genres           TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(genres)),
    description      TEXT,
    cover_url        TEXT,
    favorite         INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    hidden           INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
    created_at       TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at       TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX games_title_normalized ON games (title_normalized);
CREATE INDEX games_igdb_id ON games (igdb_id) WHERE igdb_id IS NOT NULL;

-- Uma linha por cópia. Duas cópias com o mesmo game_id são um duplicado.
CREATE TABLE copies (
    id            INTEGER PRIMARY KEY,
    game_id       INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    account_id    INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    store         TEXT NOT NULL CHECK (store IN ('steam', 'gog', 'epic', 'amazon')),
    store_game_id TEXT NOT NULL,
    installed     INTEGER NOT NULL DEFAULT 0 CHECK (installed IN (0, 1)),
    install_path  TEXT,
    version       TEXT,
    size_bytes    INTEGER,
    created_at    TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (account_id, store_game_id)
);
CREATE INDEX copies_game_id ON copies (game_id);
CREATE INDEX copies_store ON copies (store);

CREATE TABLE play_sessions (
    id         INTEGER PRIMARY KEY,
    copy_id    INTEGER NOT NULL REFERENCES copies (id) ON DELETE CASCADE,
    started_at TEXT NOT NULL,
    ended_at   TEXT
);
CREATE INDEX play_sessions_copy_id ON play_sessions (copy_id, started_at);

CREATE TABLE downloads (
    id         INTEGER PRIMARY KEY,
    copy_id    INTEGER NOT NULL REFERENCES copies (id) ON DELETE CASCADE,
    state      TEXT NOT NULL DEFAULT 'queued'
               CHECK (state IN ('queued', 'running', 'paused', 'done', 'failed', 'cancelled')),
    progress   REAL NOT NULL DEFAULT 0 CHECK (progress BETWEEN 0 AND 1),
    target_dir TEXT NOT NULL,
    error      TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX downloads_copy_id ON downloads (copy_id);

CREATE TABLE metadata_cache (
    source     TEXT NOT NULL,
    key        TEXT NOT NULL,
    response   TEXT NOT NULL,
    fetched_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (source, key)
) WITHOUT ROWID;

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

-- Busca por título. O conteúdo fica em `games`; os gatilhos mantêm o índice em dia.
CREATE VIRTUAL TABLE games_fts USING fts5 (
    title,
    title_normalized,
    content = 'games',
    content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
);
CREATE TRIGGER games_fts_insert AFTER INSERT ON games BEGIN
    INSERT INTO games_fts (rowid, title, title_normalized)
    VALUES (new.id, new.title, new.title_normalized);
END;
CREATE TRIGGER games_fts_delete AFTER DELETE ON games BEGIN
    INSERT INTO games_fts (games_fts, rowid, title, title_normalized)
    VALUES ('delete', old.id, old.title, old.title_normalized);
END;
CREATE TRIGGER games_fts_update AFTER UPDATE OF title, title_normalized ON games BEGIN
    INSERT INTO games_fts (games_fts, rowid, title, title_normalized)
    VALUES ('delete', old.id, old.title, old.title_normalized);
    INSERT INTO games_fts (rowid, title, title_normalized)
    VALUES (new.id, new.title, new.title_normalized);
END;
