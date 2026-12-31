import { useEffect, useRef, useState } from "react";
import { api, onUpdateProgress } from "../lib/api";
import { t } from "../lib/i18n";
import { ErrorText, TextButton } from "./Page";
import { ProgressLine } from "./SyncIndicator";

/** De quanto em quanto tempo ver se a sincronização terminou. */
const LOOK_AGAIN = 500;

const syncing = () =>
  api.librarySummary().then(
    (summary) => summary.stores.some((store) => store.syncing),
    () => false,
  );

interface Props {
  /** A versão para a qual a Arcádia acabou de mudar. */
  updated?: string;
  onCloseUpdated: () => void;
}

/** Avisa, em qualquer tela, que saiu uma versão nova ou que ela acabou de entrar. Nada é instalado sem o clique. */
export function UpdateNotice({ updated, onCloseUpdated }: Props) {
  const [found, setFound] = useState<{ version: string; local: boolean }>();
  const [phase, setPhase] = useState<"idle" | "waiting" | "installing">("idle");
  const [progress, setProgress] = useState<number | null>(null);
  const [failure, setFailure] = useState<string>();
  /** O pedido que vale: cancelar ou pedir de novo abandona o anterior. */
  const request = useRef(0);
  useEffect(() => {
    // Sem internet ou sem release, a Arcádia só não avisa. A falha vai para o registro.
    api.getSettings()
      .then((settings) => (settings.noUpdateCheck ? null : api.checkUpdate()))
      .then(
        (update) => setFound(update ?? undefined),
        () => {},
      );
  }, []);
  useEffect(() => onUpdateProgress(setProgress), []);
  useEffect(() => () => void request.current++, []);

  async function install() {
    const id = ++request.current;
    setFailure(undefined);
    for (;;) {
      // Instalar com uma loja sincronizando seria recusado: espera e segue sozinha.
      const busy = await syncing();
      if (id !== request.current) return;
      if (busy) {
        setPhase("waiting");
        await new Promise((done) => setTimeout(done, LOOK_AGAIN));
        if (id !== request.current) return;
        continue;
      }
      setPhase("installing");
      setProgress(null);
      try {
        await api.installUpdate();
        setPhase("idle");
        return;
      } catch (e) {
        // Uma sincronização pode ter começado durante o download.
        if (await syncing()) continue;
        setPhase("idle");
        setFailure(String(e));
        return;
      }
    }
  }

  function cancel() {
    request.current++;
    setPhase("idle");
  }

  const releaseNotes = (
    <TextButton onClick={() => void api.openReleaseNotes().catch((e) => setFailure(String(e)))}>{t("O que mudou")}</TextButton>
  );

  return (
    <>
      {updated && (
        <div role="status" className="flex flex-wrap items-baseline gap-x-5 strip px-8 py-3">
          <span>{t("A Arcádia foi atualizada para a versão {version}.", { version: updated })}</span>
          {releaseNotes}
          <TextButton onClick={onCloseUpdated}>{t("Fechar")}</TextButton>
          {!found && failure && <ErrorText>{failure}</ErrorText>}
        </div>
      )}
      {found && (
        <div role="status" className="relative flex flex-wrap items-baseline gap-x-5 strip px-8 py-3">
          {phase === "installing" ? (
            found.local ? (
              <span>{t("Instalando a build de teste. A Arcádia fecha e abre de novo sozinha.")}</span>
            ) : progress === null ? (
              <span>{t("Baixando a versão {version}. A Arcádia fecha e abre de novo sozinha.", { version: found.version })}</span>
            ) : (
              <>
                <span aria-hidden="true">
                  {t("Baixando a versão {version}, {percent}%. A Arcádia fecha e abre de novo sozinha.", {
                    version: found.version,
                    percent: Math.round(progress * 100),
                  })}
                </span>
                {/* O leitor de tela não repete a frase a cada ponto. */}
                <span className="sr-only">
                  {t("Baixando a versão {version}. A Arcádia fecha e abre de novo sozinha.", { version: found.version })}
                </span>
                <ProgressLine fraction={progress} className="absolute inset-x-0 bottom-0" />
              </>
            )
          ) : phase === "waiting" ? (
            <>
              <span>{t("A atualização começa quando a sincronização terminar.")}</span>
              <TextButton onClick={cancel}>{t("Cancelar")}</TextButton>
            </>
          ) : (
            <>
              <span>
                {found.local
                  ? t("Há uma build de teste nova ({version}).", { version: found.version })
                  : t("A versão {version} da Arcádia saiu.", { version: found.version })}
              </span>
              <TextButton onClick={() => void install()}>{t("Atualizar agora")}</TextButton>
              {!found.local && releaseNotes}
              <TextButton onClick={() => setFound(undefined)}>{t("Depois")}</TextButton>
            </>
          )}
          {failure && <ErrorText>{failure}</ErrorText>}
        </div>
      )}
    </>
  );
}
