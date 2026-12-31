import { useState } from "react";
import { api, type Store, type StoreStatus } from "../lib/api";
import { t } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { Fixable, TextButton } from "./Page";

/** Avisa, em qualquer tela, que uma loja pede login de novo. */
export function LoginNotice({ stores }: { stores: StoreStatus[] }) {
  const [failure, setFailure] = useState<string>();
  // Sem internet, entrar de novo não resolve.
  const waiting = navigator.onLine ? stores.filter((s) => s.connected && s.fix === "login") : [];
  if (waiting.length === 0) return null;
  return (
    <div className="strip px-8 pt-4">
      {waiting.map(({ store, busy }) => (
        <Fixable
          key={store}
          message={failure ?? t("A {nome} pede que você entre de novo. Os seus jogos continuam aqui, só não atualizam.", { nome: STORE_NAME[store] })}
          label={t("Entrar de novo")}
          disabled={busy}
          onFix={() => {
            setFailure(undefined);
            api.connectStore(store).catch((e) => setFailure(String(e)));
          }}
        />
      ))}
    </div>
  );
}

/** Avisa, em qualquer tela, que não deu para ler os instalados de uma loja. */
export function UnreadNotice(props: { stores: StoreStatus[]; onGames: (store: Store) => void; onReport: () => void }) {
  const [closed, setClosed] = useState<Store[]>([]);
  const broken = props.stores.filter((s) => s.connected && s.unread === "broken").map((s) => s.store);
  // Fechado vale até a situação mudar.
  if (props.stores.length > 0 && closed.some((store) => !broken.includes(store))) {
    setClosed(closed.filter((store) => broken.includes(store)));
  }
  const shown = broken.filter((store) => !closed.includes(store));
  if (shown.length === 0) return null;
  return (
    <div className="strip px-8 pt-4">
      {shown.map((store) => (
        <div key={store} role="alert" className="flex flex-wrap items-baseline gap-x-5 gap-y-1 pb-4 text-sm">
          <span className="text-danger select-text">
            {t("Não consegui ler os jogos instalados da {nome}. Alguns podem aparecer como não instalados.", { nome: STORE_NAME[store] })}
          </span>
          <TextButton onClick={() => props.onGames(store)}>{t("Ver os jogos")}</TextButton>
          <TextButton onClick={props.onReport}>{t("Relatar um problema")}</TextButton>
          <TextButton onClick={() => setClosed([...closed, store])}>{t("Fechar")}</TextButton>
        </div>
      ))}
    </div>
  );
}
