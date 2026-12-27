import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { t } from "../lib/i18n";
import { ErrorText, TextButton } from "./Page";

/** Avisa, em qualquer tela, que saiu uma versão nova. Nada é instalado sem o clique. */
export function UpdateNotice() {
  const [found, setFound] = useState<{ version: string; local: boolean }>();
  const [installing, setInstalling] = useState(false);
  const [failure, setFailure] = useState<string>();
  useEffect(() => {
    // Sem internet ou sem release, a Arcádia só não avisa. A falha vai para o registro.
    api.getSettings()
      .then((settings) => (settings.noUpdateCheck ? null : api.checkUpdate()))
      .then(
        (update) => setFound(update ?? undefined),
        () => {},
      );
  }, []);
  if (!found) return null;
  const { version, local } = found;

  function install() {
    setInstalling(true);
    setFailure(undefined);
    api.installUpdate().then(
      () => setInstalling(false),
      (e) => {
        setInstalling(false);
        setFailure(String(e));
      },
    );
  }

  return (
    <div role="status" className="flex flex-wrap items-baseline gap-x-5 bg-panel px-8 py-3">
      {installing ? (
        <span>
          {local
            ? t("Instalando a build de teste. A Arcádia fecha e abre de novo sozinha.")
            : t("Baixando a versão {version}. A Arcádia fecha e abre de novo sozinha.", { version })}
        </span>
      ) : (
        <>
          <span>
            {local
              ? t("Há uma build de teste nova ({version}).", { version })
              : t("A versão {version} da Arcádia saiu.", { version })}
          </span>
          <TextButton onClick={install}>{t("Atualizar agora")}</TextButton>
          {!local && (
            <TextButton onClick={() => void api.openReleaseNotes().catch((e) => setFailure(String(e)))}>
              {t("O que mudou")}
            </TextButton>
          )}
          <TextButton onClick={() => setFound(undefined)}>{t("Depois")}</TextButton>
        </>
      )}
      {failure && <ErrorText>{failure}</ErrorText>}
    </div>
  );
}
