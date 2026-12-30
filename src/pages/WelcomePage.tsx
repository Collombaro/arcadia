import { useCallback, useState } from "react";
import { EpicForm } from "../components/EpicForm";
import { ErrorText, TextButton } from "../components/Page";
import { SteamForm } from "../components/SteamForm";
import { ALTERNATIVE, LoginControls, StoreRow } from "../components/StoreRow";
import { UnofficialNotice } from "../components/UnofficialNotice";
import { api, type FoundStore, type LibrarySummary, type Store, type StoreStatus } from "../lib/api";
import { t } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { useQuery } from "../lib/useQuery";

/** Primeira abertura: conecta uma a uma as lojas que já estão no PC. */
export function WelcomePage({ summary, onDone }: { summary: LibrarySummary; onDone: () => void }) {
  const load = useCallback(() => api.detectStores(), []);
  const { data, error } = useQuery(load);
  const [skipped, setSkipped] = useState<Store[]>([]);
  // Sem a detecção, a pessoa escolhe na lista completa.
  const found = data ?? (error ? [] : undefined);
  if (!found) return null;

  const status = (store: Store) => summary.stores.find((s) => s.store === store);
  const next = found.find(({ store }) => !status(store)?.connected && !skipped.includes(store));
  const others = summary.stores.filter((s) => s.store !== "manual" && !found.some((f) => f.store === s.store));

  return (
    <div className="sheet m-(--inset) max-w-3xl px-gutter pt-16 pb-12">
      {next ? (
        <ConnectStep
          key={next.store}
          found={next}
          status={status(next.store)}
          position={found.indexOf(next) + 1}
          total={found.length}
          onSkip={() => setSkipped([...skipped, next.store])}
        />
      ) : (
        <LastStep
          summary={summary}
          others={[...others, ...summary.stores.filter((s) => skipped.includes(s.store))]}
          nothingFound={found.length === 0}
          onDone={onDone}
        />
      )}
      {next && (
        <ol className="mt-12 border-t border-line">
          {found.map(({ store }) => (
            <li key={store} className="flex justify-between gap-6 border-b border-line py-2">
              <span className={store === next.store ? "font-semibold" : "text-soft"}>{STORE_NAME[store]}</span>
              <span className="text-narrow text-soft">
                {store === next.store ? t("agora") : progress(status(store), skipped.includes(store))}
              </span>
            </li>
          ))}
        </ol>
      )}
      {next && (
        <p className="mt-6">
          <TextButton onClick={onDone}>{t("Pular tudo e ir para a biblioteca")}</TextButton>
        </p>
      )}
    </div>
  );
}

function progress(status: StoreStatus | undefined, skipped: boolean): string {
  if (!status?.connected) return skipped ? t("pulada") : t("depois");
  if (status.busy) return t("conectada, buscando os jogos");
  return `${t("conectada")}, ${status.games} ${status.games === 1 ? t("jogo") : t("jogos")}`;
}

const TITLE = "title-wide text-[clamp(2rem,3.6vw,3.5rem)] leading-none text-balance";
const PRIMARY = "primary px-6 py-2.5";

function ConnectStep(props: {
  found: FoundStore;
  status?: StoreStatus;
  position: number;
  total: number;
  onSkip: () => void;
}) {
  const { store, installed } = props.found;
  const name = STORE_NAME[store];
  const [error, setError] = useState<string>();
  const [form, setForm] = useState(false);
  const busy = !!props.status?.busy;
  const alternative = ALTERNATIVE[store];

  function connect() {
    setError(undefined);
    api.connectStore(store).catch((e) => setError(String(e)));
  }

  return (
    <section>
      <p className="text-soft">
        {props.total > 1
          ? t("Loja {position} de {total}", { position: props.position, total: props.total })
          : t("Achei uma loja neste PC")}
      </p>
      <h1 className={`mt-2 ${TITLE}`}>{t("Conecte a {nome}", { nome: name })}</h1>
      <p className="mt-4 max-w-md text-soft">
        {installed > 0 &&
          (installed === 1
            ? t("Ela tem 1 jogo instalado aqui.")
            : t("Ela tem {installed} jogos instalados aqui.", { installed })) + " "}
        {t("O login é na página da própria loja. A Arcádia nunca vê a sua senha.")}
      </p>
      <UnofficialNotice />
      {!form && (
        <div className="mt-6 flex flex-wrap items-center gap-x-5 gap-y-2">
          <button type="button" onClick={connect} disabled={busy} className={PRIMARY}>
            {busy ? t("Entre pela janela que abriu") : t("Conectar")}
          </button>
          {busy ? <LoginControls /> : <TextButton onClick={props.onSkip}>{t("Pular esta")}</TextButton>}
          {error && !busy && alternative && <TextButton onClick={() => setForm(true)}>{alternative}</TextButton>}
        </div>
      )}
      {error && !form && !busy && (
        <div className="pt-4">
          <ErrorText>{error}</ErrorText>
        </div>
      )}
      {form && store === "steam" && <SteamForm onClose={() => setForm(false)} />}
      {form && store === "epic" && <EpicForm onClose={() => setForm(false)} />}
    </section>
  );
}

function LastStep(props: {
  summary: LibrarySummary;
  others: StoreStatus[];
  nothingFound: boolean;
  onDone: () => void;
}) {
  const connected = props.summary.stores.some((s) => s.connected);
  return (
    <section>
      <h1 className={TITLE}>
        {props.nothingFound ? t("Qual loja você usa?") : t("Usa mais alguma loja?")}
      </h1>
      <p className="mt-4 max-w-md text-soft">
        {props.nothingFound
          ? t("Conecte só as que você usa. Cada uma vira uma aba, e os jogos de todas aparecem juntos.")
          : t("Dá para conectar mesmo sem o programa dela neste PC, agora ou depois, em Integrações.")}
      </p>
      <UnofficialNotice />
      <div className="mt-8 border-t border-line pt-4">
        {props.others.map((status) => (
          <StoreRow key={status.store} status={status} prominent={!connected} />
        ))}
      </div>
      {connected ? (
        <button type="button" onClick={props.onDone} className={PRIMARY}>
          {t("Ver a biblioteca")}
        </button>
      ) : (
        <TextButton onClick={props.onDone}>{t("Deixar para depois")}</TextButton>
      )}
    </section>
  );
}
