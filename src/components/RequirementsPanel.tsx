import { useCallback } from "react";
import { api, type Requirements, type Store, type Verdict } from "../lib/api";
import { STORE_NAME } from "../lib/stores";
import { useQuery } from "../lib/useQuery";
import { Fixable, TextButton } from "./Page";
import { t } from "../lib/i18n";

const PART: Record<Requirements["lines"][number]["part"], string> = {
  os: t("Sistema"),
  cpu: t("Processador"),
  memory: t("Memória"),
  gpu: t("Placa de vídeo"),
  disk: t("Espaço"),
};

/** O que o jogo pede ao lado do que este computador tem. */
export function RequirementsPanel({ group, store, onClose }: { group: number; store: Store | null; onClose: () => void }) {
  const load = useCallback(() => api.requirements(group, store), [group, store]);
  const { data, error, loading, reload } = useQuery(load);
  const short = data?.lines.some((line) => line.minimumVerdict === "short");
  const met = data?.lines.some((line) => line.minimumVerdict === "ok");
  return (
    <section aria-label={t("Requisitos")} className="px-gutter pt-5">
      <div className="flex items-baseline justify-between gap-6">
        <h2 className="font-semibold">{t("Requisitos")}</h2>
        <TextButton onClick={onClose}>{t("Fechar")}</TextButton>
      </div>
      {error && !loading && <Fixable message={error} label={t("Tentar de novo")} onFix={reload} />}
      {loading && <p className="text-soft">{t("Consultando a página da loja")}</p>}
      {data && !data.lines.length && !data.text && (
        <p className="text-soft">{t("A loja não informa os requisitos deste jogo.")}</p>
      )}
      {(short || met) && (
        <p className={`pb-1 font-medium ${short ? "text-danger" : ""}`}>
          {short
            ? t("Seu PC não atende ao mínimo em tudo.")
            : t("O que dá para conferir sozinho atende ao mínimo.")}
        </p>
      )}
      {data?.text && <p className="max-w-3xl whitespace-pre-line select-text">{data.text}</p>}
      {data && data.lines.length > 0 && (
        <table className="text-narrow w-full border-collapse text-sm">
          <thead>
            <tr className="text-left text-soft">
              <th className="py-1 pr-4 font-normal" />
              <th className="py-1 pr-4 font-normal">{t("Mínimo")}</th>
              <th className="py-1 pr-4 font-normal">{t("Recomendado")}</th>
              <th className="py-1 font-normal">{t("Seu PC")}</th>
            </tr>
          </thead>
          <tbody>
            {data.lines.map((line) => (
              <tr key={line.part} className="border-t border-line align-top">
                <th className="py-1 pr-4 text-left font-medium">{PART[line.part]}</th>
                <Need text={line.minimum} verdict={line.minimumVerdict} />
                <Need text={line.recommended} verdict={line.recommendedVerdict} />
                <td className="py-1">{line.yours ?? t("não identificado")}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {data && (data.lines.length > 0 || data.text) && (
        <p className="pt-1 text-sm text-soft">
          {data.matched
            ? t("Dados da página da {loja}, do jogo “{matched}”.", { loja: STORE_NAME[data.source], matched: data.matched })
            : t("Dados da página da {loja}.", { loja: STORE_NAME[data.source] })}{" "}
          {data.lines.length > 0 && t("Processador e placa de vídeo são nomes: compare você mesmo.")}
        </p>
      )}
    </section>
  );
}

function Need({ text, verdict }: { text: string | null; verdict: Verdict }) {
  return (
    <td className="py-1 pr-4">
      {text}
      {verdict === "ok" && <span className="block text-soft">{t("atende")}</span>}
      {verdict === "short" && <span className="block font-medium text-danger">{t("não atende")}</span>}
    </td>
  );
}
