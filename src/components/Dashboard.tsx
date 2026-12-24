import { useCallback } from "react";
import { api } from "../lib/api";
import { size } from "../lib/format";
import { useQuery } from "../lib/useQuery";
import { t } from "../lib/i18n";

interface Props {
  revision: number;
  onNavigate: (page: "duplicates" | "downloads" | "keys") => void;
}

/** O resumo do layout Painel: repetidos, disco e chaves. */
export function Dashboard({ revision, onNavigate }: Props) {
  const review = useQuery(useCallback(() => api.review(), [revision]));
  const disk = useQuery(useCallback(() => api.disk(), [revision]));
  const keys = useQuery(useCallback(() => api.keys(), [revision]));
  const drives = useQuery(useCallback(() => api.drives(), [revision]));
  const free = drives.data?.reduce((sum, d) => sum + d.freeBytes, 0);
  const bytes = disk.data?.reduce((sum, d) => sum + d.sizeBytes, 0) ?? 0;
  const idle = disk.data?.filter((d) => d.idle).length ?? 0;
  const expiring = keys.data?.filter((k) => k.expiring).length ?? 0;

  const tile = (label: string, value: string, detail: string, page: "duplicates" | "downloads" | "keys") => (
    <button type="button" onClick={() => onNavigate(page)} className="flex flex-wrap items-baseline gap-x-3 bg-panel px-4 py-3 text-left hover:bg-raised">
      <span className="title-wide text-2xl">{value}</span>
      <span className="font-medium">{label}</span>
      <span className="text-narrow w-full text-sm text-soft">{detail}</span>
    </button>
  );

  return (
    <div className="grid grid-cols-3 gap-3 px-8 py-5">
      {tile(
        t("Repetidos"),
        String(review.data?.duplicates.length ?? 0),
        t("a mesma edição em duas lojas"),
        "duplicates",
      )}
      {tile(
        t("Disco"),
        size(bytes),
        [
          free !== undefined && t("{livre} livres", { livre: size(free) }),
          idle > 0 && (idle === 1 ? t("1 jogo parado há meses") : t("{idle} jogos parados há meses", { idle })),
        ]
          .filter(Boolean)
          .join(", "),
        "downloads",
      )}
      {tile(t("Chaves"), String(expiring), t("vencem em menos de um mês"), "keys")}
    </div>
  );
}
