import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { ConnectForm, Field, OpenLink } from "./ConnectForm";
import { t } from "../lib/i18n";

/** Alternativa à janela de login: a chave da Web API da própria conta, que não vence. */
export function SteamForm({ onClose }: { onClose: () => void }) {
  const [key, setKey] = useState("");
  const [profile, setProfile] = useState("");
  const [detected, setDetected] = useState<string>();

  useEffect(() => {
    api.detectSteam().then(
      (account) => {
        if (!account) return;
        setDetected(account.name);
        setProfile((current) => current || account.id);
      },
      // Sem a Steam instalada, a pessoa preenche o perfil à mão.
      () => {},
    );
  }, []);

  return (
    <ConnectForm
      ready={Boolean(key.trim() && profile.trim())}
      onSubmit={() => api.connectSteam(key, profile)}
      onClose={onClose}
    >
      <p>
        {t("Crie a sua chave na página da Steam e cole aqui. No campo do domínio, escreva")}{" "}
        <span className="select-text">localhost</span>.
      </p>
      <p className="mt-1">
        <OpenLink open={api.openSteamKeyPage}>{t("Abrir a página da chave")}</OpenLink>
      </p>
      <Field
        label={t("Chave da Web API")}
        hint={t("Fica no cofre do Windows.")}
        type="password"
        value={key}
        onChange={(e) => setKey(e.target.value)}
        autoFocus
      />
      <Field
        label={t("Seu perfil")}
        hint={
          detected
            ? t("Preenchido com {detected}, a conta aberta na Steam deste PC.", { detected })
            : t("Endereço do perfil ou SteamID64.")
        }
        value={profile}
        onChange={(e) => setProfile(e.target.value)}
      />
    </ConnectForm>
  );
}
