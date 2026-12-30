import { useCallback, useEffect, useState } from "react";
import { api, onModsChanged, type Game, type ModDownload } from "../lib/api";
import { size } from "../lib/format";
import { t } from "../lib/i18n";
import { useQuery } from "../lib/useQuery";
import { ErrorText, Section, TextButton } from "./Page";

interface Props {
  /** Só os deste jogo, dentro da página dele. */
  group?: number;
  onOpen?: (game: number) => void;
}

/** Os mods baixados do Nexus. Sem nenhum, não ocupa lugar. */
export function ModDownloads({ group, onOpen }: Props) {
  const { data, error, reload } = useQuery(useCallback(() => api.modDownloads(group ?? null), [group]));
  useEffect(() => onModsChanged(reload), [reload]);
  const [failure, setFailure] = useState<string>();
  if (!data?.length) return error ? <ErrorText>{error}</ErrorText> : null;

  function run(action: Promise<unknown>) {
    setFailure(undefined);
    action.catch((e) => setFailure(String(e)));
  }

  const list = (
    <>
      {failure && <ErrorText>{failure}</ErrorText>}
      <ul>
        {data.map((item) => (
          <Row key={item.id} item={item} run={run} onOpen={onOpen} inGame={group !== undefined} />
        ))}
      </ul>
    </>
  );
  const hint = t("Só ficam guardados: a Arcádia não instala. Extraia o arquivo na pasta que o autor do mod indicar.");
  if (group === undefined) return <Section title={t("Baixados do Nexus Mods")} hint={hint}>{list}</Section>;
  return (
    <div className="border-t border-line py-2">
      <h3 className="text-soft">{t("Baixados do Nexus Mods")}</h3>
      <p className="pb-2 text-sm text-soft">{hint}</p>
      {list}
    </div>
  );
}

interface RowProps {
  item: ModDownload;
  inGame: boolean;
  run: (action: Promise<unknown>) => void;
  onOpen?: (game: number) => void;
}

function Row({ item, inGame, run, onOpen }: RowProps) {
  const [deleting, setDeleting] = useState(false);
  const { id, state, group, doneBytes, totalBytes } = item;
  const running = state === "running";
  const progress = totalBytes ? Math.min(1, doneBytes / totalBytes) : 0;
  const detail = [
    // O nome do arquivo só ajuda quando é outro.
    item.label !== item.name && item.label,
    item.version && t("versão {version}", { version: item.version }),
    running && doneBytes > 0 && totalBytes
      ? t("{feito} de {total}", { feito: size(doneBytes), total: size(totalBytes) })
      : state === "done" && size(doneBytes),
  ].filter(Boolean);
  return (
    <li className="border-t border-line py-3 first:border-t-0 first:pt-0">
      <div className="flex items-baseline justify-between gap-6">
        <span className="min-w-0 break-words">
          <span className="font-medium">{item.name ?? t("Buscando o nome do mod")}</span>
          {!inGame && (
            <span className="text-sm text-soft">
              {" "}
              {group !== null && onOpen ? <TextButton onClick={() => onOpen(group)}>{item.game}</TextButton> : item.game}
            </span>
          )}
          <span className="text-narrow block text-sm text-soft">{detail.join(", ")}</span>
        </span>
        <span className="flex shrink-0 gap-5">
          {running && <TextButton onClick={() => run(api.discardMod(id))}>{t("Cancelar")}</TextButton>}
          {state === "done" && (
            <TextButton onClick={() => run(api.revealMod(id))}>{t("Mostrar na pasta")}</TextButton>
          )}
          {!running && (
            <>
              <TextButton onClick={() => run(api.openModPage(id))}>
                {state === "failed" ? t("Baixar de novo pelo site") : t("Página do mod")}
              </TextButton>
              {state === "failed" ? (
                <TextButton onClick={() => run(api.discardMod(id))}>{t("Remover da lista")}</TextButton>
              ) : (
                <TextButton open={deleting} onClick={() => setDeleting(!deleting)}>
                  {t("Apagar")}
                </TextButton>
              )}
            </>
          )}
        </span>
      </div>
      {running && (
        <div className="mt-2 h-1 bg-line">
          <div className="h-full bg-accent" style={{ width: `${progress * 100}%` }} />
        </div>
      )}
      {item.error && <p className="pt-1 text-sm text-danger select-text">{item.error}</p>}
      {deleting && (
        <p className="flex flex-wrap gap-x-5 pt-2 text-sm">
          <span>{t("O arquivo será apagado do PC.")}</span>
          <TextButton onClick={() => run(api.discardMod(id))}>{t("Sim, apagar")}</TextButton>
          <TextButton onClick={() => setDeleting(false)}>{t("Deixar como está")}</TextButton>
        </p>
      )}
      {!inGame && group === null && item.name && <GameChoice onChoose={(version) => run(api.assignMod(id, version))} />}
    </li>
  );
}

/** O nome no Nexus não bateu com um jogo só: a pessoa diz qual é, uma vez por jogo. */
function GameChoice({ onChoose }: { onChoose: (version: number) => void }) {
  const [games, setGames] = useState<Game[]>([]);
  useEffect(() => {
    api.listGames({ search: "", store: null, installed: true }, 0, 500).then(
      (page) => setGames(page.games),
      () => {},
    );
  }, []);
  return (
    <label className="flex flex-wrap items-baseline gap-x-3 pt-2 text-sm">
      {t("De qual jogo é?")}
      <select className="field" value="" onChange={(e) => onChoose(Number(e.target.value))}>
        <option value="" disabled>
          {t("Escolha um jogo instalado")}
        </option>
        {games.map((game) => (
          <option key={game.id} value={game.versionId}>
            {game.title}
          </option>
        ))}
      </select>
    </label>
  );
}
