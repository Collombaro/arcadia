import { useCallback, useState, type ReactNode } from "react";
import { api, type Comparison } from "../lib/api";
import { lastPlayed, size } from "../lib/format";
import { t, tb } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { useQuery } from "../lib/useQuery";
import { ErrorText, TextButton } from "./Page";

type Row = Comparison["rows"][number];

/** O que comparar. `null` é "a loja não diz", e uma coluna só com isso some. */
const COLUMNS: [string, (row: Row) => ReactNode | null][] = [
  ["DRM", (row) => row.drm && tb(row.drm)],
  [t("Save na nuvem"), (row) => (row.cloudSave === null ? null : row.cloudSave ? t("sim") : t("não"))],
  [t("Extras"), (row) => row.features.map(tb).join(", ") || null],
  [
    t("Neste PC"),
    (row) =>
      row.installed
        ? [
            row.sizeBytes && size(row.sizeBytes),
            row.installedAt ? t("instalado {quando}", { quando: lastPlayed(row.installedAt) }) : t("instalado"),
          ]
            .filter(Boolean)
            .join(", ")
        : t("não"),
  ],
];

/** As cópias lado a lado, com a recomendada marcada. */
export function CompareTable({ group }: { group: number }) {
  const load = useCallback(() => api.compareCopies(group), [group]);
  const { data, error, loading } = useQuery(load);
  const [failure, setFailure] = useState<string>();
  const columns = COLUMNS.filter(([, value]) => data?.rows.some((row) => value(row) !== null));
  return (
    <section aria-label={t("Comparar cópias")} className="pb-8">
      <h4 className="font-semibold">{t("Comparar cópias")}</h4>
      {loading && <p className="text-soft">{t("Consultando")}</p>}
      {error && <ErrorText>{error}</ErrorText>}
      {data && (
        <>
          {data.reason && <p className="mt-1">{t("Recomendada, {reason}", { reason: data.reason })}</p>}
          <table className="text-narrow mt-2 w-full text-left text-sm">
            <thead className="text-soft">
              <tr>
                <th className="py-1 pr-4 font-normal">{t("Loja")}</th>
                <th className="pr-4 font-normal">{t("Versão")}</th>
                {columns.map(([name]) => (
                  <th key={name} className="pr-4 font-normal">
                    {name}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {data.rows.map((row) => (
                <tr
                  key={row.copyId}
                  className={`border-t border-line align-baseline ${row.copyId === data.recommended ? "font-semibold" : ""}`}
                >
                  <td className="py-1.5 pr-4">{STORE_NAME[row.store]}</td>
                  <td className="pr-4">{row.version}</td>
                  {columns.map(([name, value]) => (
                    <td key={name} className="pr-4">
                      {value(row) ?? t("sem informação")}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
          {data.portuguese && <p className="mt-2 text-sm text-soft">{t("Português do Brasil: {portuguese}", { portuguese: data.portuguese.split(", ").map(tb).join(", ") })}</p>}
          {data.notice && (
            <p className="mt-2 text-sm text-soft">
              {tb(data.notice)}{" "}
              {data.page && (
                <TextButton onClick={() => api.openWikiPage(group).catch((e) => setFailure(String(e)))}>{t("Abrir no PCGamingWiki")}</TextButton>
              )}
            </p>
          )}
          {failure && <ErrorText>{failure}</ErrorText>}
        </>
      )}
    </section>
  );
}
