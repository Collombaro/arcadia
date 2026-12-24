-- Quando a pasta do jogo já existia antes do download, um cancelado só apaga o que é
-- mais novo que este momento (milissegundos desde 1970).
ALTER TABLE downloads ADD COLUMN reused_at INTEGER;
