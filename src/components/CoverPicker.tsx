import { useCallback, useRef, useState } from "react";
import { api, type Game } from "../lib/api";
import { resized } from "../lib/art";
import { useQuery } from "../lib/useQuery";
import { Art } from "./Art";
import { Modal } from "./Modal";
import { ErrorText, TextButton } from "./Page";
import { t } from "../lib/i18n";

interface Props {
  game: Game;
  version: number;
  onClose: () => void;
}

/** Janela para trocar a capa do jogo. Cada clique já guarda, e dá para trocar de novo. */
export function CoverPicker({ game, version, onClose }: Props) {
  const { data, error } = useQuery(useCallback(() => api.coverOptions(version), [version]));
  /** A capa clicada aparece na hora; `null` é a da loja. */
  const [chosen, setChosen] = useState<string | null>();
  const [status, setStatus] = useState<"saving" | "saved">();
  const [failure, setFailure] = useState<string>();
  const [typing, setTyping] = useState(false);
  const [url, setUrl] = useState("");
  const last = useRef(0);

  function choose(next: string | null) {
    const turn = ++last.current;
    setChosen(next);
    setFailure(undefined);
    setStatus("saving");
    api.setCover(version, next).then(
      () => turn === last.current && setStatus("saved"),
      (e) => {
        if (turn !== last.current) return;
        setChosen(undefined);
        setStatus(undefined);
        setFailure(String(e));
      },
    );
  }

  function pick() {
    setFailure(undefined);
    api.pickCover(version).then(
      // A imagem está no banco; a capa nova chega pela biblioteca.
      (picked) => {
        if (!picked) return;
        setChosen(undefined);
        setStatus("saved");
      },
      (e) => setFailure(String(e)),
    );
  }

  const store = data?.[0] ?? game.coverUrl;
  const current = chosen === undefined ? game.coverUrl : (chosen ?? store);
  // Uma imagem colada antes continua na lista enquanto estiver em uso.
  const options = data && current && !data.includes(current) ? [current, ...data] : data;

  return (
    <Modal label={t("Trocar capa")} onClose={onClose}>
      <div className="flex max-h-[calc(100vh-6rem)] gap-8 p-6">
        <div className="w-52 shrink-0">
          <div className="cover">
            <Art key={current} first url={current} wide={game.bannerUrl} size="cover" title={game.title} className="aspect-[2/3] w-full text-2xl" />
          </div>
          <p role="status" className="h-6 pt-2 text-sm text-soft">
            {status === "saving" ? t("Guardando") : status === "saved" ? t("Capa guardada") : ""}
          </p>
        </div>
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          <h2 className="title-wide truncate text-2xl">{t("Trocar capa")}</h2>
          <p className="truncate pb-4 text-soft">{game.title}</p>
          {(failure ?? error) && <ErrorText>{failure ?? error}</ErrorText>}
          {/* A margem deixa espaço para a borda da escolhida. */}
          <ul className="-m-1 grid min-h-40 flex-1 grid-cols-[repeat(auto-fill,minmax(7rem,1fr))] content-start gap-3 overflow-y-auto p-1">
            {options?.map((art) => (
              <li key={art}>
                <button
                  type="button"
                  aria-label={t("Usar esta capa")}
                  aria-pressed={art === current}
                  onClick={() => choose(art)}
                  className="cover block w-full outline-2 outline-transparent hover:outline-soft focus-visible:outline-ink aria-pressed:outline-accent"
                >
                  <img
                    src={resized(art, "cover")}
                    alt=""
                    decoding="async"
                    onError={(e) => (e.currentTarget.closest("li")!.hidden = true)}
                    className="aspect-[2/3] w-full bg-raised object-cover"
                  />
                </button>
              </li>
            ))}
            {!data && !error && <li className="col-span-full text-soft">{t("Procurando capas")}</li>}
            {options?.length === 0 && (
              <li className="col-span-full text-soft">{t("Nenhuma capa encontrada para este jogo.")}</li>
            )}
          </ul>
          {typing && (
            <form
              className="mt-4 flex items-center gap-1.5"
              onSubmit={(e) => {
                e.preventDefault();
                if (url.trim()) choose(url.trim());
              }}
            >
              <input
                autoFocus
                type="url"
                value={url}
                onChange={(e) => setUrl(e.target.value)}
                placeholder="https://"
                aria-label={t("Endereço de uma imagem")}
                className="box-field flex-1 px-2.5 py-1 [--field-place:var(--raised)]"
              />
              <button type="submit" className="control">
                {t("Usar")}
              </button>
            </form>
          )}
          <div className="mt-5 flex flex-wrap items-center gap-x-5 gap-y-2">
            <TextButton onClick={() => choose(null)}>{t("Voltar para a da loja")}</TextButton>
            <TextButton onClick={pick}>{t("Escolher uma imagem do PC")}</TextButton>
            <TextButton open={typing} onClick={() => setTyping(!typing)}>
              {t("Usar uma imagem da internet")}
            </TextButton>
            <button
              type="button"
              onClick={onClose}
              className="primary ml-auto px-6 py-1.5"
            >
              {t("Pronto")}
            </button>
          </div>
        </div>
      </div>
    </Modal>
  );
}
