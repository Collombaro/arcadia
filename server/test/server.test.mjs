// Roda o servidor de verdade (workerd, via Miniflare) contra um IGDB simulado.

import assert from "node:assert/strict";
import { after, beforeEach, test } from "node:test";
import { fileURLToPath } from "node:url";
import { Miniflare, Response, convertV4MiniflareOptions } from "miniflare";

let calls = [];
let answer;
let server;

const SECRET = "segredo-de-teste";
const MAIL = { MAIL_KEY: "chave-do-email", REPORT_TO: "dono@example.com" };

async function start(extra = MAIL) {
  await server?.dispose();
  calls = [];
  server = new Miniflare(convertV4MiniflareOptions({
    modules: true,
    scriptPath: fileURLToPath(new URL("../src/index.js", import.meta.url)),
    compatibilityDate: "2026-12-01",
    durableObjects: { CATALOG: { className: "Catalog", useSQLite: true } },
    bindings: { TWITCH_CLIENT_ID: "id", TWITCH_CLIENT_SECRET: SECRET, ...extra },
    async outboundService(request) {
      const call = {
        at: Date.now(),
        endpoint: new URL(request.url).pathname.split("/").pop(),
        host: new URL(request.url).host,
        token: request.headers.get("authorization"),
        body: await request.text(),
      };
      calls.push(call);
      return answer(call);
    },
  }));
}

const igdb = () => calls.filter((call) => call.host === "api.igdb.com");
const tokens = () => calls.filter((call) => call.host === "id.twitch.tv");
const token = (value = "t1") => Response.json({ access_token: value, expires_in: 5_000_000 });

async function ask(path, body, headers = {}) {
  const response = await server.dispatchFetch(`http://server${path}`, {
    method: "POST",
    body: typeof body === "string" ? body : JSON.stringify(body),
    headers,
  });
  return { status: response.status, wait: response.headers.get("retry-after"), body: await response.json() };
}

const game = (id, name) => ({
  id,
  name,
  genres: [{ id: 5, name: "Shooter" }],
  artworks: [{ id: 1, image_id: "a" }, { id: 2, image_id: "b" }],
  screenshots: [{ id: 3, image_id: "c" }],
});

beforeEach(async () => {
  answer = (call) => (call.host === "id.twitch.tv" ? token() : Response.json([]));
  await start();
});
after(() => server?.dispose());

test("acha os jogos da loja pedida e guarda a resposta", async () => {
  answer = (call) =>
    call.host === "id.twitch.tv"
      ? token()
      : Response.json([
          { id: 1, uid: "10", external_game_source: { name: "Steam" }, game: game(7, "Um") },
          { id: 2, uid: "20", external_game_source: { name: "GOG" }, game: game(8, "Da GOG") },
        ]);
  const first = await ask("/v1/games", { store: "steam", ids: ["10", "20", 'x"; fields *'] });
  assert.equal(first.status, 200);
  assert.deepEqual(first.body, {
    10: { id: 7, name: "Um", genres: [{ name: "Shooter" }], artworks: [{ image_id: "a" }] },
  });
  assert.match(igdb()[0].body, /where uid = \("10","20"\);/);

  // O achado e o não achado saem do cache.
  const second = await ask("/v1/games", { store: "steam", ids: ["10", "20"] });
  assert.deepEqual(second.body, first.body);
  assert.equal(igdb().length, 1);
  // A mesma pergunta para outra loja não reaproveita a resposta.
  assert.equal((await ask("/v1/games", { store: "gog", ids: ["20"] })).body[20].name, "Da GOG");
  assert.equal(tokens().length, 1);
});

test("continua na página seguinte quando a resposta enche", async () => {
  const other = { uid: "1", external_game_source: { name: "Outra" }, game: game(1, "Outro") };
  answer = (call) => {
    if (call.host === "id.twitch.tv") return token();
    return call.body.includes("offset 0;")
      ? Response.json(Array(500).fill(other))
      : Response.json([{ uid: "1", external_game_source: { name: "Steam" }, game: game(9, "Certo") }]);
  };
  const { body } = await ask("/v1/games", { store: "steam", ids: ["1"] });
  assert.equal(body[1].name, "Certo");
});

test("busca vários títulos na ordem, sem deixar escapar das aspas", async () => {
  answer = (call) =>
    call.host === "id.twitch.tv" ? token() : Response.json([game(1, call.body.match(/search "(.*?)"/)[1])]);
  const { body } = await ask("/v1/search", { titles: ['A"; fields *', "", "B"] });
  assert.deepEqual(body.map((games) => games[0]?.name), ["A fields *", undefined, "B"]);
  assert.equal(igdb().length, 2);
  await ask("/v1/search", { titles: ["b"] });
  assert.equal(igdb().length, 2);
});

test("a v2 traz temas, modos e plataformas, sem o que o app não usa", async () => {
  const full = {
    ...game(7, "Um"),
    themes: [{ id: 1, name: "Action" }],
    game_modes: [{ id: 1, name: "Single player" }],
    player_perspectives: [{ id: 1, name: "First person" }],
    platforms: [6],
    external_games: [
      { id: 1, uid: "620", external_game_source: { id: 1, name: "Steam" } },
      { id: 2, uid: "x", external_game_source: { id: 26, name: "Epic Game Store" } },
    ],
    total_rating_count: 12,
  };
  answer = (call) => (call.host === "id.twitch.tv" ? token() : Response.json([full]));
  const { body } = await ask("/v2/search", { titles: ["Um"] });
  assert.deepEqual(body[0][0].themes, [{ name: "Action" }]);
  assert.deepEqual(body[0][0].game_modes, [{ name: "Single player" }]);
  assert.deepEqual(body[0][0].platforms, [6]);
  assert.deepEqual(body[0][0].external_games, [{ uid: "620", external_game_source: { name: "Steam" } }]);
  assert.match(igdb()[0].body, /themes\.name,game_modes\.name/);
  // O app antigo recebe a mesma resposta, do mesmo cache.
  assert.deepEqual((await ask("/v1/search", { titles: ["Um"] })).body, body);
  assert.equal(igdb().length, 1);
});

test("devolve as durações", async () => {
  answer = (call) =>
    call.host === "id.twitch.tv" ? token() : Response.json([{ id: 1, game_id: 7, normally: 3600, count: 2 }]);
  assert.deepEqual((await ask("/v1/times", { ids: [7, 8] })).body, { 7: { normally: 3600 } });
});

test("respeita os 4 pedidos por segundo do IGDB", async () => {
  const titles = Array.from({ length: 10 }, (_, n) => `Jogo ${n}`);
  await ask("/v1/search", { titles });
  const times = igdb().map((call) => call.at);
  assert.equal(times.length, 10);
  for (let i = 4; i < times.length; i++) {
    assert.ok(times[i] - times[i - 4] >= 950, `cinco pedidos em ${times[i] - times[i - 4]} ms`);
  }
});

test("com a fila cheia ou pedidos demais, manda esperar", async () => {
  const batches = Array.from({ length: 9 }, (_, b) =>
    ask("/v1/search", { titles: Array.from({ length: 10 }, (_, n) => `Fila ${b} ${n}`) }, { "cf-connecting-ip": `1.1.1.${b}` }),
  );
  const crowded = (await Promise.all(batches)).filter((r) => r.status === 429);
  assert.ok(crowded.length > 0);
  assert.ok(Number(crowded[0].wait) > 0);

  await start();
  const same = { "cf-connecting-ip": "2001:db8:1:2:aaaa::1" };
  const all = await Promise.all(Array.from({ length: 70 }, () => ask("/v1/times", { ids: [1] }, same)));
  assert.ok(all.some((r) => r.status === 429));
  // Outra pessoa segue sendo atendida.
  assert.equal((await ask("/v1/times", { ids: [1] }, { "cf-connecting-ip": "9.9.9.9" })).status, 200);
});

test("renova o token recusado e tenta de novo uma vez", async () => {
  let given = 0;
  answer = (call) => {
    if (call.host === "id.twitch.tv") return token(`t${++given}`);
    return call.token === "Bearer t2" ? Response.json([]) : new Response("", { status: 401 });
  };
  assert.equal((await ask("/v1/times", { ids: [1] })).status, 200);
  assert.equal(given, 2);
});

test("não conta para fora o que deu errado", async () => {
  answer = () => new Response(`bad ${SECRET}`, { status: 403 });
  const { status, body } = await ask("/v1/times", { ids: [1] });
  assert.equal(status, 502);
  assert.deepEqual(body, { error: "unavailable" });
});

const mails = () => calls.filter((call) => call.host === "api.resend.com");

test("manda o relato por e-mail, com a marca no assunto", async () => {
  answer = () => Response.json({ id: "1" });
  const sent = await ask("/v2/report", {
    text: "O jogo não abre\u0007\nCliquei em jogar",
    contact: "ana@example.com",
    details: "Arcádia 0.6.0",
    log: "linha 1",
  });
  assert.deepEqual([sent.status, sent.body], [200, {}]);
  assert.equal(mails()[0].token, "Bearer chave-do-email");
  assert.deepEqual(JSON.parse(mails()[0].body), {
    from: "Arcádia <onboarding@resend.dev>",
    to: ["dono@example.com"],
    subject: "[Bug report Arcádia] O jogo não abre Cliquei em jogar",
    text: "O jogo não abre\nCliquei em jogar\n\nContato: ana@example.com\n\nArcádia 0.6.0\n\nRegistro de erros\nlinha 1",
    reply_to: "ana@example.com",
  });
  await ask("/v2/report", { text: "Só isto" });
  assert.equal(JSON.parse(mails()[1].body).text, "Só isto");
  assert.equal(JSON.parse(mails()[1].body).reply_to, undefined);
});

test("limita os relatos do dia, por pessoa e no total", async () => {
  answer = () => Response.json({ id: "1" });
  const from = (ip) => ask("/v2/report", { text: "a" }, { "cf-connecting-ip": ip });
  const one = await Promise.all(Array.from({ length: 7 }, () => from("1.1.1.1")));
  assert.equal(one.filter((r) => r.status === 200).length, 5);
  assert.ok(Number(one.find((r) => r.status === 429).wait) > 0);
  const all = await Promise.all(Array.from({ length: 90 }, (_, n) => from(`2.2.2.${n}`)));
  assert.equal(all.filter((r) => r.status === 200).length, 75);
  assert.equal(mails().length, 80);
});

test("relato que não saiu não gasta o limite nem conta o motivo", async () => {
  answer = () => new Response("chave-do-email dono@example.com", { status: 403 });
  for (let n = 0; n < 6; n++) {
    const { status, body } = await ask("/v2/report", { text: "a" });
    assert.deepEqual([status, body], [502, { error: "unavailable" }]);
  }
  answer = () => Response.json({ id: "1" });
  assert.equal((await ask("/v2/report", { text: "a" })).status, 200);

  // Sem as chaves do e-mail, o resto do servidor segue funcionando.
  await start({});
  assert.equal((await ask("/v2/report", { text: "a" })).status, 502);
  assert.equal(calls.length, 0);
});

test("recusa o que o app não pergunta", async () => {
  for (const [path, body, status] of [
    ["/v4/games", {}, 404],
    ["/v2/toString", {}, 404],
    ["/v1/games", { store: "constructor", ids: ["1"] }, 400],
    ["/v1/games", { store: "steam", ids: [] }, 400],
    ["/v1/games", "{", 400],
    ["/v1/games", "null", 400],
    ["/v1/times", { ids: ["1"] }, 400],
    ["/v2/report", { text: "  " }, 400],
    ["/v2/report", { text: ["a"] }, 400],
    ["/v2/report", { text: "a".repeat(5001) }, 400],
    ["/v2/report", { text: "a", contact: "a@b.c, outro@b.c" }, 400],
    ["/v2/report", { text: "a", contact: "a@b.c\nBcc: outro@b.c" }, 400],
    ["/v1/search", { titles: Array(11).fill("a") }, 400],
    ["/v1/search", { titles: ["a".repeat(70_000)] }, 413],
  ]) {
    assert.equal((await ask(path, body)).status, status, `${path} ${JSON.stringify(body).slice(0, 60)}`);
  }
  assert.equal((await server.dispatchFetch("http://server/v1/games")).status, 405);
  assert.equal(calls.length, 0);
});
