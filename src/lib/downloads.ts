import { api, onDownloadsChanged, type Download, type Store } from "./api";
import { duration, size, speed } from "./format";
import { t } from "./i18n";
import { shared } from "./shared";

/** Uma lista só para todas as capas: cada uma se redesenha quando o seu jogo muda. */
export const useDownloads = shared<Download[]>(api.downloads, onDownloadsChanged, []);

/** O download em andamento do jogo, ou o último se ele falhou. */
export function useDownload(game: number, store: Store | null = null): Download | undefined {
  return useDownloads((list) => {
    // Os em andamento vêm primeiro e, entre os que acabaram, o mais novo.
    const item = list.find((download) => download.game === game && (!store || download.store === store));
    return item && item.state !== "done" && item.state !== "cancelled" ? item : undefined;
  });
}

const percent = (progress: number) => `${Math.floor(progress * 100)}%`;

/** "Baixando 42%", para a capa e o botão do jogo. */
export function downloadLabel({ state, action, progress, store }: Download): string {
  if (state === "failed") {
    return { install: t("Download falhou"), update: t("Atualização falhou"), verify: t("Verificação falhou") }[action];
  }
  if (state === "queued") return store === "steam" ? t("Esperando a Steam") : t("Na fila");
  const doing = { install: t("Baixando"), update: t("Atualizando"), verify: t("Conferindo") }[action];
  const text = state === "paused" ? t("Pausado") : doing;
  return progress > 0 ? `${text} ${percent(progress)}` : text;
}

/** "1,2 GB de 4 GB, 12 MB/s, faltam 5 min": o que se sabe do andamento. */
export function downloadDetail({ state, doneBytes, totalBytes, speed: rate, left }: Download): string {
  const done = doneBytes && totalBytes ? t("{feito} de {total}", { feito: size(doneBytes), total: size(totalBytes) }) : doneBytes ? size(doneBytes) : null;
  const moving = state === "running";
  return [
    state === "failed" && done ? t("{done} já baixados", { done }) : done,
    moving && rate ? speed(rate) : null,
    moving && left !== null ? t("faltam {tempo}", { tempo: duration(left) }) : null,
  ]
    .filter(Boolean)
    .join(", ");
}

export const clock = (minutes: number) =>
  `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;

/** Por que ainda não começou. */
export function waitingReason({ store, state, waiting }: Download): string | null {
  if (state !== "queued") return null;
  if (store === "steam") return t("Confirme na janela da Steam");
  switch (waiting?.for) {
    case "game":
      return t("Espera você fechar {title}", { title: waiting.title });
    case "hour":
      return t("Começa às {hora}, no horário que você escolheu", { hora: clock(waiting.minutes) });
    case "turn":
      return t("Vem depois de {title}", { title: waiting.title });
    default:
      return t("Começa em instantes");
  }
}
