import { useState } from "react";
import { api, type StoreStatus } from "../lib/api";
import { t } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { Fixable } from "./Page";

/** Avisa, em qualquer tela, que uma loja pede login de novo. */
export function LoginNotice({ stores }: { stores: StoreStatus[] }) {
  const [failure, setFailure] = useState<string>();
  // Sem internet, entrar de novo não resolve.
  const waiting = navigator.onLine ? stores.filter((s) => s.connected && s.fix === "login") : [];
  if (waiting.length === 0) return null;
  return (
    <div className="bg-panel px-8 pt-4">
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
