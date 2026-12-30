import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Game, GamePage, Store } from "../lib/api";
import { preload } from "../lib/art";
import { Art } from "./Art";
import { CoverMark } from "./CoverMark";
import { Caption } from "./Shelf";
import { t } from "../lib/i18n";

export const PAGE_SIZE = 60;
const GAP_X = 12;
const GAP_Y = 24;
const CAPTION_HEIGHT = 56;
/** Fileiras prontas acima e abaixo da parte visível. */
const SPARE_ROWS = 2;

interface Props {
  /** A primeira página. Uma nova significa que a biblioteca mudou. */
  first: GamePage;
  loadPage: (offset: number) => Promise<GamePage>;
  /** Largura mínima da capa, em pixels. */
  minWidth: number;
  selected?: number;
  /** A aba de uma loja: só os downloads dela aparecem na capa. */
  store: Store | null;
  /** Mostra quanto falta para terminar, em vez do que já foi jogado. */
  remaining: boolean;
  onSelect: (game: Game) => void;
}

interface Layout {
  columns: number;
  rowHeight: number;
  /** Fileiras desenhadas: de `from` até antes de `to`. */
  from: number;
  to: number;
}

/**
 * Grade de capas que busca os jogos em páginas e só mantém na tela as fileiras
 * visíveis. As capas que saem de vista liberam a memória da imagem.
 */
export function CoverGrid({ first, loadPage, minWidth, selected, store, remaining, onSelect }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [layout, setLayout] = useState<Layout>();
  const [pages, setPages] = useState<Record<number, Game[]>>({});
  const [error, setError] = useState<string>();
  const requested = useRef(new Set<number>());

  useLayoutEffect(() => {
    const el = box.current!;
    const scroller = el.closest("main")!;
    const update = () => {
      const width = el.clientWidth;
      const columns = Math.max(1, Math.floor((width + GAP_X) / (minWidth + GAP_X)));
      const cover = (width - GAP_X * (columns - 1)) / columns;
      const rowHeight = Math.round(cover * 1.5) + CAPTION_HEIGHT;
      const step = rowHeight + GAP_Y;
      const rows = Math.ceil(first.total / columns);
      const top = scroller.getBoundingClientRect().top - el.getBoundingClientRect().top;
      const to = Math.min(rows, Math.max(0, Math.ceil((top + scroller.clientHeight) / step) + SPARE_ROWS));
      const from = Math.min(to, Math.max(0, Math.floor(top / step) - SPARE_ROWS));
      setLayout((old) =>
        old?.columns === columns && old.rowHeight === rowHeight && old.from === from && old.to === to
          ? old
          : { columns, rowHeight, from, to },
      );
    };
    update();
    scroller.addEventListener("scroll", update, { passive: true });
    const resize = new ResizeObserver(update);
    resize.observe(el);
    resize.observe(scroller);
    return () => {
      scroller.removeEventListener("scroll", update);
      resize.disconnect();
    };
  }, [first.total, minWidth]);

  // As páginas antigas continuam na tela até as novas chegarem.
  useEffect(() => {
    requested.current = new Set([0]);
    setPages((old) => ({ ...old, 0: first.games }));
    setError(undefined);
  }, [first]);

  const start = layout ? layout.from * layout.columns : 0;
  const end = layout ? Math.min(first.total, layout.to * layout.columns) : 0;

  useEffect(() => {
    const current = requested.current;
    for (let page = Math.floor(start / PAGE_SIZE); page * PAGE_SIZE < end; page++) {
      if (current.has(page)) continue;
      current.add(page);
      loadPage(page * PAGE_SIZE).then(
        ({ games }) => {
          if (requested.current === current) setPages((old) => ({ ...old, [page]: games }));
        },
        (e) => {
          current.delete(page);
          setError(String(e));
        },
      );
    }
  }, [start, end, first, loadPage]);

  const step = layout ? layout.rowHeight + GAP_Y : 0;
  const rows = layout ? Math.ceil(first.total / layout.columns) : 0;
  const cells = Array.from({ length: end - start }, (_, i) => start + i);
  return (
    <div className="px-gutter">
      <div ref={box} style={{ height: Math.max(0, rows * step - GAP_Y) }}>
        {layout && (
          <ul
            className="grid"
            style={{
              transform: `translateY(${layout.from * step}px)`,
              gridTemplateColumns: `repeat(${layout.columns}, minmax(0, 1fr))`,
              gridAutoRows: layout.rowHeight,
              columnGap: GAP_X,
              rowGap: GAP_Y,
            }}
          >
            {cells.map((index) => {
              const game = pages[Math.floor(index / PAGE_SIZE)]?.[index % PAGE_SIZE];
              if (!game) return <li key={`vazio-${index}`} className="mb-14 rounded-(--cover-radius) bg-panel" />;
              return (
                <li key={game.id} aria-setsize={first.total} aria-posinset={index + 1}>
                  <button
                    type="button"
                    onClick={() => onSelect(game)}
                    onPointerEnter={() => preload(game.heroUrl)}
                    onPointerLeave={() => preload(null)}
                    aria-pressed={game.id === selected}
                    className="group flex h-full w-full flex-col text-left"
                  >
                    <span className="cover relative block min-h-0 w-full flex-1">
                      <Art
                        url={game.coverUrl}
                        wide={game.bannerUrl}
                        size="cover"
                        title={game.title}
                        className="size-full text-2xl"
                      />
                      <CoverMark game={game} store={store} />
                    </span>
                    <Caption game={game} active={game.id === selected} remaining={remaining} />
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
      {error && (
        <p role="alert" className="pt-6 text-danger">
          {t("Não foi possível carregar mais jogos: {error}", { error })}
        </p>
      )}
    </div>
  );
}
