import { useCallback, useEffect, useRef, useState } from "react";
import { api, onPrChanged, type PrState } from "../lib/api";
import { t } from "../lib/i18n";
import { ErrorText, TextButton } from "./Page";

const UNAVAILABLE: PrState = {
  available: false,
  configured: false,
  running: null,
  recreated: false,
  login: "out",
  loginCode: null,
  error: null,
  build: null,
};

/** O estado de "Testar um PR". Relido a cada 2 s só enquanto há algo que o usuário
 * pediu em andamento, e quando o app avisa que mudou. */
export function usePr() {
  const [state, setState] = useState<PrState>();
  const latest = useRef(0);
  const reload = useCallback(() => {
    const id = ++latest.current;
    return api.prState().then(
      (next) => {
        if (id === latest.current) setState(next);
      },
      () => setState((previous) => previous ?? UNAVAILABLE),
    );
  }, []);
  useEffect(() => void reload(), [reload]);
  useEffect(() => onPrChanged(() => void reload()), [reload]);

  const phase = state?.build?.phase;
  const preparing = !state?.build?.auto && (phase === "building" || phase === "downloading");
  const polling = !!state?.available && (state.login === "waiting" || preparing);
  useEffect(() => {
    if (!polling) return;
    let stopped = false;
    let timer: number;
    // Uma leitura de cada vez: a próxima só é marcada quando a anterior responde.
    const next = () => {
      timer = window.setTimeout(() => void reload().then(() => stopped || next()), 2000);
    };
    next();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  }, [polling, reload]);

  return { state, reload };
}

/** Uma ação por vez: fica ocupada até o estado ser relido, para o clique duplo não repetir o pedido. */
export function usePrAction(reload: () => Promise<void>) {
  const [failure, setFailure] = useState<string>();
  const [busy, setBusy] = useState(false);
  const locked = useRef(false);
  function run(action: () => Promise<unknown>) {
    if (locked.current) return;
    locked.current = true;
    setBusy(true);
    setFailure(undefined);
    void action()
      .catch((e) => setFailure(String(e)))
      .then(reload)
      .finally(() => {
        locked.current = false;
        setBusy(false);
      });
  }
  return { failure, busy, run };
}

/** Avisa, em qualquer tela, da build de um PR: a que está sendo preparada ou a que está rodando. */
export function PrNotice({ state, reload }: { state?: PrState; reload: () => Promise<void> }) {
  const [later, setLater] = useState(false);
  const [developLater, setDevelopLater] = useState(false);
  const { failure, busy, run } = usePrAction(reload);
  if (!state?.available) return null;
  const { running } = state;
  // O que o app prepara sozinho só aparece quando fica pronto ou falha.
  const silent = state.build?.auto && (state.build.phase === "building" || state.build.phase === "downloading");
  const build = silent ? null : state.build;
  const button = (label: string, action: () => Promise<unknown>) => (
    <TextButton disabled={busy} onClick={() => run(action)}>
      {label}
    </TextButton>
  );
  let content;
  let error = failure;

  if (running !== null && !build) {
    if (later) return null;
    content = (
      <>
        <span>{t("Você está testando o PR {number}.", { number: running })}</span>
        {state.recreated && <span>{t("Este PR mudou o banco, e a cópia foi refeita a partir da sua Arcádia Teste.")}</span>}
        {state.login === "in" && button(t("Instalar de novo"), () => api.testPr(running, null))}
        {button(t("Voltar para a develop"), api.returnToDevelop)}
        <TextButton onClick={() => setLater(true)}>{t("Depois")}</TextButton>
      </>
    );
  } else if (build) {
    const { number } = build;
    if (build.phase === "building") {
      content = (
        <>
          <span>
            {number === 0
              ? t("O GitHub está compilando a develop. Pode levar alguns minutos.")
              : t("O GitHub está compilando o PR {number}. Pode levar alguns minutos.", { number })}
          </span>
          {button(t("Cancelar"), api.cancelPrBuild)}
        </>
      );
    } else if (build.phase === "downloading") {
      content = (
        <span>
          {number === 0
            ? t("Baixando a build da develop. A Arcádia fecha e abre de novo sozinha.")
            : t("Baixando a build do PR {number}. A Arcádia fecha e abre de novo sozinha.", { number })}
        </span>
      );
    } else if (build.phase === "ready" && build.auto) {
      if (developLater) return null;
      error = failure ?? build.error ?? undefined;
      content = (
        <>
          <span>{t("Develop nova pronta.")}</span>
          {button(t("Instalar"), api.installPrBuild)}
          <TextButton onClick={() => setDevelopLater(true)}>{t("Depois")}</TextButton>
        </>
      );
    } else if (build.phase === "ready") {
      error = failure ?? build.error ?? undefined;
      content = (
        <>
          <span>
            {number === 0 ? t("A build da develop está pronta.") : t("A build do PR {number} está pronta.", { number })}
          </span>
          {button(t("Instalar agora"), api.installPrBuild)}
          {button(t("Cancelar"), api.cancelPrBuild)}
        </>
      );
    } else {
      content = (
        <>
          <span role="alert" className="text-danger select-text">
            {build.error}
          </span>
          {button(t("Ver no GitHub"), () => api.openGithub("run", number))}
          {button(t("Fechar"), api.cancelPrBuild)}
        </>
      );
    }
  } else {
    return null;
  }

  return (
    <div role="status" className="flex flex-wrap items-baseline gap-x-5 strip px-8 py-3">
      {content}
      {error && (
        <div className="w-full">
          <ErrorText>{error}</ErrorText>
        </div>
      )}
    </div>
  );
}
