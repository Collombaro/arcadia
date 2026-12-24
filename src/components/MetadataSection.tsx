import { useCallback, useEffect, useState } from "react";
import { api, onLibraryChanged } from "../lib/api";
import { useQuery } from "../lib/useQuery";
import { ConnectForm, Field } from "./ConnectForm";
import { ErrorText, Section, TextButton } from "./Page";
import { t } from "../lib/i18n";

/** Gêneros, anos e capas. O IGDB já vem ligado quando esta versão tem um servidor. */
export function MetadataSection() {
  const load = useCallback(() => api.metadataStatus(), []);
  const { data, error, reload } = useQuery(load);
  const [open, setOpen] = useState(false);
  const [failure, setFailure] = useState<string>();
  useEffect(() => onLibraryChanged(reload), [reload]);

  function run(action: Promise<unknown>) {
    setFailure(undefined);
    action.then(reload, (e) => setFailure(String(e)));
  }

  const problem = failure ?? error ?? data?.error;
  return (
    <Section
      title={t("Capas e informações")}
      hint={t("Opcional. Completa gêneros, anos e capas, e ajuda a juntar versões do mesmo jogo.")}
    >
      {problem && <ErrorText>{problem}</ErrorText>}
      <Service
        name="IGDB"
        connected={data?.igdb}
        detail={
          data?.running
            ? t("Buscando informações: {done} de {total}", { done: data.done, total: data.total })
            : data?.igdb && !data.igdbOwn
              ? t("Gêneros, anos e edições. O nome e o código dos seus jogos passam pelo servidor da Arcádia.")
              : t("Gêneros, anos e edições. Usa um app criado na sua conta da Twitch.")
        }
      >
        {data?.igdb && (
          <TextButton onClick={() => run(api.refreshMetadata())} disabled={data.running}>
            {t("Atualizar")}
          </TextButton>
        )}
        {data?.igdbOwn ? (
          <TextButton onClick={() => run(api.removeIgdb())}>{t("Remover chaves")}</TextButton>
        ) : (
          <TextButton onClick={() => setOpen(true)}>
            {data?.igdb ? t("Usar minhas chaves") : t("Adicionar chaves")}
          </TextButton>
        )}
      </Service>
      {open && <IgdbForm onClose={() => (setOpen(false), reload())} />}
    </Section>
  );
}

function Service(props: {
  name: string;
  connected?: boolean;
  detail: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex items-baseline justify-between gap-6 pb-5">
      <div className="min-w-0">
        <div className="font-medium">
          {props.name}
          {props.connected && <span className="font-normal text-soft">{t(", ligado")}</span>}
        </div>
        <div className="text-narrow text-sm text-soft">{props.detail}</div>
      </div>
      <div className="flex shrink-0 gap-5">{props.children}</div>
    </div>
  );
}

function IgdbForm({ onClose }: { onClose: () => void }) {
  const [id, setId] = useState("");
  const [secret, setSecret] = useState("");
  return (
    <ConnectForm ready={Boolean(id.trim() && secret.trim())} onSubmit={() => api.saveIgdb(id, secret)} onClose={onClose}>
      <p>{t("Em dev.twitch.tv/console, abra o seu app e copie os dois valores.")}</p>
      <Field label="Client ID" hint={t("Fica no cofre do Windows.")} value={id} autoFocus onChange={(e) => setId(e.target.value)} />
      <Field label="Client Secret" hint={t("Também só no cofre do Windows.")} type="password" value={secret} onChange={(e) => setSecret(e.target.value)} />
    </ConnectForm>
  );
}
