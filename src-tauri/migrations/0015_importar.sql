-- Coleções trazidas de outro programa. Presas à versão do jogo, que não muda quando os
-- grupos são refeitos.
CREATE TABLE collections (
    game_id INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    name    TEXT NOT NULL,
    PRIMARY KEY (game_id, name)
) WITHOUT ROWID;

-- Horas que outro programa contou e nem a loja nem a Arcádia têm. A sincronização
-- não mexe nesta coluna.
ALTER TABLE copies ADD COLUMN outside_minutes INTEGER NOT NULL DEFAULT 0;
