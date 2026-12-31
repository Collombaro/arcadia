import { useState, type ReactNode } from "react";
import { api, type Store, type StoreStatus } from "../lib/api";
import { syncedAt } from "../lib/format";
import { t } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { EpicForm } from "./EpicForm";
import { ErrorText, TextButton } from "./Page";
import { SteamForm } from "./SteamForm";

/** Outro jeito de conectar. Só aparece se a janela de login falhar. */
export const ALTERNATIVE: Partial<Record<Store, string>> = {
  steam: t("Usar chave"),
  epic: t("Usar o navegador"),
};

/** Uma loja em Integrações: conectar, sincronizar e o que deu errado. */
export function StoreRow({ status, prominent }: { status: StoreStatus; /** Conectar é o que se espera aqui. */ prominent?: boolean }) {
  const { store, connected, busy } = status;
  const [error, setError] = useState<string>();
  const [form, setForm] = useState(false);
  const [confirming, setConfirming] = useState(false);

  function run(action: Promise<unknown>) {
    setError(undefined);
    action.catch((e) => setError(String(e)));
  }

  const connect = () => run(api.connectStore(store));
  const alternative = ALTERNATIVE[store];
  const alternativeButton = alternative && (
    <TextButton onClick={() => setForm(true)} disabled={busy}>
      {alternative}
    </TextButton>
  );

  const problem = error ?? status.error;
  return (
    <div className="pb-6">
      <div className="flex items-baseline justify-between gap-6">
        <div className="min-w-0">
          <div className="font-medium">{STORE_NAME[store]}</div>
          <div className="text-narrow text-sm text-soft">{describe(status)}</div>
        </div>
        <div className="flex shrink-0 gap-5">
          {!connected && !form && (
            <>
              {problem && !busy && alternativeButton}
              {busy ? (
                <LoginControls />
              ) : prominent ? (
                <button type="button" onClick={connect} className="primary px-5 py-1.5">
                  {t("Conectar")}
                </button>
              ) : (
                <TextButton onClick={connect}>{t("Conectar")}</TextButton>
              )}
            </>
          )}
          {connected && !confirming && !form && (
            <>
              {problem && status.fix !== "retry" && (
                <>
                  {alternativeButton}
                  <TextButton onClick={connect} disabled={busy}>
                    {status.fix === "login" ? t("Entrar de novo") : t("Conectar de novo")}
                  </TextButton>
                </>
              )}
              <TextButton onClick={() => run(api.syncLibrary(store))} disabled={busy}>
                {busy ? t("Sincronizando") : status.fix === "retry" ? t("Tentar de novo") : t("Sincronizar")}
              </TextButton>
              <TextButton onClick={() => setConfirming(true)} disabled={busy}>
                {t("Desconectar")}
              </TextButton>
            </>
          )}
        </div>
      </div>
      {confirming && (
        <Confirm
          store={store}
          onCancel={() => setConfirming(false)}
          onConfirm={() => {
            setConfirming(false);
            run(api.disconnectStore(store));
          }}
        />
      )}
      {form && store === "steam" && <SteamForm onClose={() => setForm(false)} />}
      {form && store === "epic" && <EpicForm onClose={() => setForm(false)} />}
      {connected && status.unread === "broken" && (
        <div className="pt-2">
          <ErrorText>{unreadText(store, status.unread)}</ErrorText>
        </div>
      )}
      {connected && status.unread === "missing" && <p className="pt-2 text-sm text-soft">{unreadText(store, status.unread)}</p>}
      {problem && !form && !busy && (
        <div className="pt-2">
          <ErrorText>{problem}</ErrorText>
        </div>
      )}
    </div>
  );
}

/** A janela de login se perde atrás das outras: dá para trazer de volta ou desistir. */
export function LoginControls() {
  return (
    <>
      <TextButton onClick={() => void api.showLogin()}>{t("Mostrar a janela")}</TextButton>
      <TextButton onClick={() => void api.cancelLogin()}>{t("Cancelar")}</TextButton>
    </>
  );
}

function unreadText(store: Store, unread: "broken" | "missing") {
  const nome = STORE_NAME[store];
  if (unread === "broken") {
    const text = t("Não consegui ler os jogos instalados da {nome}. Alguns podem aparecer como não instalados.", { nome });
    return store === "steam" ? `${text} ${t("Abra a Steam uma vez e volte aqui.")}` : text;
  }
  if (store === "steam") {
    return `${t("Não achei a lista de jogos instalados da {nome} neste PC.", { nome })} ${t("Abra a Steam uma vez e volte aqui.")}`;
  }
  return t("Não achei a lista de jogos instalados da {nome} neste PC. Se você tem jogos dela baixados, abra o jogo na Arcádia e aponte a pasta.", { nome });
}

function describe({ connected, busy, username, games, lastSyncAt }: StoreStatus): ReactNode {
  if (!connected) return busy ? t("Entre na sua conta pela janela que abriu.") : null;
  const parts = [username, `${games} ${games === 1 ? t("jogo") : t("jogos")}`];
  if (lastSyncAt) parts.push(t("sincronizado {lastSyncAt}", { lastSyncAt: syncedAt(lastSyncAt) }));
  return parts.filter(Boolean).join(", ");
}

function Confirm(props: { store: Store; onConfirm: () => void; onCancel: () => void }) {
  return (
    <div className="mt-2 flex items-baseline justify-between gap-6 well px-4 py-3">
      <p>{t("Os jogos da {nome} saem da Arcádia. Nada é desinstalado.", { nome: STORE_NAME[props.store] })}</p>
      <div className="flex shrink-0 gap-5">
        <TextButton onClick={props.onConfirm}>{t("Desconectar")}</TextButton>
        <TextButton onClick={props.onCancel}>{t("Cancelar")}</TextButton>
      </div>
    </div>
  );
}
