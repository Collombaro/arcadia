import { useCallback, useEffect } from "react";
import { ErrorText, Page, Section, TextButton } from "../components/Page";
import { ManualSection } from "../components/ManualSection";
import { StoreRow } from "../components/StoreRow";
import { UnofficialNotice } from "../components/UnofficialNotice";
import { MetadataSection } from "../components/MetadataSection";
import { NexusSection } from "../components/NexusSection";
import { api, type LibrarySummary } from "../lib/api";
import { day } from "../lib/format";
import { t } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { useAction } from "../lib/useAction";
import { useQuery } from "../lib/useQuery";

interface Props {
  summary?: LibrarySummary;
  error?: string;
  /** Muda quando a biblioteca muda no banco. */
  revision: number;
}

export function IntegrationsPage({ summary, error, revision }: Props) {
  // Jogos avulsos não são uma loja para conectar: têm o formulário deles.
  const stores = summary?.stores.filter((s) => s.store !== "manual") ?? [];
  const connected = stores.filter((s) => s.connected);
  const available = stores.filter((s) => !s.connected);
  const manual = summary?.stores.find((s) => s.store === "manual");
  return (
    <Page title={t("Integrações")}>
      {error && <ErrorText>{t("Não foi possível carregar as integrações: {error}", { error })}</ErrorText>}
      {connected.length > 0 && (
        <Section title={t("Conectadas")} hint={t("Cada loja conectada tem uma aba no topo.")}>
          {connected.map((status) => (
            <StoreRow key={status.store} status={status} />
          ))}
          {connected.length > 1 && (
            <TextButton
              onClick={() => void api.syncLibrary(null)}
              disabled={connected.some((s) => s.busy)}
            >
              {t("Sincronizar todas")}
            </TextButton>
          )}
        </Section>
      )}
      {available.length > 0 && (
        <Section
          title={t("Disponíveis")}
          hint={t("Clique em Conectar e entre na sua conta na página da própria loja. A Arcádia nunca vê a sua senha.")}
        >
          <UnofficialNotice />
          {available.map((status) => (
            <StoreRow key={status.store} status={status} />
          ))}
        </Section>
      )}
      <ManualSection games={manual?.games ?? 0} />
      <MetadataSection />
      <NexusSection />
      <RemovedSection key={revision} />
    </Page>
  );
}

/** O que uma loja deixou de listar. */
function RemovedSection() {
  const { data, error, reload } = useQuery(useCallback(() => api.removed(), []));
  const { failure, run } = useAction(reload);
  // Ver a lista já conta como avisado.
  useEffect(() => {
    if (data?.some((item) => !item.seen)) void api.markRemovedSeen();
  }, [data]);
  if (!data?.length) return error ? <ErrorText>{error}</ErrorText> : null;
  return (
    <Section title={t("Saíram da biblioteca")} hint={t("O que uma loja deixou de listar na sua conta.")}>
      {failure && <ErrorText>{failure}</ErrorText>}
      <ul className="text-narrow text-sm">
        {data.map((item) => (
          <li key={item.id} className="flex justify-between gap-6 border-t border-line py-1 first:border-t-0">
            <span>
              {!item.seen && <strong>{t("Novo:")} </strong>}
              {item.title}
              <span className="text-soft">
                {" "}
                ({STORE_NAME[item.store]}, {day(item.removedAt)})
              </span>
            </span>
            <TextButton onClick={() => run(api.forgetRemoved(item.id))}>{t("Tirar da lista")}</TextButton>
          </li>
        ))}
      </ul>
    </Section>
  );
}
