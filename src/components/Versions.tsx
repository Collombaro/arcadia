import { api, type Version } from "../lib/api";
import { copyStores, isInstalled, playtime } from "../lib/format";
import { t } from "../lib/i18n";
import { TextButton } from "./Page";

interface Props {
  versions: Version[];
  active?: number;
  /** Só mostra a versão. Quem a deixa abrindo primeiro é "Abrir sempre esta". */
  onShow: (version: Version) => void;
  onPin: (version: Version, value: boolean) => void;
  onSplit: (version: Version) => void;
  onAction: (action: () => Promise<unknown>) => void;
}

/** As versões do jogo em destaque. Clicar numa mostra a arte, as horas e o botão dela. */
export function Versions({ versions, active, onShow, onPin, onSplit, onAction }: Props) {
  // A ordem não muda quando a pessoa escolhe outra.
  const list = [...versions].sort((a, b) => Number(a.hidden) - Number(b.hidden) || a.id - b.id);
  const visible = versions.filter((v) => !v.hidden).length;
  return (
    <section aria-label={t("Versões")} className="px-gutter pt-6">
      <h2 className="pb-1 font-semibold">{t("Versões")}</h2>
      <ul>
        {list.map((version) => (
          <li
            key={version.id}
            className={`text-narrow grid grid-cols-[minmax(0,1fr)_auto] items-baseline gap-6 border-l-2 py-1.5 pl-3 ${
              version.id === active ? "border-accent" : "border-line"
            }`}
          >
            <button
              type="button"
              onClick={() => onShow(version)}
              aria-pressed={version.id === active}
              className={`flex min-h-6 min-w-0 items-baseline gap-4 text-left hover:underline ${
                version.hidden ? "text-soft" : ""
              }`}
            >
              <span className="truncate font-medium">{version.title}</span>
              <span className="shrink-0 text-sm text-soft">{details(version)}</span>
            </button>
            <span className="flex gap-4 text-sm">
              {version.pinned ? (
                <TextButton onClick={() => onPin(version, false)}>{t("Voltar ao automático")}</TextButton>
              ) : (
                visible > 1 &&
                !version.hidden && <TextButton onClick={() => onPin(version, true)}>{t("Abrir sempre esta")}</TextButton>
              )}
              {(version.hidden || visible > 1) && (
                <TextButton onClick={() => onAction(() => api.setVersionHidden(version.id, !version.hidden))}>
                  {version.hidden ? t("Mostrar") : t("Ocultar")}
                </TextButton>
              )}
              <TextButton onClick={() => onSplit(version)}>{t("Separar")}</TextButton>
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function details(version: Version): string {
  return [
    copyStores(version),
    version.releaseYear,
    version.playedMinutes > 0 && playtime(version.playedMinutes),
    isInstalled(version) && t("instalado"),
    version.pinned && t("abre primeiro"),
    version.hidden && t("oculta"),
  ]
    .filter(Boolean)
    .join(", ");
}
