import { useCallback, useDeferredValue, useState } from "react";
import { CandidateLine } from "../components/CandidateLine";
import { ErrorText } from "../components/Page";
import { api } from "../lib/api";
import { t } from "../lib/i18n";
import { useQuery } from "../lib/useQuery";

/** Antes de comprar ou resgatar: o nome já está na biblioteca? */
export function OwnedPage({ onOpen }: { onOpen: (game: number) => void }) {
  const [text, setText] = useState("");
  const title = useDeferredValue(text.trim());
  const load = useCallback(
    async () => (title.length > 1 ? { title, ...(await api.owned(title)) } : undefined),
    [title],
  );
  const { data, error } = useQuery(load);
  return (
    <div className="sheet m-(--inset) max-w-3xl px-gutter pt-8 pb-12">
      <h1 className="title-wide text-3xl">{t("Já tenho este jogo?")}</h1>
      <p className="pt-1 text-soft">{t("Confira em todas as suas lojas antes de comprar ou resgatar.")}</p>
      <input
        autoFocus
        type="search"
        value={text}
        onChange={(e) => setText(e.target.value)}
        aria-label={t("Nome do jogo")}
        placeholder={t("Nome do jogo")}
        spellCheck={false}
        className="field mt-6 w-full text-xl"
      />
      {error && <ErrorText>{error}</ErrorText>}
      {data && (
        <div role="status" className="mt-6">
          <p className="text-xl font-semibold">
            {data.same.length > 0
              ? t("Sim, você já tem.")
              : data.similar.length > 0
                ? t("Com este nome não, mas você tem um parecido.")
                : t("Não achei “{title}” na sua biblioteca.", { title: data.title })}
          </p>
          {data.same.map((item) => (
            <CandidateLine key={item.id} item={item} onOpen={onOpen} />
          ))}
          {data.similar.length > 0 && (
            <div className="pt-4">
              {data.same.length > 0 && <p className="pb-1 text-soft">{t("Nomes parecidos que você tem:")}</p>}
              {data.similar.map((item) => (
                <CandidateLine key={item.id} item={item} onOpen={onOpen} />
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
