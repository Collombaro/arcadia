import { useCallback, useEffect, useState } from "react";
import { ErrorText, Page, TextButton } from "../components/Page";
import { usePrAction } from "../components/PrNotice";
import { api, type PrState } from "../lib/api";
import { syncedAt } from "../lib/format";
import { t } from "../lib/i18n";
import { useQuery } from "../lib/useQuery";

/** `0` e 40 zeros pedem a develop mais nova. */
const DEVELOP_SHA = "0".repeat(40);

interface Props {
  state: PrState;
  reload: () => Promise<void>;
}

/** Instala na Arcádia Teste a build de um PR do mantenedor. */
export function PullRequestsPage({ state, reload }: Props) {
  return (
    <Page title={t("Testar um PR")}>
      <div className="mt-8">
        <Content state={state} reload={reload} />
      </div>
    </Page>
  );
}

function Content({ state, reload }: Props) {
  const { failure, busy, run } = usePrAction(reload);
  const [copied, setCopied] = useState<string>();

  const { running } = state;
  const error = failure ?? state.error;
  const phase = state.build?.phase;
  // O que o app prepara sozinho não trava os botões.
  const auto = !!state.build?.auto;
  const inProgress = !auto && phase !== undefined && phase !== "failed";
  const code = state.loginCode ?? "";
  const loginCode = (
    <>
      <p className="font-mono text-4xl select-all">{code}</p>
      <p className="mt-3 pb-4 text-soft">{t("Cole o código na página do GitHub. Esta tela muda sozinha.")}</p>
      {failure && <ErrorText>{failure}</ErrorText>}
      <div className="flex flex-wrap gap-x-5">
        <TextButton onClick={() => run(() => navigator.clipboard.writeText(code).then(() => setCopied(code)))}>
          {copied === code ? t("Código copiado") : t("Copiar o código")}
        </TextButton>
        <TextButton onClick={() => run(() => api.openGithub("login", 0))}>{t("Abrir o GitHub")}</TextButton>
        <TextButton onClick={() => run(api.prLogout)}>{t("Cancelar")}</TextButton>
      </div>
    </>
  );

  if (running !== null) {
    return (
      <>
        <p>{t("Você está testando o PR {number}.", { number: running })}</p>
        <p className="mt-2 pb-4 text-soft">
          {t("O que você mudar aqui não aparece na develop. Jogos e mods instalados continuam no PC.")}
        </p>
        {state.configured && (
          <p className="pb-4 text-soft">
            {t("Instalar de novo compila a versão mais nova deste PR. Pode levar alguns minutos.")}
          </p>
        )}
        {state.login === "waiting" ? (
          loginCode
        ) : (
          <>
            {error && <ErrorText>{error}</ErrorText>}
            <div className="flex flex-wrap items-baseline gap-x-5 gap-y-2">
              <button type="button" disabled={busy} onClick={() => run(api.returnToDevelop)} className="primary px-5 py-1.5">
                {t("Voltar para a develop")}
              </button>
              {state.login === "in" && (
                <TextButton onClick={() => run(() => api.testPr(running, null))} disabled={busy || inProgress}>
                  {t("Instalar de novo")}
                </TextButton>
              )}
              {state.login === "out" && state.configured && (
                <TextButton onClick={() => run(api.prLogin)} disabled={busy}>
                  {t("Entrar com o GitHub")}
                </TextButton>
              )}
            </div>
          </>
        )}
      </>
    );
  }

  if (!state.configured) {
    return (
      <>
        <p>{t("Falta cadastrar a Arcádia Teste no GitHub.")}</p>
        <p className="mt-2 text-soft">{t("Mande ao Claude o Client ID do cadastro. Depois disso, o login aparece aqui.")}</p>
      </>
    );
  }

  if (state.login === "out") {
    return (
      <>
        <p className="pb-4 text-soft">
          {t("Entre com o GitHub para ver os seus PRs abertos para a develop e instalar a build de um deles.")}
        </p>
        {error && <ErrorText>{error}</ErrorText>}
        <button type="button" disabled={busy} onClick={() => run(api.prLogin)} className="primary px-5 py-1.5">
          {t("Entrar com o GitHub")}
        </button>
      </>
    );
  }

  if (state.login === "waiting") return loginCode;

  return (
    <List
      reload={reload}
      failure={failure}
      busy={busy}
      preparing={!auto && (phase === "building" || phase === "downloading")}
      run={run}
    />
  );
}

function List(props: {
  reload: () => Promise<void>;
  failure?: string;
  busy: boolean;
  /** Há uma build em andamento. */
  preparing: boolean;
  run: (action: () => Promise<unknown>) => void;
}) {
  const { data, error, loading, reload } = useQuery(useCallback(() => api.listPrs(), []));
  const { reload: reloadState, busy, run } = props;
  const locked = busy || props.preparing;
  // A falha pode ter encerrado o login.
  useEffect(() => {
    if (error) void reloadState();
  }, [error, reloadState]);
  const message = props.failure ?? error;

  return (
    <>
      <div className="flex flex-wrap gap-x-5 pb-4 text-sm">
        <TextButton onClick={reload} disabled={loading}>
          {t("Atualizar a lista")}
        </TextButton>
        <TextButton onClick={() => run(api.prLogout)} disabled={busy}>
          {t("Sair do GitHub")}
        </TextButton>
      </div>
      {message && <ErrorText>{message}</ErrorText>}
      <ul>
        <li className="flex flex-wrap items-baseline justify-between gap-x-6 gap-y-1 border-t border-line py-3">
          <span className="font-medium">{t("Develop mais nova")}</span>
          <TextButton onClick={() => run(() => api.testPr(0, DEVELOP_SHA))} disabled={locked}>
            {t("Instalar")}
          </TextButton>
        </li>
        {data?.map((pr) => (
          <li key={pr.number} className="border-t border-line py-3">
            <div className="font-medium [overflow-wrap:anywhere]">
              #{pr.number} {pr.title}
            </div>
            <div className="text-sm text-soft">
              {[pr.draft && t("rascunho"), t("mudou {quando}", { quando: syncedAt(pr.updatedAt) })]
                .filter(Boolean)
                .join(", ")}
            </div>
            <div className="flex flex-wrap gap-x-5 pt-1 text-sm">
              <TextButton onClick={() => run(() => api.openGithub("pr", pr.number))}>{t("Ver no GitHub")}</TextButton>
              <TextButton onClick={() => run(() => api.testPr(pr.number, pr.headSha))} disabled={locked}>
                {t("Testar este")}
              </TextButton>
            </div>
          </li>
        ))}
      </ul>
      {loading && !data && <p className="text-soft">{t("Consultando")}</p>}
      {data?.length === 0 && <p className="text-soft">{t("Você não tem PR aberto para a develop.")}</p>}
    </>
  );
}
