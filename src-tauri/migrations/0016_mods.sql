-- O jogo da biblioteca que corresponde a cada jogo do Nexus Mods.
CREATE TABLE nexus_games (
    domain  TEXT PRIMARY KEY,
    game_id INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE
);

-- Mods baixados do Nexus. O arquivo fica em <pasta dos mods>/<domain>/<file>.
CREATE TABLE mod_downloads (
    id          INTEGER PRIMARY KEY,
    domain      TEXT NOT NULL,
    mod_id      INTEGER NOT NULL,
    file_id     INTEGER NOT NULL,
    game_name   TEXT,
    name        TEXT,
    label       TEXT,
    version     TEXT,
    file        TEXT,
    state       TEXT NOT NULL DEFAULT 'running' CHECK (state IN ('running', 'done', 'failed')),
    error       TEXT,
    done_bytes  INTEGER NOT NULL DEFAULT 0,
    total_bytes INTEGER,
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (domain, mod_id, file_id)
);
