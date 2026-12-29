import { useCallback, useState } from "react";
import { api, type ModSource } from "../lib/api";
import { t } from "../lib/i18n";
import { tell } from "../lib/notice";
import { useQuery } from "../lib/useQuery";
import { Fixable, TextButton } from "./Page";

/** Quantos aparecem antes de "mostrar todos": uma lista de mods passa fácil de cem. */
const FIRST = 40;

const SOURCE: Record<ModSource, string> = {
  workshop: t("Oficina Steam"),
  vortex: "Vortex (Nexus Mods)",
  curseforge: "CurseForge",
};

/** Os mods que já estão instalados. Só mostra. */
export function ModsPanel({ group, onClose }: { group: number; onClose: () => void }) {
  const load = useCallback(() => api.mods(group), [group]);
  const { data, error, loading, reload } = useQuery(load);
  const [all, setAll] = useState(false);
  const shown = all ? data : data?.slice(0, FIRST);
  /** A origem e, no CurseForge, a instância: o título de cada lista. */
  const heading = (mod: { source: ModSource; instance: string | null }) =>
    mod.instance ? `${SOURCE[mod.source]}, ${mod.instance}` : SOURCE[mod.source];
  const headings = [...new Set(shown?.map(heading))];
  return (
    <section aria-label="Mods" className="px-gutter pt-5">
      <div className="flex items-baseline justify-between gap-6">
        <h2 className="font-semibold">
          Mods <span className="text-narrow font-normal text-soft">{data?.length || ""}</span>
        </h2>
        <TextButton onClick={onClose}>{t("Fechar")}</TextButton>
      </div>
      {error && !loading && <Fixable message={error} label={t("Tentar de novo")} onFix={reload} />}
      {loading && <p className="text-soft">{t("Procurando mods")}</p>}
      {data && !data.length && (
        <p className="max-w-3xl text-soft">
          {t("Não achei mods deste jogo. A Arcádia vê os da Oficina Steam, os que o Vortex instalou e, no Minecraft, os do CurseForge.")}
        </p>
      )}
      {headings.map((title) => (
        <div key={title} className="border-t border-line py-2">
          <h3 className="text-soft">{title}</h3>
          <ul className="text-narrow grid grid-cols-3 gap-x-8 gap-y-1 pt-1 text-sm">
            {shown
              ?.filter((mod) => heading(mod) === title)
              .map((mod) => (
                <li key={mod.name} className="min-w-0 break-words">
                  {mod.workshop ? (
                    <TextButton onClick={() => api.openWorkshop(mod.workshop!).catch((e) => tell({ message: String(e) }))}>
                      {mod.name}
                    </TextButton>
                  ) : (
                    mod.name
                  )}
                </li>
              ))}
          </ul>
        </div>
      ))}
      {data && data.length > FIRST && (
        <TextButton onClick={() => setAll(!all)}>
          {all ? t("Mostrar menos") : t("Mostrar todos os {length}", { length: data.length })}
        </TextButton>
      )}
    </section>
  );
}
