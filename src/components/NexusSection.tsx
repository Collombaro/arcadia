import { useCallback, useState } from "react";
import { api } from "../lib/api";
import { t } from "../lib/i18n";
import { useAction } from "../lib/useAction";
import { useQuery } from "../lib/useQuery";
import { ConnectForm, Field, OpenLink } from "./ConnectForm";
import { ErrorText, Row, Section, TextButton } from "./Page";

/** A conta do Nexus Mods e quem recebe os downloads do site. */
export function NexusSection() {
  const { data, error, reload } = useQuery(useCallback(() => api.nexusStatus(), []));
  const { failure, busy, run } = useAction(reload);
  const [open, setOpen] = useState(false);
  if (data && !data.available) return null;
  const { name, premium, handler } = data ?? {};
  const problem = failure ?? error;
  return (
    <Section
      title={t("Mods do Nexus")}
      hint={t("Baixe mods pelo botão Mod Manager Download do site. A Arcádia guarda os arquivos numa pasta por jogo.")}
    >
      {problem && <ErrorText>{problem}</ErrorText>}
      <Row
        label="Nexus Mods"
        detail={
          !name
            ? t("Usa a sua chave pessoal do Nexus.")
            : premium
              ? t("Conectado como {name}, conta Premium", { name })
              : t("Conectado como {name}", { name })
        }
      >
        {name ? (
          <TextButton disabled={busy} onClick={() => run(api.disconnectNexus())}>{t("Desconectar")}</TextButton>
        ) : (
          <TextButton onClick={() => setOpen(true)}>{t("Conectar")}</TextButton>
        )}
      </Row>
      {name && handler && (
        <label className="flex items-baseline gap-3 pb-2">
          <input
            type="checkbox"
            disabled={busy}
            checked={handler.ours}
            onChange={(e) => run(api.receiveNexusLinks(e.target.checked))}
          />
          <span>
            {t("Abrir na Arcádia os downloads do Nexus")}
            {handler.other && (
              <span className="block text-sm text-soft">
                {t("Hoje quem recebe é o {other}. Se você desligar depois, ele volta a receber.", { other: handler.other })}
              </span>
            )}
          </span>
        </label>
      )}
      {open && !name && <KeyForm onClose={() => (setOpen(false), reload())} />}
    </Section>
  );
}

function KeyForm({ onClose }: { onClose: () => void }) {
  const [key, setKey] = useState("");
  return (
    <ConnectForm ready={Boolean(key.trim())} onSubmit={() => api.connectNexus(key)} onClose={onClose}>
      <p className="pb-2">{t("Copie a chave pessoal (Personal API Key), que fica no fim da página de chaves do Nexus.")}</p>
      <OpenLink open={api.openNexusKeys}>{t("Abrir a página de chaves")}</OpenLink>
      <Field label={t("Chave pessoal")} hint={t("Fica no cofre do Windows.")} type="password" value={key} autoFocus onChange={(e) => setKey(e.target.value)} />
    </ConnectForm>
  );
}
