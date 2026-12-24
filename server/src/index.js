// Servidor da Arcádia: guarda a chave do IGDB, que não pode ir dentro do app, e
// responde só às três perguntas que o app faz. Não repassa consultas livres.
// Também manda por e-mail os problemas relatados no app, sem mostrar o endereço.

import { DurableObject } from "cloudflare:workers";

const API = "https://api.igdb.com/v4";
const TOKEN_URL = "https://id.twitch.tv/oauth2/token";
const FIELDS = [
  "name",
  "first_release_date",
  "genres.name",
  "cover.image_id",
  "artworks.image_id",
  "screenshots.image_id",
  "version_parent",
  "parent_game",
  "game_type.type",
  "themes.name",
  "game_modes.name",
  "player_perspectives.name",
  "platforms",
  "total_rating_count",
  "external_games.uid",
  "external_games.external_game_source.name",
];

const DAY = 24 * 60 * 60 * 1000;
const KEEP = 30 * DAY;
/** O que o IGDB não conhece hoje pode aparecer logo. */
const KEEP_MISSING = 7 * DAY;

/** O IGDB aceita 4 pedidos por segundo e 8 abertos ao mesmo tempo. */
const GAP = 260;
const MAX_OPEN = 8;
/** Fila maior que isto: o app tenta de novo depois, em vez de estourar o tempo dele. */
const MAX_QUEUE = 15_000;
const UPSTREAM_TIMEOUT = 8_000;
const PAGE = 500;
const MAX_PAGES = 6;

const MAX_IDS = 500;
const MAX_TITLES = 10;
const MAX_BODY = 64 * 1024;
const PER_MINUTE = 60;

/** Como o IGDB chama cada loja, pelo começo do nome. */
const STORES = { steam: "steam", gog: "gog", epic: "epic", amazon: "amazon", itch: "itch" };

const MAIL_API = "https://api.resend.com/emails";
/** Sem domínio próprio, o Resend só entrega no e-mail do dono da conta. É o que basta. */
const MAIL_FROM = "Arcádia <onboarding@resend.dev>";
/** Começa o assunto de todo relato. O filtro do e-mail depende deste texto. */
const REPORT_TAG = "[Bug report Arcádia]";
/** Por dia. O plano gratuito do Resend manda 100 e-mails. */
const REPORTS = 80;
const REPORTS_EACH = 5;
const MAX_REPORT = 5_000;
const MAX_LOG = 20_000;

const isList = (value, max) => Array.isArray(value) && value.length > 0 && value.length <= max;

/** O que veio antes de mudar os campos não serve mais. */
const CACHE = "2:";

/**
 * Confere cada pergunta. `null` é um pedido inválido. A v2 trouxe temas, modos e
 * plataformas; a v1 responde igual, para os apps que já estão instalados.
 */
const QUESTIONS = {
  games: ({ store, ids }) =>
    Object.hasOwn(STORES, store) && isList(ids, MAX_IDS)
      ? ["games", store, [...new Set(ids)].filter((id) => typeof id === "string" && /^[^\s"\\;]{1,80}$/.test(id))]
      : null,
  search: ({ titles }) =>
    isList(titles, MAX_TITLES) && titles.every((title) => typeof title === "string")
      ? ["search", titles.map((title) => title.replace(/["\\;\p{Cc}]/gu, "").trim().slice(0, 200))]
      : null,
  times: ({ ids }) =>
    isList(ids, MAX_IDS) && ids.every((id) => Number.isSafeInteger(id) && id > 0)
      ? ["times", [...new Set(ids)]]
      : null,
  report: ({ text, contact = "", details = "", log = "" }) => {
    if (![text, contact, details, log].every((value) => typeof value === "string")) return null;
    if (contact.length > 200) return null;
    if (contact && !/^[^\s@<>,;"]{1,64}@[^\s@<>,;"]+\.[^\s@<>,;"]+$/.test(contact)) return null;
    const message = plain(text).trim();
    return message && message.length <= MAX_REPORT
      ? ["report", { text: message, contact, details: plain(details).slice(0, 500), log: plain(log).slice(0, MAX_LOG) }]
      : null;
  },
};

/** Só texto: sem caracteres de controle, a não ser quebra de linha e tabulação. */
function plain(text) {
  return text.replace(/\r\n?/g, "\n").replace(/[^\P{Cc}\n\t]/gu, "");
}

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    const kind = path.match(/^\/v[12]\/(\w+)$/)?.[1];
    if (!kind || !Object.hasOwn(QUESTIONS, kind)) return reply(404, { error: "not found" });
    if (request.method !== "POST") return reply(405, { error: "use POST" });
    if (Number(request.headers.get("content-length") ?? MAX_BODY + 1) > MAX_BODY) {
      return reply(413, { error: "too large" });
    }
    const input = await request.json().catch(() => null);
    const question = input && typeof input === "object" ? QUESTIONS[kind](input) : null;
    if (!question) return reply(400, { error: "invalid request" });

    // Um objeto só no mundo todo: é o que faz o limite do IGDB valer para todos juntos.
    const { status, body, wait } = await env.CATALOG.getByName("igdb").answer(visitor(request), question);
    return reply(status, body, wait);
  },
};

function reply(status, body, wait) {
  const headers = wait ? { "retry-after": String(wait) } : {};
  return Response.json(body, { status, headers });
}

/** Quem pede, para o limite por pessoa. Em IPv6, a rede da casa (/64). */
function visitor(request) {
  const ip = request.headers.get("cf-connecting-ip") ?? "";
  return ip.includes(":") ? ip.split(":").slice(0, 4).join(":") : ip;
}

class Busy extends Error {
  constructor(wait) {
    super("busy");
    this.wait = Math.max(1, Math.ceil(wait / 1000));
  }
}

/** O dia em UTC, contado desde 1970. */
const today = () => Math.floor(Date.now() / DAY);

async function fingerprint(text) {
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return new Uint8Array(hash).toHex();
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Só o que o app usa, para o cache não crescer à toa. */
function compact(game) {
  const image = (value) => value?.image_id && { image_id: value.image_id };
  const names = (list) => list?.map(({ name }) => ({ name }));
  const art = game.artworks?.[0] ?? game.screenshots?.[0];
  return {
    id: game.id,
    name: game.name,
    first_release_date: game.first_release_date,
    genres: names(game.genres),
    cover: image(game.cover),
    artworks: art && [image(art)],
    version_parent: game.version_parent,
    parent_game: game.parent_game,
    game_type: game.game_type && { type: game.game_type.type },
    themes: names(game.themes),
    game_modes: names(game.game_modes),
    player_perspectives: names(game.player_perspectives),
    platforms: game.platforms,
    total_rating_count: game.total_rating_count,
    // Só o número na Steam, que tem as melhores artes.
    external_games: game.external_games
      ?.filter((copy) => copy.external_game_source?.name?.toLowerCase() === STORES.steam)
      .map(({ uid }) => ({ uid, external_game_source: { name: "Steam" } })),
  };
}

export class Catalog extends DurableObject {
  /** Quando o próximo pedido ao IGDB pode sair. */
  #next = 0;
  #open = 0;
  #token;
  #loggingIn;
  /** Pedidos de cada visitante no minuto atual. Só na memória. */
  #visits = new Map();
  #minute = 0;

  constructor(ctx, env) {
    super(ctx, env);
    ctx.blockConcurrencyWhile(async () => {
      ctx.storage.sql.exec(
        `CREATE TABLE IF NOT EXISTS cache (
           key TEXT PRIMARY KEY, value TEXT NOT NULL, expires INTEGER NOT NULL
         ) WITHOUT ROWID`,
      );
      if ((await ctx.storage.getAlarm()) === null) await ctx.storage.setAlarm(Date.now() + DAY);
    });
  }

  /** Uma vez por dia, apaga o que venceu. */
  async alarm() {
    if (this.ctx.storage.kv.get("reports")?.day !== today()) this.ctx.storage.kv.delete("reports");
    this.ctx.storage.sql.exec("DELETE FROM cache WHERE expires <= ?", Date.now());
    await this.ctx.storage.setAlarm(Date.now() + DAY);
  }

  async answer(visitor, [kind, ...args]) {
    try {
      // Tem o próprio limite: quem está buscando jogos também pode relatar.
      if (kind === "report") return { status: 200, body: await this.#report(visitor, ...args) };
      this.#count(visitor);
      const ask = { games: this.#games, search: this.#search, times: this.#times }[kind];
      return { status: 200, body: await ask.apply(this, args) };
    } catch (e) {
      if (e instanceof Busy) return { status: 429, body: { error: "busy" }, wait: e.wait };
      console.error(kind, e.message);
      return { status: 502, body: { error: "unavailable" } };
    }
  }

  #count(visitor) {
    const now = Date.now();
    const minute = Math.floor(now / 60_000);
    if (minute !== this.#minute) {
      this.#minute = minute;
      this.#visits.clear();
    }
    const visits = (this.#visits.get(visitor) ?? 0) + 1;
    this.#visits.set(visitor, visits);
    if (visits > PER_MINUTE) throw new Busy((minute + 1) * 60_000 - now);
  }

  /** Manda o relato por e-mail, até o limite do dia. */
  async #report(visitor, { text, contact, details, log }) {
    if (!this.env.MAIL_KEY || !this.env.REPORT_TO) throw new Error("MAIL_KEY and REPORT_TO are not set");
    const person = await fingerprint(this.#reports().salt + visitor);
    this.#tally(person, 1);
    try {
      const response = await fetch(MAIL_API, {
        method: "POST",
        headers: {
          authorization: `Bearer ${this.env.MAIL_KEY}`,
          "content-type": "application/json",
          "user-agent": "arcadia",
        },
        body: JSON.stringify({
          from: MAIL_FROM,
          to: [this.env.REPORT_TO],
          subject: `${REPORT_TAG} ${text.replace(/\s+/g, " ").slice(0, 80)}`,
          text: [text, contact && `Contato: ${contact}`, details, log && `Registro de erros\n${log}`]
            .filter(Boolean)
            .join("\n\n"),
          ...(contact && { reply_to: contact }),
        }),
        signal: AbortSignal.timeout(UPSTREAM_TIMEOUT),
      });
      await response.body?.cancel();
      if (!response.ok) throw new Error(`Resend: ${response.status}`);
    } catch (e) {
      this.#tally(person, -1);
      throw e;
    }
    return {};
  }

  /** Os relatos de hoje. Quem mandou vira um código, que muda e some a cada dia. */
  #reports() {
    const saved = this.ctx.storage.kv.get("reports");
    if (saved?.day === today()) return saved;
    const fresh = { day: today(), salt: crypto.randomUUID(), total: 0, people: {} };
    this.ctx.storage.kv.put("reports", fresh);
    return fresh;
  }

  #tally(person, change) {
    const reports = this.#reports();
    const sent = reports.people[person] ?? 0;
    if (change > 0 && (reports.total >= REPORTS || sent >= REPORTS_EACH)) throw new Busy(DAY - (Date.now() % DAY));
    reports.total = Math.max(0, reports.total + change);
    reports.people[person] = Math.max(0, sent + change);
    this.ctx.storage.kv.put("reports", reports);
  }

  /** `{ id da loja: jogo }`, sem os que o IGDB não conhece. */
  async #games(store, ids) {
    return this.#cached(ids, (id) => `${CACHE}${store}:${id}`, async (missing, slot) => {
      const wanted = new Set(missing);
      const list = missing.map((id) => `"${id}"`).join(",");
      const fields = FIELDS.map((field) => `game.${field}`).join(",");
      const found = new Map();
      // O mesmo número existe em várias lojas, então a resposta pode passar de uma página.
      for (let offset = 0; offset < MAX_PAGES * PAGE; offset += PAGE) {
        const page = await this.#query(
          "external_games",
          `fields uid,external_game_source.name,${fields}; where uid = (${list}); sort id asc; limit ${PAGE}; offset ${offset};`,
          offset === 0 ? slot : undefined,
        );
        for (const { uid, game, external_game_source: source } of page) {
          if (game && wanted.has(uid) && source?.name?.toLowerCase().startsWith(STORES[store])) {
            found.set(uid, compact(game));
          }
        }
        if (page.length < PAGE) break;
      }
      return found;
    });
  }

  /** `{ id do IGDB: tempos em segundos }`. */
  async #times(ids) {
    return this.#cached(ids, (id) => `time:${id}`, async (missing, slot) => {
      const page = await this.#query(
        "game_time_to_beats",
        `fields game_id,hastily,normally,completely; where game_id = (${missing.join(",")}); limit ${PAGE};`,
        slot,
      );
      return new Map(
        page.map(({ game_id, hastily, normally, completely }) => [game_id, { hastily, normally, completely }]),
      );
    });
  }

  /** Uma lista de resultados por título, na mesma ordem. */
  async #search(titles) {
    const wanted = [...new Set(titles.filter(Boolean))];
    const key = (title) => `${CACHE}title:${title.toLowerCase()}`;
    const known = this.#read(wanted.map(key));
    const missing = wanted.filter((title) => !known.has(key(title)));
    const slots = missing.length ? await this.#reserve(missing.length) : [];
    const fields = FIELDS.join(",");
    await Promise.all(
      missing.map(async (title, n) => {
        const found = await this.#query("games", `search "${title}"; fields ${fields}; limit 20;`, slots[n]);
        const games = found.map(compact);
        this.#write([[key(title), games]], games.length ? KEEP : KEEP_MISSING);
        known.set(key(title), games);
      }),
    );
    return titles.map((title) => known.get(key(title)) ?? []);
  }

  async #cached(ids, key, fetchMissing) {
    const known = this.#read(ids.map(key));
    const missing = ids.filter((id) => !known.has(key(id)));
    if (missing.length) {
      const [slot] = await this.#reserve(1);
      const found = await fetchMissing(missing, slot);
      const [hits, misses] = [[], []];
      for (const id of missing) {
        const value = found.get(id) ?? null;
        (value ? hits : misses).push([key(id), value]);
        known.set(key(id), value);
      }
      this.#write(hits, KEEP);
      this.#write(misses, KEEP_MISSING);
    }
    return Object.fromEntries(ids.map((id) => [id, known.get(key(id))]).filter(([, value]) => value));
  }

  #read(keys) {
    const rows = this.ctx.storage.sql.exec(
      "SELECT key, value FROM cache WHERE key IN (SELECT value FROM json_each(?)) AND expires > ?",
      JSON.stringify(keys),
      Date.now(),
    );
    return new Map(rows.toArray().map(({ key, value }) => [key, JSON.parse(value)]));
  }

  #write(entries, keep) {
    const expires = Date.now() + keep;
    try {
      this.ctx.storage.transactionSync(() => {
        for (const [key, value] of entries) {
          this.ctx.storage.sql.exec(
            "INSERT OR REPLACE INTO cache (key, value, expires) VALUES (?, ?, ?)",
            key,
            JSON.stringify(value),
            expires,
          );
        }
      });
    } catch (e) {
      // Acabou a cota de escrita do dia: a resposta vale, só não fica guardada.
      console.error("cache", e.message);
    }
  }

  /** Marca a hora de saída de cada pedido, ou recusa todos se a fila está longa. */
  async #reserve(requests) {
    // Antes, para a espera do login não juntar pedidos que já tinham hora.
    await this.#login();
    const wait = this.#next - Date.now() + requests * GAP;
    if (wait > MAX_QUEUE) throw new Busy(wait);
    return Array.from({ length: requests }, () => this.#slot());
  }

  #slot() {
    const start = Math.max(Date.now(), this.#next);
    this.#next = start + GAP;
    return start;
  }

  async #query(endpoint, body, slot = this.#slot()) {
    for (let attempt = 0; ; attempt++, slot = this.#slot()) {
      const token = await this.#login();
      const response = await this.#paced(slot, () =>
        fetch(`${API}/${endpoint}`, {
          method: "POST",
          headers: { "client-id": this.env.TWITCH_CLIENT_ID, authorization: `Bearer ${token}` },
          body,
          signal: AbortSignal.timeout(UPSTREAM_TIMEOUT),
        }),
      );
      if (response.ok) return response.json();
      await response.body?.cancel();
      if (attempt > 0) throw new Error(`IGDB ${endpoint}: ${response.status}`);
      if (response.status === 401) this.#forget(token);
      else if (response.status === 429) this.#next = Math.max(this.#next, Date.now() + 1000);
      else throw new Error(`IGDB ${endpoint}: ${response.status}`);
    }
  }

  async #paced(slot, send) {
    await sleep(slot - Date.now());
    while (this.#open >= MAX_OPEN) await sleep(50);
    this.#open++;
    try {
      return await send();
    } finally {
      this.#open--;
    }
  }

  /** O token vale uns dois meses. Quem chega junto espera o mesmo pedido. */
  async #login() {
    this.#token ??= await this.ctx.storage.get("token");
    if (this.#token?.expires > Date.now()) return this.#token.value;
    this.#loggingIn ??= this.#newToken().finally(() => (this.#loggingIn = undefined));
    this.#token = await this.#loggingIn;
    return this.#token.value;
  }

  async #newToken() {
    const response = await fetch(TOKEN_URL, {
      method: "POST",
      body: new URLSearchParams({
        client_id: this.env.TWITCH_CLIENT_ID,
        client_secret: this.env.TWITCH_CLIENT_SECRET,
        grant_type: "client_credentials",
      }),
      signal: AbortSignal.timeout(UPSTREAM_TIMEOUT),
    });
    if (!response.ok) {
      await response.body?.cancel();
      throw new Error(`Twitch: ${response.status}`);
    }
    const { access_token, expires_in } = await response.json();
    const token = { value: access_token, expires: Date.now() + Math.max(60_000, expires_in * 1000 - DAY) };
    await this.ctx.storage.put("token", token);
    return token;
  }

  /** O IGDB recusou o token. Outro pedido pode já ter pegado um novo. */
  #forget(value) {
    if (this.#token?.value === value) this.#token = { value, expires: 0 };
  }
}
