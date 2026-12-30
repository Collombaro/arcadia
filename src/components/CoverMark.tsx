import type { Game, Store } from "../lib/api";
import { downloadLabel, useDownload } from "../lib/downloads";
import { t } from "../lib/i18n";
import { usePlaying } from "../lib/playing";

/** O que está acontecendo com o jogo, por cima da imagem dele. */
export function CoverMark({ game, store }: { game: Game; store?: Store | null }) {
  const download = useDownload(game.id, store);
  const open = usePlaying(game.id, store);
  if (open && open.phase === "running") {
    return (
      <span className="absolute inset-x-0 bottom-0 bg-ground/90 px-2 py-1 text-left text-sm font-medium">
        {t("Jogando agora")}
      </span>
    );
  }
  if (!download) {
    if (!game.fresh) return null;
    return (
      <span className="tag absolute bottom-0 left-0 rounded-tr-(--cover-radius) px-2 py-0.5 text-sm font-semibold">
        {t("Novo")}
      </span>
    );
  }
  return (
    <span
      className="absolute inset-x-0 bottom-0 block bg-ground/90 px-2 pt-1 pb-2 text-left text-sm"
    >
      <span className={`block truncate font-medium ${download.state === "failed" ? "text-danger" : ""}`}>
        {downloadLabel(download)}
      </span>
      {download.progress > 0 && (
        <span className="absolute inset-x-0 bottom-0 block h-1 bg-line">
          <span className="block h-full bg-accent" style={{ width: `${download.progress * 100}%` }} />
        </span>
      )}
    </span>
  );
}
