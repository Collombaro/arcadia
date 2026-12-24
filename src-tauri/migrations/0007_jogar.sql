-- Jogos que a própria Arcádia instalou. As lojas não os listam como instalados.
CREATE TABLE installs (
    store         TEXT NOT NULL,
    store_game_id TEXT NOT NULL,
    path          TEXT NOT NULL,
    PRIMARY KEY (store, store_game_id)
) WITHOUT ROWID;

-- "Onde parei?": a nota e o print da última sessão.
ALTER TABLE play_sessions ADD COLUMN note TEXT;
ALTER TABLE play_sessions ADD COLUMN shot TEXT;
ALTER TABLE game_groups ADD COLUMN no_note INTEGER NOT NULL DEFAULT 0;

-- O que sumiu da loja entre uma sincronização e outra.
CREATE TABLE removed (
    id         INTEGER PRIMARY KEY,
    store      TEXT NOT NULL,
    title      TEXT NOT NULL,
    removed_at TEXT NOT NULL DEFAULT (datetime('now')),
    seen       INTEGER NOT NULL DEFAULT 0
);

-- Chaves de bundles e do Prime. O código em si fica no cofre do sistema.
CREATE TABLE game_keys (
    id       INTEGER PRIMARY KEY,
    title    TEXT NOT NULL,
    store    TEXT NOT NULL,
    origin   TEXT NOT NULL DEFAULT '',
    expires  TEXT,
    redeemed INTEGER NOT NULL DEFAULT 0
);

-- A fila de downloads também atualiza e verifica.
ALTER TABLE downloads ADD COLUMN action TEXT NOT NULL DEFAULT 'install'
    CHECK (action IN ('install', 'update', 'verify'));

CREATE TABLE purchases (
    id     INTEGER PRIMARY KEY,
    title  TEXT NOT NULL,
    store  TEXT NOT NULL,
    cents  INTEGER NOT NULL CHECK (cents >= 0),
    bought TEXT
);

-- Minutos para terminar, pelo IGDB. 0 é "ele não sabe".
ALTER TABLE games ADD COLUMN beat_minutes INTEGER;

-- A cópia que o comparador recomenda, usada quando nenhuma foi jogada.
ALTER TABLE game_groups ADD COLUMN recommended_copy_id INTEGER;

-- Se levar o save de uma loja para outra funcionou, pela resposta da pessoa.
CREATE TABLE bridge_tests (
    title      TEXT NOT NULL,
    from_store TEXT NOT NULL,
    to_store   TEXT NOT NULL,
    works      INTEGER NOT NULL,
    PRIMARY KEY (title, from_store, to_store)
) WITHOUT ROWID;
