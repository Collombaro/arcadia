import { useCallback, useEffect, useState } from "react";
import { FolderField } from "../components/FolderField";
import { ErrorText, Page, Section, TextButton } from "../components/Page";
import { api, onVaultChanged, type Vaulted } from "../lib/api";
import { size } from "../lib/format";
import { t } from "../lib/i18n";
import { useAction } from "../lib/useAction";
import { useQuery } from "../lib/useQuery";

const RESULTS = 40;

/** Os instaladores da GOG guardados num HD ou no NAS. */
export function InstallersPage() {
  const { data, error, reload } = useQuery(useCallback(() => api.vault(), []));
  const job = useQuery(useCallback(() => api.vaultJob(), []));
  const { reload: reloadJob } = job;
  useEffect(
    () =>
      onVaultChanged(() => {
        reloadJob();
        reload();
      }),
    [reload, reloadJob],
  );
  const { failure, run } = useAction(reload);
  const [filter, setFilter] = useState("");
  const now = job.data;
  const busy = Boolean(now?.title);
  const saved = data?.games.filter((game) => game.files > 0) ?? [];
  const found = filter.trim()
    ? (data?.games.filter((game) => !game.files && game.title.toLowerCase().includes(filter.trim().toLowerCase())) ?? [])
    : [];
  const total = saved.reduce((sum, game) => sum + game.bytes, 0);

  return (
    <Page title={t("Instaladores da GOG")}>
      <Section
        title={t("Onde guardar")}
        hint={t("Os jogos da GOG não têm DRM: com o instalador guardado, eles são seus mesmo sem a loja.")}
      >
        {(failure ?? error) && <ErrorText>{failure ?? error}</ErrorText>}
        <FolderField
          label={t("Pasta")}
          value={data?.folder ?? ""}
          placeholder={t("D:\\Instaladores ou \\\\nas\\jogos")}
          onSave={(path) => api.setVaultDir(path).then(reload)}
        />
        {data?.games.length === 0 && <p className="text-soft">{t("Conecte a GOG para guardar instaladores.")}</p>}
      </Section>
      {now && (now.title || now.message || now.error) && (
        <Section title={busy ? t("Agora") : t("Último trabalho")}>
          {now.error && <ErrorText>{now.error}</ErrorText>}
          {now.title ? (
            <>
              <div className="flex items-baseline justify-between gap-6">
                <span className="font-medium">{now.title}</span>
                <TextButton onClick={() => run(api.stopVault())}>{t("Parar")}</TextButton>
              </div>
              <p className="text-narrow text-sm text-soft">
                {t("Arquivo {file} de {files}, {done} de {total}", {
                  file: now.file,
                  files: now.files,
                  done: size(now.done),
                  total: size(now.total),
                })}
              </p>
              {now.total > 0 && <progress value={now.done} max={now.total} className="mt-2 h-1 w-full" />}
            </>
          ) : (
            now.message && <p role="status">{now.message}</p>
          )}
        </Section>
      )}
      {data?.folder && data.games.length > 0 && (
        <>
          <Section title={t("Guardar mais um")} hint={t("Procure entre os seus jogos da GOG.")}>
            <input
              type="search"
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder={t("Nome do jogo")}
              aria-label={t("Procurar jogo da GOG")}
              className="field w-full max-w-md"
            />
            <ul className="text-narrow pt-2 text-sm">
              {found.slice(0, RESULTS).map((game) => (
                <li key={game.copyId} className="flex justify-between gap-6 border-t border-line py-1 first:border-t-0">
                  <span className="truncate">{game.title}</span>
                  <TextButton disabled={busy} onClick={() => run(api.vaultTask("save", game.copyId))}>
                    {t("Guardar")}
                  </TextButton>
                </li>
              ))}
            </ul>
            {filter.trim() && found.length === 0 && (
              <p className="text-soft">{t("Nenhum jogo da GOG com esse nome, ou ele já está guardado.")}</p>
            )}
          </Section>
          <Section
            title={t("Guardados")}
            hint={saved.length ? t("{length} de {total} jogos, {tamanho}", { length: saved.length, total: data.games.length, tamanho: size(total) }) : undefined}
          >
            {saved.length === 0 && <p className="text-soft">{t("Nenhum instalador guardado ainda.")}</p>}
            {saved.length > 0 && (
              <div className="flex gap-5 pb-2">
                <TextButton disabled={busy} onClick={() => run(api.vaultTask("update", null))}>
                  {t("Baixar versões novas")}
                </TextButton>
                <TextButton disabled={busy} onClick={() => run(api.vaultTask("verify", null))}>
                  {t("Conferir os arquivos")}
                </TextButton>
              </div>
            )}
            <ul className="text-narrow text-sm">
              {saved.map((game) => (
                <Saved key={game.copyId} game={game} busy={busy} run={run} />
              ))}
            </ul>
          </Section>
        </>
      )}
    </Page>
  );
}

function Saved(props: { game: Vaulted["games"][number]; busy: boolean; run: (action: Promise<unknown>) => void }) {
  const { game, busy, run } = props;
  const [removing, setRemoving] = useState(false);
  return (
    <li className="flex justify-between gap-6 border-t border-line py-1">
      <span className="truncate">
        {game.title} <span className="text-soft">{size(game.bytes)}</span>
      </span>
      <span className="flex shrink-0 gap-5">
        {removing ? (
          <>
            <TextButton onClick={() => run(api.deleteVaulted(game.copyId))}>
              {t("Apagar {tamanho}", { tamanho: size(game.bytes) })}
            </TextButton>
            <TextButton onClick={() => setRemoving(false)}>{t("Não apagar")}</TextButton>
          </>
        ) : (
          <>
            <TextButton disabled={busy} onClick={() => run(api.vaultTask("save", game.copyId))}>
              {t("Atualizar")}
            </TextButton>
            <TextButton disabled={busy} onClick={() => setRemoving(true)}>
              {t("Apagar")}
            </TextButton>
          </>
        )}
      </span>
    </li>
  );
}
