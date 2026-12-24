import { useCallback, useDeferredValue, useState } from "react";
import { api, type Game } from "../lib/api";
import { copyStores } from "../lib/format";
import { useQuery } from "../lib/useQuery";
import { ErrorText } from "./Page";
import { t } from "../lib/i18n";

const RESULTS = 8;

interface Props {
  game: Game;
  onPick: (other: Game) => void;
}

/** Escolhe outro jogo da biblioteca para virar versão do que está em destaque. */
export function JoinForm({ game, onPick }: Props) {
  const [text, setText] = useState("");
  const term = useDeferredValue(text.trim());
  const load = useCallback(
    async () =>
      term ? (await api.listGames({ search: term, store: null }, 0, RESULTS + 1)).games : [],
    [term],
  );
  const { data, error } = useQuery(load);
  const games = data?.filter((other) => other.id !== game.id).slice(0, RESULTS) ?? [];
  return (
    <section aria-label={t("Juntar versões")}>
      <h4 className="font-semibold">{t("Juntar versões")}</h4>
        <label className="block pt-1 text-soft">
          {t("Que outro jogo é uma versão de {title}?", { title: game.title })}
          <input
            type="search"
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder={t("Buscar na biblioteca")}
            spellCheck={false}
            className="mt-2 block w-full border-b border-edge bg-ground px-2.5 py-1.5 text-ink outline-none placeholder:text-soft focus:border-ink"
          />
        </label>
      {error && <ErrorText>{error}</ErrorText>}
      <ul className="mt-2">
        {games.map((other) => (
          <li key={other.id}>
            <button
              type="button"
              onClick={() => onPick(other)}
              className="text-narrow flex w-full items-baseline gap-4 py-1 text-left hover:bg-raised"
            >
              <span className="truncate font-medium">{other.title}</span>
              <span className="shrink-0 text-sm text-soft">
                {copyStores(other)}
                {other.releaseYear && `, ${other.releaseYear}`}
              </span>
            </button>
          </li>
        ))}
        {term && data && !games.length && <li className="text-soft">{t("Nenhum outro jogo encontrado.")}</li>}
      </ul>
    </section>
  );
}
