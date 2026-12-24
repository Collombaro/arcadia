-- Histórico que veio da loja (hoje só a Steam informa). O tempo medido pela
-- Arcádia fica em `play_sessions`.
ALTER TABLE copies ADD COLUMN imported_minutes INTEGER NOT NULL DEFAULT 0;
ALTER TABLE copies ADD COLUMN last_played_at TEXT;
