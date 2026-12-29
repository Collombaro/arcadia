import { useEffect, useState } from "react";
import type { Game, GamePage, Store } from "../lib/api";
import { downloadLabel, useDownload } from "../lib/downloads";
import { copyStores, isInstalled } from "../lib/format";
import { preload } from "../lib/art";
import { Art } from "./Art";
import { timeLeft } from "./Shelf";
import { TextButton } from "./Page";
import { t } from "../lib/i18n";

interface Props {
  first: GamePage;
  loadPage: (offset: number) => Promise<GamePage>;
  selected?: number;
  store: Store | null;
  remaining: boolean;
  onSelect: (game: Game) => void;
}

/** A lista do layout Mesa: capas pequenas e nomes, carregados aos poucos. */
export function GameList({ first, loadPage, selected, store, remaining, onSelect }: Props) {
  const [games, setGames] = useState(first.games);
  const [error, setError] = useState<string>();
  useEffect(() => setGames(first.games), [first]);

  function more() {
    loadPage(games.length).then(
      (page) => setGames((old) => [...old, ...page.games]),
      (e) => setError(String(e)),
    );
  }

  return (
    <>
      <ul>
        {games.map((game) => (
          <li key={game.id}>
            <button
              type="button"
              aria-pressed={game.id === selected}
              onClick={() => onSelect(game)}
              onPointerEnter={() => preload(game.heroUrl)}
              onPointerLeave={() => preload(null)}
              className={`flex w-full items-center gap-3 border-l-2 py-1.5 pr-3 pl-3 text-left -outline-offset-2 ${
                game.id === selected ? "border-accent bg-raised" : "border-transparent hover:bg-panel"
              }`}
            >
              {game.coverUrl ? (
                <span className="cover h-12 w-8 shrink-0">
                  <Art url={game.coverUrl} size="cover" title="" className="size-full" />
                </span>
              ) : (
                <span aria-hidden="true" className="cover title-wide grid h-12 w-8 shrink-0 place-items-center bg-line text-soft">
                  {game.title[0]}
                </span>
              )}
              <span className="min-w-0">
                <span className="block truncate font-medium">{game.title}</span>
                <Status game={game} store={store} remaining={remaining} />
              </span>
            </button>
          </li>
        ))}
      </ul>
      {error && <p className="p-3 text-danger">{error}</p>}
      {games.length < first.total && (
        <p className="p-3">
          <TextButton onClick={more}>{t("Mostrar mais")}</TextButton>
        </p>
      )}
    </>
  );
}

/** A capa daqui é pequena demais para a marca, que vai na linha de baixo. */
function Status({ game, store, remaining }: { game: Game; store: Store | null; remaining: boolean }) {
  const download = useDownload(game.id, store);
  return (
    <span className="text-narrow block truncate text-sm text-soft">
      {download ? (
        <span className={download.state === "failed" ? "text-danger" : "text-ink"}>{downloadLabel(download)}</span>
      ) : remaining ? (
        timeLeft(game)
      ) : (
        <>
          {game.fresh && <span className="text-ink">{t("Novo")}, </span>}
          {copyStores(game)}
          {isInstalled(game) && t(", instalado")}
        </>
      )}
    </span>
  );
}
