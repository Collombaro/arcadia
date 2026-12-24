-- Arte larga: `banner_url` nas fileiras, `hero_url` no destaque.
ALTER TABLE games ADD COLUMN banner_url TEXT;
ALTER TABLE games ADD COLUMN hero_url TEXT;
