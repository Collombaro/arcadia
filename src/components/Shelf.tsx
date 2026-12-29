import { ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Game, Store } from "../lib/api";
import { copyStores, isInstalled, playtime } from "../lib/format";
import { preload } from "../lib/art";
import { Art } from "./Art";
import { CoverMark } from "./CoverMark";
import { t } from "../lib/i18n";

interface ShelfProps {
  /** Uma aba para cada. A primeira abre na frente. */
  rows: { title: string; games: Game[] }[];
  selected?: number;
  store: Store | null;
  onSelect: (game: Game) => void;
}

/** Fileira de artes largas, uma lista por aba. Clicar leva o jogo para o destaque. */
export function Shelf({ rows, selected, store, onSelect }: ShelfProps) {
  const [chosen, setChosen] = useState<string>();
  const open = rows.find((row) => row.title === chosen) ?? rows[0];
  if (!open) return null;
  return (
    <Row
      key={open.title}
      games={open.games}
      selected={selected}
      store={store}
      onSelect={onSelect}
      heading={
        rows.length === 1 ? (
          <h2 className="text-lg font-semibold">{open.title}</h2>
        ) : (
          <div role="group" aria-label={t("Fileiras")} className="flex flex-wrap items-baseline gap-x-6">
            {rows.map(({ title }) => (
              <button
                key={title}
                type="button"
                aria-pressed={title === open.title}
                onClick={() => setChosen(title)}
                className={`text-lg ${title === open.title ? "font-semibold" : "text-soft hover:text-ink"}`}
              >
                {title}
              </button>
            ))}
          </div>
        )
      }
    />
  );
}

interface RowProps extends Omit<ShelfProps, "rows"> {
  heading: ReactNode;
  games: Game[];
}

function Row({ heading, games, selected, store, onSelect }: RowProps) {
  const row = useRef<HTMLUListElement>(null);
  const [more, setMore] = useState({ left: false, right: false });

  useEffect(() => {
    const el = row.current!;
    const update = () =>
      setMore({
        left: el.scrollLeft > 1,
        right: el.scrollLeft + el.clientWidth < el.scrollWidth - 1,
      });
    update();
    el.addEventListener("scroll", update, { passive: true });
    const resize = new ResizeObserver(update);
    resize.observe(el);
    return () => {
      el.removeEventListener("scroll", update);
      resize.disconnect();
    };
  }, [games.length]);

  function page(direction: 1 | -1) {
    const el = row.current!;
    el.scrollBy({ left: direction * el.clientWidth * 0.8, behavior: "smooth" });
  }

  return (
    <section className="mt-9">
      <div className="flex items-center justify-between px-gutter">
        {heading}
        {(more.left || more.right) && (
          <div className="flex gap-1">
            <PageButton label={t("Anteriores")} disabled={!more.left} onClick={() => page(-1)}>
              <ChevronLeft className="size-5" />
            </PageButton>
            <PageButton label={t("Próximos")} disabled={!more.right} onClick={() => page(1)}>
              <ChevronRight className="size-5" />
            </PageButton>
          </div>
        )}
      </div>
      {/* O recuo dá lugar ao contorno de foco e à sombra da capa, que a rolagem cortaria;
          as margens o descontam, e nada muda de posição. */}
      <ul ref={row} className="mt-1 -mb-2 flex scroll-px-gutter gap-3 overflow-x-auto px-gutter py-2 [scrollbar-width:none]">
        {games.map((game) => (
          <li key={game.id} className="w-60 shrink-0">
            <button
              type="button"
              onClick={() => onSelect(game)}
              onPointerEnter={() => preload(game.heroUrl)}
              onPointerLeave={() => preload(null)}
              aria-pressed={game.id === selected}
              className="group block w-full text-left"
            >
              <span className="cover relative block">
                <Art url={game.bannerUrl} size="banner" title={game.title} className="aspect-[460/215] w-full text-xl" />
                <CoverMark game={game} store={store} />
              </span>
              <Caption game={game} active={game.id === selected} />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

interface PageButtonProps {
  label: string;
  disabled: boolean;
  onClick: () => void;
  children: ReactNode;
}

function PageButton({ label, disabled, onClick, children }: PageButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      disabled={disabled}
      onClick={onClick}
      className="p-1 hover:bg-raised disabled:text-line disabled:hover:bg-transparent"
    >
      {children}
    </button>
  );
}

/** "faltam 3 h", descontando o que já foi jogado. */
export const timeLeft = (game: Game) =>
  t("faltam {remainingMinutes}", { remainingMinutes: playtime(Math.max(0, (game.beatMinutes ?? 0) - game.playedMinutes)) });

export function Caption({ game, active, remaining }: { game: Game; active: boolean; remaining?: boolean }) {
  return (
    <span className={`mt-1.5 block border-t-2 pt-1 ${active ? "border-accent" : "border-transparent"}`}>
      <span className="block truncate font-medium group-hover:underline">{game.title}</span>
      <span className="text-narrow flex justify-between gap-2 text-sm text-soft">
        <span className="truncate">
          {game.versions > 1 && t("{versions} versões, ", { versions: game.versions })}
          {copyStores(game)}
          {isInstalled(game) && <span className="text-ink">{t(", instalado")}</span>}
        </span>
        {remaining ? (
          <span className="shrink-0 text-ink">{timeLeft(game)}</span>
        ) : (
          game.playedMinutes > 0 && <span className="shrink-0">{playtime(game.playedMinutes)}</span>
        )}
      </span>
    </span>
  );
}
