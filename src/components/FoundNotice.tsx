import { useCallback, useEffect, useState } from "react";
import { api, type FoundGame } from "../lib/api";
import { t } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { useQuery } from "../lib/useQuery";
import { Modal } from "./Modal";
import { ErrorText, TextButton } from "./Page";

/** "Depois" vale até o app fechar, mesmo que a tela seja recarregada. */
const LATER = "achados-depois";

/* Fora do componente: as adoções continuam mesmo que ele saia da tela. */
let adopting = 0;
let windowOpen = false;

/** As verificações só começam com a janela fechada e nenhuma adoção em andamento,
 * para não ocupar a loja de quem ainda vai ser adotado. */
function release() {
  if (!windowOpen && adopting === 0) void api.releaseFound().catch(() => {});
}

/** O que aconteceu com cada jogo que a pessoa mandou usar ou ignorar. */
interface Answer {
  copyId: number;
  failed: boolean;
  message: string;
}

/** Oferece usar os jogos que já estão nas pastas da Arcádia. Nada é adotado sem clique. */
export function FoundNotice({ revision }: { revision: number }) {
  const [changed, setChanged] = useState(0);
  const found = useQuery(useCallback(() => api.foundGames(), [revision, changed]));
  const [later, setLater] = useState(() => window.sessionStorage.getItem(LATER) !== null);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [adding, setAdding] = useState<string>();
  const [answers, setAnswers] = useState<Answer[]>([]);
  const games = found.data ?? [];

  useEffect(() => {
    release();
    return () => {
      windowOpen = false;
      release();
    };
  }, []);

  function show() {
    windowOpen = true;
    setOpen(true);
  }

  function close() {
    windowOpen = false;
    setOpen(false);
    release();
  }

  function answer(next: Answer) {
    setAnswers((list) => [...list.filter((item) => item.copyId !== next.copyId), next]);
  }

  /** Um por vez, e o erro de um não impede os outros. */
  async function use(list: FoundGame[]) {
    setBusy(true);
    adopting++;
    for (const { copyId, title } of list) {
      setAdding(title);
      try {
        const { verifying } = await api.adoptFound(copyId);
        const message = verifying
          ? t("{title}: já está na biblioteca. A verificação entrou na fila de downloads e baixa só o que faltar.", { title })
          : t("{title}: já está na biblioteca.", { title });
        answer({ copyId, failed: false, message });
      } catch (e) {
        answer({ copyId, failed: true, message: `${title}: ${String(e)}` });
      }
    }
    adopting--;
    release();
    setAdding(undefined);
    setBusy(false);
    setChanged((n) => n + 1);
  }

  async function ignore({ copyId, title }: FoundGame) {
    setBusy(true);
    try {
      await api.ignoreFound(copyId);
    } catch (e) {
      answer({ copyId, failed: true, message: `${title}: ${String(e)}` });
    }
    setBusy(false);
    setChanged((n) => n + 1);
  }

  const strip = !later && games.length > 0;
  return (
    <>
      {strip && (
        <div role="status" className="flex flex-wrap items-baseline gap-x-5 strip px-8 py-3">
          <span>
            {games.length === 1
              ? t("Há um jogo seu já baixado na pasta da Arcádia.")
              : t("Há {count} jogos seus já baixados na pasta da Arcádia.", { count: games.length })}
          </span>
          <TextButton onClick={show}>{t("Ver os jogos")}</TextButton>
          <TextButton
            onClick={() => {
              window.sessionStorage.setItem(LATER, "1");
              setLater(true);
            }}
          >
            {t("Depois")}
          </TextButton>
        </div>
      )}
      {open && (
        <Modal
          label={t("Jogos já baixados")}
          onClose={close}
        >
          <div className="max-h-[80vh] overflow-y-auto p-8">
            <h2 className="title-wide text-2xl">{t("Jogos já baixados")}</h2>
            <p className="mt-3 text-sm">
              {t("Desinstalar por aqui apaga os arquivos desta pasta, mesmo que outro programa também use.")}
            </p>
            {games.some((game) => game.store === "gog") && (
              <p className="mt-1 text-sm">{t("A Arcádia não consegue conferir se um jogo da GOG está completo.")}</p>
            )}
            <ul className="mt-4">
              {games.map((game) => (
                <li key={game.copyId} className="flex flex-wrap items-baseline gap-x-5 border-t border-line py-3">
                  <div className="min-w-0 flex-1">
                    <div>
                      {game.title} <span className="text-sm text-soft">{STORE_NAME[game.store]}</span>
                    </div>
                    <div className="text-sm break-all text-soft select-text">{game.path}</div>
                  </div>
                  <TextButton disabled={busy} onClick={() => void use([game])}>
                    {t("Usar")}
                  </TextButton>
                  <TextButton disabled={busy} onClick={() => void ignore(game)}>
                    {t("Ignorar")}
                  </TextButton>
                </li>
              ))}
            </ul>
            {games.length === 0 && <p className="border-t border-line py-3 text-soft">{t("Nada mais para adicionar.")}</p>}
            {found.error && <ErrorText>{found.error}</ErrorText>}
            {adding !== undefined && (
              <p role="status" className="pb-4 text-sm text-soft">
                {t("Adicionando {title}", { title: adding })}
              </p>
            )}
            {answers.map((item) =>
              item.failed ? (
                <ErrorText key={item.copyId}>{item.message}</ErrorText>
              ) : (
                <p key={item.copyId} role="status" className="pb-4 text-sm select-text">
                  {item.message}
                </p>
              ),
            )}
            <div className="flex gap-x-5 border-t border-line pt-4">
              {games.length > 1 && (
                <TextButton disabled={busy} onClick={() => void use(games)}>
                  {t("Usar todos")}
                </TextButton>
              )}
              <TextButton onClick={close}>{t("Fechar")}</TextButton>
            </div>
          </div>
        </Modal>
      )}
    </>
  );
}
