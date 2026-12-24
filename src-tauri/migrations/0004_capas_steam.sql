-- Os endereços fixos da Steam não valem para os jogos novos. A próxima
-- sincronização preenche com os que a loja informa.
UPDATE games SET cover_url = NULL, banner_url = NULL, hero_url = NULL
 WHERE cover_url LIKE 'https://cdn.cloudflare.steamstatic.com/%';
