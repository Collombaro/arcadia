import { useState } from "react";
import { api } from "../lib/api";
import { ConnectForm, Field, OpenLink } from "./ConnectForm";
import { t } from "../lib/i18n";

/** Alternativa à janela de login: entrar pelo navegador e colar o que ele mostra. */
export function EpicForm({ onClose }: { onClose: () => void }) {
  const [code, setCode] = useState("");
  return (
    <ConnectForm ready={Boolean(code.trim())} onSubmit={() => api.connectEpic(code)} onClose={onClose}>
      <p>
        {t("Entre na Epic pelo seu navegador. No fim aparece uma página só com texto: copie tudo (Ctrl+A, Ctrl+C) e cole aqui.")}
      </p>
      <div className="mt-1">
        <OpenLink open={api.openEpicLogin}>{t("Abrir o login da Epic no navegador")}</OpenLink>
      </div>
      <Field
        label={t("Texto da página")}
        hint={t("Vale por poucos minutos e só uma vez. Não mostre a ninguém.")}
        type="password"
        value={code}
        onChange={(e) => setCode(e.target.value)}
        autoFocus
      />
    </ConnectForm>
  );
}
