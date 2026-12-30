import { useCallback } from "react";
import { api, type Store } from "../lib/api";
import { day, wasAfter } from "../lib/format";
import { t } from "../lib/i18n";
import { tell } from "../lib/notice";
import { useQuery } from "../lib/useQuery";
import { Fixable, TextButton } from "./Page";

interface Props {
  group: number;
  title: string;
  /** A loja da cópia em uso: se não for a Steam, os anúncios podem não valer para ela. */
  store: Store | null;
  /** Quando a pessoa jogou pela última vez, para marcar o que veio depois. */
  lastPlayedAt: string | null;
  onClose: () => void;
}

/** O que os donos do jogo anunciaram na Steam. */
export function NewsPanel({ group, title, store, lastPlayedAt, onClose }: Props) {
  const load = useCallback(() => api.news(group), [group]);
  const { data, error, loading, reload } = useQuery(load);
  const elsewhere = data?.matched || (store && store !== "steam");
  return (
    <section aria-label={t("O que mudou")} className="px-gutter pt-5">
      <div className="flex items-baseline justify-between gap-6">
        <h2 className="font-semibold">{t("O que mudou")}</h2>
        <TextButton onClick={onClose}>{t("Fechar")}</TextButton>
      </div>
      {error && !loading && <Fixable message={error} label={t("Tentar de novo")} onFix={reload} />}
      {loading && <p className="text-soft">{t("Consultando as novidades da Steam")}</p>}
      {data && !data.items.length && <p className="text-soft">{t("A Steam não tem novidades deste jogo.")}</p>}
      {data && data.items.length > 0 && (
        <>
          {/* Antes da lista: de quem são os anúncios muda o sentido deles. */}
          {elsewhere ? (
            <p className="my-2 max-w-3xl border border-ink px-4 py-3 font-medium">
              {t("Estes anúncios são da versão da Steam, “{matched}”. Correções e novidades podem não valer para a sua cópia.", { matched: data.matched ?? title })}
            </p>
          ) : (
            <p className="pb-2 text-sm text-soft">{t("Anúncios do jogo na Steam, no idioma em que foram escritos.")}</p>
          )}
          <ul className="max-w-3xl">
            {data.items.map((item) => {
              const date = new Date(item.date * 1000);
              return (
                <li key={item.url} className="border-t border-line py-3">
                  <h3 className="font-medium">{item.title}</h3>
                  <p className="text-sm text-soft">
                    {day(date.toISOString())}
                    {lastPlayedAt && wasAfter(date, lastPlayedAt) && (
                      <span className="text-ink">, {t("depois da última vez que você jogou")}</span>
                    )}
                  </p>
                  {item.excerpt && <p className="text-narrow mt-1 text-sm select-text">{item.excerpt}</p>}
                  <p className="mt-1 text-sm">
                    <TextButton onClick={() => api.openNews(item.url).catch((e) => tell({ message: String(e) }))}>
                      {t("Ler na Steam")}
                    </TextButton>
                  </p>
                </li>
              );
            })}
          </ul>
        </>
      )}
    </section>
  );
}
