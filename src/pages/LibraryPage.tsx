import { useCallback, useDeferredValue, useEffect, useLayoutEffect, useRef, useState } from "react";
import { CoverGrid, PAGE_SIZE } from "../components/CoverGrid";
import { Dashboard } from "../components/Dashboard";
import { FilterBar } from "../components/FilterBar";
import { GameList } from "../components/GameList";
import { Hero } from "../components/Hero";
import { TextButton } from "../components/Page";
import { Shelf } from "../components/Shelf";
import { api, type CardSize, type Filters, type Game, type Layout, type LibrarySummary, type Store } from "../lib/api";
import { isInstalled } from "../lib/format";
import { STORE_NAME } from "../lib/stores";
import { useQuery } from "../lib/useQuery";
import { t } from "../lib/i18n";

const COVER_WIDTH: Record<CardSize, number> = { small: 120, medium: 160, large: 216 };

export const NO_FILTERS: Filters = {
  installed: false,
  favorite: false,
  hidden: false,
  year: null,
  genre: null,
  collection: null,
  length: null,
  sort: "name",
};

interface Props {
  store: Store | null;
  /** Dentro da aba da Steam: os jogos que só a Família Steam tem. */
  family: boolean;
  /** O jogo que outra tela pediu para abrir. */
  opened?: { id: number };
  search: string;
  filters: Filters;
  onFilter: (filters: Filters) => void;
  /** Muda quando a biblioteca muda no banco. */
  revision: number;
  summary?: LibrarySummary;
  cardSize: CardSize;
  layout: Exclude<Layout, "vitrine">;
  onConnect: () => void;
  onNavigate: (page: "duplicates" | "downloads" | "keys") => void;
  /** Leva a busca para a aba de outra loja. */
  onSearchIn: (store: Store | null) => void;
}

const unfiltered = (filters: Filters) => JSON.stringify({ ...filters, sort: "name" }) === JSON.stringify(NO_FILTERS);

export function LibraryPage(props: Props) {
  const { search, filters, onFilter, revision, summary, cardSize, layout, onConnect } = props;
  const term = useDeferredValue(search.trim());
  const load = useCallback(
    async () => {
      const { store, family } = props;
      const loadPage = (offset: number) => api.listGames({ ...filters, search: term, store, family }, offset, PAGE_SIZE);
      // Ordenar não é filtrar: as fileiras continuam.
      const narrowed = family || term !== "" || !unfiltered(filters);
      const [first, shelves, facets] = await Promise.all([
        loadPage(0),
        narrowed ? { fresh: [], recent: [], unplayed: [] } : api.libraryShelves(store),
        api.libraryFacets(),
      ]);
      // Outra lista: a rolagem e o jogo clicado recomeçam.
      const list = JSON.stringify([store, family, term, filters]);
      return { store, family, term, filters, list, narrowed, first, shelves, facets, loadPage };
    },
    // `revision` só força uma nova leitura.
    [term, filters, props.store, props.family, revision],
  );
  const { data, error, loading } = useQuery(load);
  /** O jogo clicado vale enquanto a lista é a mesma. */
  const [picked, setPicked] = useState<{ game: Game; list: string }>();
  const top = useRef<HTMLDivElement>(null);
  const [drawError, setDrawError] = useState<string>();
  const [filtering, setFiltering] = useState(false);
  /** Onde a lista estava antes de abrir um jogo. */
  const place = useRef(0);
  const bar = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);

  // Sem as fileiras, a barra sobe; ela continua à vista de quem acabou de usá-la.
  const applied = data?.filters;
  const lastApplied = useRef(applied);
  useLayoutEffect(() => {
    if (lastApplied.current && lastApplied.current !== applied) {
      bar.current?.scrollIntoView({ block: "nearest" });
    }
    lastApplied.current = applied;
  }, [applied]);

  const scroller = () => top.current?.closest("main");
  const pickedId = picked?.game.id;
  // Só depois de o painel do jogo existir: ele entra acima, e a página o esconderia.
  useLayoutEffect(() => {
    if (pickedId !== undefined) scroller()?.scrollTo({ top: 0 });
  }, [picked]);

  // Outra aba começa do topo, e a de antes fica na tela até a nova chegar.
  const tab = data && `${data.store}-${data.family}`;
  useLayoutEffect(() => {
    scroller()?.scrollTo({ top: 0 });
  }, [tab]);

  function back() {
    setPicked(undefined);
    // Sem o painel do jogo, a lista volta para onde estava.
    requestAnimationFrame(() => scroller()?.scrollTo({ top: place.current }));
  }

  const store = data?.store ?? null;
  useEffect(() => {
    if (pickedId === undefined) return;
    const key = (e: KeyboardEvent) => {
      const typing = e.target instanceof HTMLInputElement;
      if (e.key === "Escape" && !e.defaultPrevented && !typing && !document.querySelector("dialog[open]")) back();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [pickedId]);

  useEffect(() => {
    if (pickedId === undefined || !revision) return;
    api.getGame(pickedId, store).then(
      (game) =>
        setPicked((old) => (old?.game.id === pickedId ? game && { ...old, game } : old) ?? undefined),
      // Fica o que já está na tela.
      () => {},
    );
  }, [pickedId, store, revision]);

  const ready = !!data;
  useEffect(() => {
    if (ready && props.opened) openGroup(props.opened.id);
  }, [ready, props.opened]);

  if (error) {
    return (
      <div className="pt-(--inset)">
        <p role="alert" className="sheet mx-(--inset) mb-(--inset) px-gutter py-8 text-danger">
          {t("Não foi possível carregar a biblioteca: {error}", { error })}
        </p>
      </div>
    );
  }
  if (!data || !summary) return null;
  const connected = summary.stores.filter((s) => s.connected && (!store || s.store === store));
  const { family, first, shelves, facets, loadPage } = data;
  if (!first.games.length && !data.narrowed) {
    if (loading) return null;
    return (
      <EmptyLibrary
        connected={connected.length > 0}
        syncing={connected.some((s) => s.busy)}
        onConnect={onConnect}
      />
    );
  }

  const clicked = picked?.list === data.list ? picked.game : undefined;
  // Na Estante o destaque só aparece para o jogo clicado. Buscando, quem vem primeiro
  // são os resultados. A Mesa tem um lugar só para ele.
  const alone = layout === "estante" || (layout !== "mesa" && data.term !== "");
  const featured: Game | undefined =
    clicked ?? (alone ? undefined : (shelves.recent.find(isInstalled) ?? shelves.recent[0] ?? first.games[0]));

  function select(game: Game) {
    const main = scroller();
    if (main && !clicked) place.current = main.scrollTop;
    // O painel que já estava aberto não conta: ele some na volta.
    else if (main && alone && main.scrollTop > 0) place.current = Math.max(0, main.scrollTop - panel.current!.offsetHeight);
    else if (main && main.scrollTop > 0) place.current = main.scrollTop;
    setPicked({ game, list: data!.list });
  }

  function openGroup(id: number) {
    api.getGame(id, store).then(
      (game) => game && select(game),
      () => {},
    );
  }

  function draw() {
    api.randomGame({ ...filters, search: term, store, family }, featured?.id ?? null).then(
      (game) => {
        setDrawError(undefined);
        if (game) select(game);
      },
      (e) => setDrawError(String(e)),
    );
  }

  const grid = (
    <CoverGrid
      key={data.list}
      first={first}
      loadPage={loadPage}
      minWidth={COVER_WIDTH[cardSize]}
      selected={featured?.id}
      store={store}
      remaining={data.filters.length !== null}
      onSelect={select}
    />
  );

  const hero = featured && (
    <Hero
      key={featured.id}
      game={featured}
      store={store}
      revision={revision}
      onJoined={openGroup}
      onBack={clicked && layout !== "mesa" && (alone || place.current > 0) ? back : undefined}
      stacked={layout === "mesa"}
    />
  );
  /** Para quem não sabe o que jogar. */
  const help = (
    <>
      {first.total > 1 && (
        <button type="button" onClick={draw} className="control">
          {t("Sortear um jogo")}
        </button>
      )}
      {drawError && <p className="w-full text-danger">{drawError}</p>}
    </>
  );
  const clear = unfiltered(filters) ? undefined : () => onFilter({ ...NO_FILTERS, sort: filters.sort });
  const active = [
    filters.installed,
    filters.favorite,
    filters.hidden,
    filters.year !== null,
    filters.genre !== null,
    filters.collection !== null,
    filters.length !== null,
  ].filter(Boolean).length;
  const bar_ = (
    <div ref={bar} className={`${featured ? "mt-9" : "mt-6"} mb-4 flex flex-wrap items-center gap-x-6 gap-y-2 px-gutter`}>
      <h2 className="text-lg font-semibold">
        {family ? t("Da família") : data.narrowed ? t("Resultados") : t("Biblioteca")}{" "}
        <span className="text-narrow font-normal text-soft">{first.total}</span>
      </h2>
      <FilterBar filters={filters} onChange={onFilter} onClear={clear} facets={facets} />
      {help}
    </div>
  );
  const nothing = (
    <Nothing
      key={data.list}
      term={data.term}
      store={store}
      onClear={clear}
      onSearchIn={props.onSearchIn}
    />
  );
  const games = first.games.length > 0 ? grid : nothing;
  if (layout === "mesa") {
    return (
      <div className="flex h-full">
        <div className="sheet my-(--inset) ml-(--inset) flex w-72 shrink-0 flex-col">
          {/* O divisor vai por dentro: não pode apagar o contorno da folha. */}
          <div className="flex min-h-0 flex-1 flex-col [border-right:var(--sheet-divider)]">
            {/* Os filtros abrem embaixo do botão, para a lista começar no alto. */}
            <div ref={bar} className="flex flex-wrap items-center gap-1.5 px-3 py-3 text-sm">
              <button
                type="button"
                aria-expanded={filtering}
                onClick={() => setFiltering(!filtering)}
                className={`control ${active ? "control-on" : filtering ? "control-open" : ""}`}
              >
                {active ? t("Filtros: {active}", { active }) : t("Filtros")}
              </button>
              {help}
              {filtering && <FilterBar narrow filters={filters} onChange={onFilter} onClear={clear} facets={facets} />}
            </div>
            {/* A barra de rolagem não segue o canto: a lista para antes dele. */}
            <div className="mb-(--sheet-radius) min-h-0 flex-1 overflow-y-auto">
              {first.games.length > 0 ? (
                <GameList
                  key={data.list}
                  first={first}
                  loadPage={loadPage}
                  selected={featured?.id}
                  store={store}
                  remaining={data.filters.length !== null}
                  onSelect={select}
                />
              ) : (
                nothing
              )}
            </div>
          </div>
        </div>
        <div key={featured?.id} className="min-w-0 flex-1 overflow-y-auto pt-(--inset) pb-12">
          <div ref={top}>{hero}</div>
        </div>
      </div>
    );
  }

  if (layout === "estante") {
    return (
      <div ref={top} className="pt-(--inset)">
        {/* `flow-root`: a margem do destaque entra na altura que `select` mede. */}
        <div ref={panel} className="flow-root">{hero}</div>
        <div className="sheet mx-(--inset) mb-(--inset) flow-root pb-12">
          {bar_}
          {games}
        </div>
      </div>
    );
  }

  return (
    <div ref={top} className="pt-(--inset)">
      {layout === "painel" && !data.narrowed && <Dashboard revision={revision} onNavigate={props.onNavigate} />}
      <div ref={panel} className="flow-root">{hero}</div>
      <div className="sheet mx-(--inset) mb-(--inset) flow-root pb-12">
        {/* Uma fileira só, com abas: a biblioteca inteira começa na primeira tela. */}
        <Shelf
          rows={[
            { title: t("Baixados recentemente"), games: shelves.fresh },
            { title: t("Jogados recentemente"), games: shelves.recent },
            ...(shelves.recent.length ? [{ title: t("Você tem e nunca abriu"), games: shelves.unplayed }] : []),
          ].filter((row) => row.games.length > 0)}
          selected={featured?.id}
          store={store}
          onSelect={select}
        />
        {bar_}
        {games}
      </div>
    </div>
  );
}

/** Nada na lista. Diz em que outra loja a busca acharia. */
function Nothing(props: {
  term: string;
  store: Store | null;
  onClear?: () => void;
  onSearchIn: (store: Store | null) => void;
}) {
  const { term, store } = props;
  const load = useCallback(async () => {
    if (!term) return [];
    const { games } = await api.listGames({ ...NO_FILTERS, search: term, store: null }, 0, PAGE_SIZE);
    const count = new Map<Store, number>();
    for (const game of games) {
      for (const other of new Set(game.copies.map((copy) => copy.store))) count.set(other, (count.get(other) ?? 0) + 1);
    }
    return [...count].filter(([other]) => other !== store);
  }, [term, store]);
  const { data } = useQuery(load);
  return (
    <div className="px-gutter">
      <p>
        {!term
          ? t("Nenhum jogo com esses filtros.")
          : store
            ? t("Nada na {loja} para “{term}”.", { loja: STORE_NAME[store], term })
            : t("Nenhum jogo encontrado para “{term}”.", { term })}
      </p>
      <p className="flex flex-wrap gap-x-5 pt-1">
        {props.onClear && <TextButton onClick={props.onClear}>{t("Tirar os filtros")}</TextButton>}
        {store &&
          data?.map(([other, count]) => (
            <TextButton key={other} onClick={() => props.onSearchIn(other)}>
              {count === 1
                ? t("1 resultado na {loja}", { loja: STORE_NAME[other] })
                : t("{count} resultados na {loja}", { count, loja: STORE_NAME[other] })}
            </TextButton>
          ))}
      </p>
    </div>
  );
}

function EmptyLibrary(props: {
  connected: boolean;
  syncing: boolean;
  onConnect: () => void;
}) {
  return (
    <section className="sheet m-(--inset) flex min-h-[44vh] max-w-3xl flex-col justify-end px-gutter pb-8">
      <h1 className="title-wide text-[clamp(2rem,3.6vw,3.5rem)] leading-none text-balance">
        {props.syncing
          ? t("Buscando seus jogos")
          : props.connected
            ? t("Nenhum jogo por aqui ainda")
            : t("Sua biblioteca começa por uma loja")}
      </h1>
      <p className="mt-4 max-w-md text-soft">
        {props.syncing
          ? t("A primeira vez pode levar alguns minutos. Eles aparecem aqui sozinhos.")
          : props.connected
            ? t("Veja em Integrações se a última sincronização deu certo.")
          : t("Conecte só as que você usa. Cada uma vira uma aba, e os jogos de todas aparecem juntos aqui.")}
      </p>
      {!props.connected && (
        <button
          type="button"
          onClick={props.onConnect}
          className="primary mt-6 self-start px-6 py-2.5"
        >
          {t("Conectar uma loja")}
        </button>
      )}
    </section>
  );
}
