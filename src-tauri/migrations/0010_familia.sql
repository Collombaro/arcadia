-- Família Steam: quantas cópias outros membros têm. 0 é uma cópia da própria pessoa.
ALTER TABLE copies ADD COLUMN family_copies INTEGER NOT NULL DEFAULT 0;
