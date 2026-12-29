import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type WheelEvent } from "react";
import { api, type Facets, type Filters, type Game, type LaunchCopy, type LibrarySummary, type Store, type Theme } from "../lib/api";
import { copyStores, isInstalled, lastPlayed, playtime } from "../lib/format";
import { STORE_NAME } from "../lib/stores";
import { useGameAction } from "../lib/useGameAction";
import { padDevice, useGamepad, type Action, type Device, type Press } from "../lib/useGamepad";
import { ButtonIcon, Key } from "./ButtonIcon";
import { Art } from "./Art";
import { CoverMark } from "./CoverMark";
import { PAGE_SIZE } from "./CoverGrid";
import { LENGTHS } from "./FilterBar";
import { VitrineFilters } from "./VitrineFilters";
import { keep, load } from "../lib/saved";
import { t, tb } from "../lib/i18n";

interface Props {
  revision: number;
  summary?: LibrarySummary;
  /** Fecha o modo tela cheia. Sem isso, é o layout da biblioteca. */
  onExit?: () => void;
  /** No layout Vitrine a loja é a das abas do topo, que já estão na tela. */
  chosen?: Store | null;
  onChoose?: (store: Store | null) => void;
  /** A cena de fundo do tema em uso. */
  scene: Theme["scene"];
}

/** Capas ao lado da escolhida. A última fica fora de vista, pronta para entrar. */
const SIDES = 3;
/** Onde fica o centro de cada capa, em larguras da maior e em vãos, e o tamanho dela. */
const PLACES = [
  { width: 0, gaps: 0, scale: 1, opacity: 1 },
  { width: 0.875, gaps: 1, scale: 0.75, opacity: 0.6 },
  { width: 1.55, gaps: 2, scale: 0.6, opacity: 0.3 },
  { width: 2.1, gaps: 3, scale: 0.5, opacity: 0 },
];
const GAP = 24;

function place(offset: number) {
  const { width, gaps, scale, opacity } = PLACES[Math.abs(offset)];
  const side = Math.sign(offset);
  return {
    transform: `translateX(calc(${side * width * 100}% + ${side * gaps * GAP}px)) scale(${scale})`,
    opacity,
    zIndex: SIDES - Math.abs(offset),
  };
}

const NO_FILTERS: Filters = {
  installed: false,
  favorite: false,
  hidden: false,
  year: null,
  genre: null,
  collection: null,
  length: null,
  sort: "recent",
};
/** Os filtros daqui valem depois de fechar o app, à parte dos da biblioteca. */
const FILTERS = "vitrine";
/** Quantos jogos LT e RT pulam quando a ordem não é por nome. */
const LEAP = 10;

/** Quanto o dedo anda no trackpad para trocar de jogo, em pixels. */
const SWIPE = 60;

/** A letra em que o jogo fica na ordem por nome. Números e símbolos vão juntos. */
function initial(game: Game) {
  const letter = game.title.normalize("NFD").charAt(0).toUpperCase();
  return /\p{L}/u.test(letter) ? letter : "#";
}

/** Um jogo por vez, para usar do sofá com o controle. */
export function Vitrine({ revision, summary, onExit, chosen, onChoose, scene }: Props) {
  const [own, setOwn] = useState<Store | null>(null);
  const store = chosen !== undefined ? chosen : own;
  const [games, setGames] = useState<Game[]>([]);
  const [total, setTotal] = useState(0);
  const [index, setIndex] = useState(0);
  const [details, setDetails] = useState<string[]>();
  const [message, setMessage] = useState<string>();
  const [fullscreen, setFullscreen] = useState(false);
  /** O jogo que A instala se for apertado de novo. */
  const [asking, setAsking] = useState<number>();
  const [filters, setFilters] = useState(() => load(FILTERS, NO_FILTERS));
  useEffect(() => keep(FILTERS, filters), [filters]);
  const [facets, setFacets] = useState<Facets>();
  const [filtering, setFiltering] = useState(false);
  /** O que a pessoa digitou para achar um jogo. */
  const [search, setSearch] = useState("");
  const [device, setDevice] = useState<Device>(() => padDevice() ?? "keyboard");
  /** A letra para onde a lista tem que ir quando chegar. */
  const letter = useRef<string>(undefined);
  /** Para que lado foi a última troca: o texto entra por ele. */
  const [from, setFrom] = useState(0);
  /** Com o foco aqui, e não num botão, Enter vale como o A do controle. */
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (onExit && !filtering) root.current?.focus();
  }, [filtering]);
  const wheel = useRef({ moved: 0, until: 0 });
  const loading = useRef(false);
  const list = useRef(0);
  const query = useMemo(() => ({ ...filters, search, store }), [filters, search, store]);
  const loaded = useRef<{ query: typeof query; games: Game[]; index: number }>(undefined);

  // Outro filtro ou outra loja começa do primeiro jogo. Se só a biblioteca mudou, o
  // jogo da tela continua nela.
  useEffect(() => {
    const id = ++list.current;
    const old = loaded.current?.query === query ? loaded.current : undefined;
    loading.current = true;
    (async () => {
      const fresh: Game[] = [];
      let count = 0;
      do {
        const page = await api.listGames(query, fresh.length, PAGE_SIZE);
        if (id !== list.current) return;
        fresh.push(...page.games);
        count = page.total;
        if (!page.games.length) break;
      } while (fresh.length < Math.min(old?.games.length ?? 0, count));
      const shown = old?.games[old.index]?.id;
      const place = fresh.findIndex((item) => item.id === shown);
      setTotal(count);
      setGames(fresh);
      setIndex(place >= 0 ? place : Math.max(0, Math.min(old?.index ?? 0, fresh.length - 1)));
      loading.current = false;
      if (letter.current) await reach(letter.current, fresh, count);
    })().catch((e) => {
      loading.current = false;
      setMessage(String(e));
    });
  }, [query, revision]);

  useEffect(() => {
    loaded.current = { query, games, index };
  }, [games, index]);

  useEffect(() => {
    api.libraryFacets().then(setFacets, (e) => setMessage(String(e)));
  }, [revision]);

  /** A lista com mais uma página, ou `undefined` se ela mudou no meio do caminho. */
  async function longer(old: Game[]): Promise<Game[] | undefined> {
    const id = list.current;
    const page = await api.listGames(query, old.length, PAGE_SIZE);
    if (id !== list.current) return undefined;
    return [...old, ...page.games];
  }

  useEffect(() => {
    if (index < games.length - SIDES - 1 || games.length >= total || loading.current) return;
    loading.current = true;
    longer(games)
      .then((more) => more && setGames(more))
      .catch((e) => setMessage(String(e)))
      .finally(() => (loading.current = false));
  }, [index, games, total]);

  const toggleFullscreen = useCallback((on: boolean) => {
    setFullscreen(on);
    void getCurrentWindow()
      .setFullscreen(on)
      .catch((e) => setMessage(String(e)));
  }, []);
  useEffect(() => {
    if (onExit) toggleFullscreen(true);
    return () => void getCurrentWindow().setFullscreen(false).catch(() => {});
  }, []);

  // O que estava escrito era sobre o jogo de antes.
  useEffect(() => {
    setDetails(undefined);
    setMessage(undefined);
    setAsking(undefined);
  }, [query]);

  function pick(next: Store | null) {
    (onChoose ?? setOwn)(next);
  }

  const game = games[Math.min(index, games.length - 1)];
  const stores: (Store | null)[] = [
    null,
    ...(summary?.stores.filter((s) => s.connected).map((s) => s.store) ?? []),
  ];

  function show(next: number, note?: string) {
    setDetails(undefined);
    setMessage(note);
    setAsking(undefined);
    setFrom(Math.sign(next - index));
    setIndex(next);
    root.current?.focus();
  }

  /** Carrega a lista até a letra e para no primeiro jogo dela. */
  async function reach(wanted: string, list: Game[], count: number) {
    letter.current = undefined;
    const past = (game: Game) => (initial(game) === "#" ? wanted === "#" : wanted !== "#" && initial(game) >= wanted);
    let all: Game[] | undefined = list;
    while (!all.some(past) && all.length < count) {
      const before: number = all.length;
      all = await longer(all);
      if (!all || all.length === before) return;
    }
    const at = all.findIndex(past);
    setGames(all);
    setIndex(at < 0 ? Math.max(0, all.length - 1) : at);
  }

  function goToLetter(wanted: string) {
    if (filters.sort === "name") return void reach(wanted, games, total).catch((e) => setMessage(String(e)));
    letter.current = wanted;
    setFilters({ ...filters, sort: "name" });
  }

  const move = (by: number) => show(Math.max(0, Math.min(games.length - 1, index + by)));

  /** Dois dedos no trackpad ou a roda do mouse. O embalo do gesto não passa vários. */
  function swipe({ deltaX, deltaY, timeStamp }: WheelEvent) {
    if (timeStamp < wheel.current.until) return;
    wheel.current.moved += Math.abs(deltaX) > Math.abs(deltaY) ? deltaX : deltaY;
    if (Math.abs(wheel.current.moved) < SWIPE) return;
    move(Math.sign(wheel.current.moved));
    wheel.current = { moved: 0, until: timeStamp + 200 };
  }

  /** Na ordem por nome, vai de letra em letra; nas outras, de dez em dez. */
  async function leap(by: 1 | -1) {
    if (!game || loading.current) return;
    if (filters.sort !== "name") return move(by * LEAP);
    const start = (at: number) => {
      while (at > 0 && initial(games[at - 1]) === initial(games[at])) at--;
      return at;
    };
    if (by < 0) {
      const first = start(index);
      const next = first < index ? first : start(Math.max(0, index - 1));
      return show(next, initial(games[next]));
    }
    let all: Game[] | undefined = games;
    let next = index + 1;
    loading.current = true;
    try {
      while (true) {
        while (next < all.length && initial(all[next]) === initial(game)) next++;
        if (next < all.length || all.length >= total) break;
        const before = all.length;
        all = await longer(all);
        if (!all || all.length === before) return;
      }
      setGames(all);
      if (next < all.length) show(next, initial(all[next]));
    } catch (e) {
      setMessage(String(e));
    } finally {
      loading.current = false;
    }
  }

  function changeStore(by: number) {
    pick(stores[(stores.indexOf(store) + by + stores.length) % stores.length]);
  }

  /** Na aba de uma loja, valem só as cópias dela. */
  const fromStore = (copy: { store: Store }) => !store || copy.store === store;

  const [copies, setCopies] = useState<{ game: number; list: LaunchCopy[] }>();
  const id = game?.id;
  useEffect(() => {
    if (id === undefined) return;
    let current = true;
    // Passando rápido pelos jogos, só o que ficou na tela vale uma consulta.
    const timer = setTimeout(() => {
      api.gameCopies(id).then(
        (list) => current && setCopies({ game: id, list: list.filter(fromStore) }),
        (e) => current && setMessage(String(e)),
      );
    }, 120);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [id, store, revision]);

  const action = useGameAction({ game, store, copies: copies?.game === id ? copies?.list : undefined });
  const { failure } = action;
  /** Depois de um erro que impede de jogar, o botão principal é o do conserto. */
  const fix = failure?.aside ? undefined : failure?.fix;
  const main = fix ? { label: fix.label, press: fix.run } : action;

  /** O botão A: jogar, instalar ou cuidar do download. */
  function act() {
    if (!game || (action.disabled && !fix)) return;
    // Um toque sem querer não pode começar um download de muitos GB.
    if (action.installs && !fix && asking !== game.id) {
      setAsking(game.id);
      return;
    }
    setAsking(undefined);
    setMessage(undefined);
    main.press();
  }

  async function showDetails() {
    if (!game) return;
    if (details) return setDetails(undefined);
    try {
      const [copies, memory] = await Promise.all([api.gameCopies(game.id), api.gameMemory(game.id)]);
      setDetails([
        ...copies.filter(fromStore).map(
          (c) =>
            `${c.version}, ${STORE_NAME[c.store]}${c.installed ? t(", instalado") : ""}${c.warnings.length ? `. ${c.warnings.join(". ")}` : ""}`,
        ),
        ...(memory.notes[0] ? [t("Onde parei: {note}", { note: memory.notes[0].note })] : []),
      ]);
    } catch (e) {
      setMessage(String(e));
    }
  }

  async function draw() {
    try {
      const drawn = await api.randomGame(query, game?.id ?? null);
      if (!drawn) return;
      // O sorteado entra onde a pessoa está.
      setGames((old) => [
        ...old.slice(0, index),
        drawn,
        ...old.slice(index).filter((g) => g.id !== drawn.id),
      ]);
      setDetails(undefined);
      setAsking(undefined);
      setMessage(t("Sorteado"));
    } catch (e) {
      setMessage(String(e));
    }
  }

  // Escrever procura pelo nome, sem abrir nenhum campo.
  useEffect(() => {
    if (filtering) return;
    const key = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.altKey || e.metaKey || e.target instanceof HTMLInputElement) return;
      if (e.key === "Backspace") setSearch((text) => text.slice(0, -1));
      else if (e.key.length === 1 && e.key !== " ") setSearch((text) => text + e.key);
      else return;
      setDevice("keyboard");
      e.preventDefault();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [filtering]);

  useGamepad((press, from) => {
    setDevice(from);
    // Com o painel aberto, quem responde é ele.
    if (filtering) return;
    const actions: Record<Press, () => void> = {
      left: () => move(-1),
      right: () => move(1),
      up: () => setFiltering(true),
      down: () => setFiltering(true),
      lt: () => void leap(-1),
      rt: () => void leap(1),
      a: act,
      b: () => (search ? setSearch("") : details ? setDetails(undefined) : onExit ? onExit() : fullscreen && toggleFullscreen(false)),
      // Escrevendo um nome de duas palavras, Espaço é só um espaço.
      x: () => (search && from === "keyboard" ? setSearch(`${search} `) : void showDetails()),
      y: () => void draw(),
      lb: () => changeStore(-1),
      rb: () => changeStore(1),
      start: () => toggleFullscreen(!fullscreen),
    };
    actions[press]();
  });

  /** Os filtros ligados, por extenso. */
  const active = [
    filters.installed && t("Instalados"),
    filters.favorite && t("Favoritos"),
    filters.genre && tb(filters.genre),
    filters.collection,
    filters.length && LENGTHS.find(([, range]) => String(range) === String(filters.length))?.[0],
  ].filter(Boolean);
  // A frase traduzida decide onde o desenho do botão entra.
  const [before, after] = t("Aperte {botao} de novo para confirmar: {acao}", { botao: "\n", acao: main.label }).split("\n");
  // Do sofá, nenhuma letra pode ter menos de 24 px.
  const far = !!onExit || fullscreen;
  // O painel cobre a esquerda: o jogo vai para o meio do que sobrou.
  const aside = `vitrine-aside ${filtering ? "translate-x-76" : ""}`;
  // Sem abas nem busca, a folha de cima fica só do tamanho dos botões, à direita.
  const bare = chosen !== undefined && !search && !active.length;
  return (
    // Em tela cheia ela cobre o app, e precisa do próprio fundo; no layout, a cena é a do App.
    <div ref={root} tabIndex={-1} className={`flex flex-col overflow-clip outline-none ${far ? `fixed inset-0 z-10 bg-ground text-2xl ${scene ? `scene-${scene}` : ""}` : "relative h-full"}`}>
      <div className={`sheet mx-(--inset) mt-(--inset) flex items-baseline justify-between px-gutter pt-5 pb-(--inset) ${bare ? "self-end" : "gap-6"}`}>
        {chosen === undefined ? (
        <nav aria-label={t("Lojas")} className="flex gap-6">
          {stores.map((id) => (
            <button
              key={id ?? "todos"}
              type="button"
              aria-pressed={store === id}
              onClick={() => pick(id)}
              className={`border-b-2 ${store === id ? "border-ink" : "border-transparent text-soft"}`}
            >
              {id ? STORE_NAME[id] : t("Todos")}
            </button>
          ))}
        </nav>
        ) : (
          <span />
        )}
        <span role="status" className="min-w-0 flex-1 truncate">
          {search && t("Buscando “{search}”", { search })}
          {search && active.length > 0 && ". "}
          {active.length > 0 && t("Só {active}", { active: active.join(", ") })}
          {(search || active.length > 0) && <span className="text-soft">, {total}</span>}
        </span>
        <span className="flex gap-5">
          {(search || active.length > 0) && (
            <button
              type="button"
              className="underline underline-offset-4"
              onClick={() => {
                setSearch("");
                setFilters({ ...NO_FILTERS, sort: filters.sort });
              }}
            >
              {t("Limpar")}
            </button>
          )}
          <button type="button" className="underline underline-offset-4" onClick={() => setFiltering(!filtering)}>
            {t("Filtros")}
          </button>
          <button type="button" className="underline underline-offset-4" onClick={() => toggleFullscreen(!fullscreen)}>
            {fullscreen ? t("Sair da tela cheia") : t("Tela cheia")}
          </button>
          {onExit && (
            <button type="button" className="underline underline-offset-4" onClick={onExit}>
              {t("Voltar")}
            </button>
          )}
        </span>
      </div>

      {!game ? (
        <p className="sheet m-auto px-gutter py-(--inset) text-soft">
          {search
            ? t("Nenhum jogo encontrado para “{term}”.", { term: search })
            : active.length
              ? t("Nenhum jogo com esses filtros.")
              : t("Nenhum jogo por aqui.")}
        </p>
      ) : (
        <>
          <div onWheel={swipe} className={`min-h-0 flex-1 overflow-clip px-8 py-6 ${aside}`}>
            <div className="relative mx-auto aspect-[2/3] h-full">
              {Array.from({ length: 2 * SIDES + 1 }, (_, i) => i - SIDES).map((offset) => {
                const item = games[index + offset];
                if (!item) return null;
                // A chave é o jogo: a mesma capa anda de um lugar para o outro.
                return (
                  <button
                    key={item.id}
                    type="button"
                    tabIndex={offset === 0 ? 0 : -1}
                    aria-label={item.title}
                    aria-hidden={Math.abs(offset) === SIDES}
                    onClick={() => (offset ? move(offset) : act())}
                    style={place(offset)}
                    className={`cover vitrine-cover absolute inset-0 outline-2 outline-offset-4 ${offset === 0 ? "outline-accent" : "outline-transparent"} ${Math.abs(offset) === SIDES ? "pointer-events-none" : ""}`}
                  >
                    <Art url={item.coverUrl} wide={item.bannerUrl} size="cover" title={item.title} className="size-full text-2xl" />
                    <CoverMark game={item} store={store} />
                  </button>
                );
              })}
            </div>
          </div>
          <div className={`mx-auto w-full px-(--inset) pb-(--inset) text-center ${filtering ? "max-w-[calc(100%-38rem)]" : ""} ${aside}`}>
            <div className="sheet px-gutter pt-(--inset) pb-3">
              <div key={game.id} className="vitrine-text" style={{ "--from": `${from * 2.5}rem` } as CSSProperties}>
              <h1 className={`title-wide truncate pb-1 ${far ? "text-5xl" : "text-4xl"}`}>{game.title}</h1>
              <p className="text-narrow mt-1 text-soft">
                {[
                  copyStores(game),
                  isInstalled(game) ? t("instalado") : t("não instalado"),
                  game.playedMinutes > 0 && t("{playedMinutes} de jogo", { playedMinutes: playtime(game.playedMinutes) }),
                  game.lastPlayedAt && t("jogado {lastPlayedAt}", { lastPlayedAt: lastPlayed(game.lastPlayedAt) }),
                  game.beatMinutes !== null && t("{beatMinutes} para zerar", { beatMinutes: playtime(game.beatMinutes) }),
                ]
                  .filter(Boolean)
                  .join(", ")}
              </p>
              </div>
              <div role="status" className={`mx-auto max-w-4xl pt-2 ${far ? "min-h-20" : "min-h-12"}`}>
                {failure ? (
                  <p className="text-danger">{failure.message}</p>
                ) : asking === game.id ? (
                  <>
                    <p className="font-medium">
                      {before}
                      <ButtonIcon action="a" device={device} />
                      {after}
                    </p>
                    <p className="text-narrow text-soft">{action.lines.join(". ")}</p>
                  </>
                ) : (
                  <>
                    <p className={action.problem ? "text-danger" : "font-medium"}>{message ?? action.answer ?? action.lines[0]}</p>
                    {!message && !action.answer && <p className="text-narrow line-clamp-1 text-soft">{action.lines.slice(1).join(". ")}</p>}
                  </>
                )}
                {action.progress !== undefined && (
                  <div className="mx-auto mt-2 h-1.5 max-w-md bg-line">
                    <div className="h-full bg-accent" style={{ width: `${action.progress * 100}%` }} />
                  </div>
                )}
              </div>
              {details && (
                <ul className="text-narrow mx-auto max-w-2xl">
                  {details.map((line) => (
                    <li key={line} className="border-t border-line py-1">
                      {line}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </>
      )}
        <ul className={`sheet mx-(--inset) mb-(--inset) flex flex-wrap justify-center gap-x-6 gap-y-2 px-gutter pt-(--inset) pb-5 text-soft ${far ? "" : "text-sm"} ${filtering ? "invisible" : ""}`}>
          {(
            [
              ["a", main.label.charAt(0).toLowerCase() + main.label.slice(1)],
              ["x", t("detalhes")],
              ["y", t("sortear")],
              ["down", t("filtros")],
              ["jump", filters.sort === "name" ? t("pular letra") : t("pular {n} jogos", { n: LEAP })],
              ["store", t("trocar de loja")],
              ...(device === "keyboard" ? [["letters", t("buscar")]] : []),
              ["start", fullscreen ? t("sair da tela cheia") : t("tela cheia")],
              ...(onExit || search ? [["b", search ? t("limpar a busca") : t("voltar")]] : []),
            ] as [Action | "letters", string][]
          ).map(([button, does]) => (
            <li key={button} className="flex items-center gap-2">
              {button === "letters" ? <Key>A-Z</Key> : <ButtonIcon action={button} device={device} />} {does}
            </li>
          ))}
        </ul>
      {filtering && facets && (
        <VitrineFilters
          filters={filters}
          facets={facets}
          total={total}
          onChange={setFilters}
          onClear={() => setFilters(NO_FILTERS)}
          onClose={() => setFiltering(false)}
          onLetter={goToLetter}
          device={device}
          onDevice={setDevice}
        />
      )}
    </div>
  );
}
