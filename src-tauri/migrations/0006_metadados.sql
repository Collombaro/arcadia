-- Capa escolhida à mão: vale mais que a da loja e a sincronização não mexe nela.
ALTER TABLE games ADD COLUMN custom_cover TEXT;
-- Um remake nunca se junta sozinho ao original de mesmo nome. A chave do jogo no
-- IGDB (a da edição original, quando existe) fica em `games.igdb_id`.
ALTER TABLE games ADD COLUMN igdb_remake INTEGER NOT NULL DEFAULT 0;

-- DLCs que a conta tem, pelo jogo base na mesma loja.
CREATE TABLE dlcs (
    account_id    INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    store_game_id TEXT NOT NULL,
    dlc_id        TEXT NOT NULL,
    title         TEXT NOT NULL,
    PRIMARY KEY (account_id, dlc_id)
) WITHOUT ROWID;
