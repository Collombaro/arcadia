import { useCallback, useState, type ReactNode } from "react";
import { api, type Backup } from "../lib/api";
import { size } from "../lib/format";
import { locale, t } from "../lib/i18n";
import { useQuery } from "../lib/useQuery";
import { Action, Button, type Run } from "./ManageWindow";
import { ErrorText } from "./Page";

const when = new Intl.DateTimeFormat(locale, { dateStyle: "short", timeStyle: "short" });

interface Props {
  copy: number;
  busy: boolean;
  run: Run;
  reply: (place: string) => ReactNode;
}

/** Os saves guardados de uma cópia do jogo, venham de onde vierem, com a volta a qualquer um. */
export function Backups({ copy, busy, run, reply }: Props) {
  const { data, error, reload } = useQuery(useCallback(() => api.saveBackups(copy), [copy]));
  const [confirm, setConfirm] = useState<string>();
  const key = (backup: Backup) => `${backup.archived}-${backup.id}`;
  return (
    <>
      <Action
        name={t("Copiar saves agora")}
        detail={t("Guarda uma cópia à parte, para voltar quando quiser.")}
        answer={reply("backup")}
      >
        <Button disabled={busy} onClick={() => run("backup", () => api.backupSaves(copy).finally(reload))}>
          {t("Copiar")}
        </Button>
      </Action>
      <section aria-label={t("Saves guardados")} className="border-t border-line py-3.5">
        <h4 className="font-medium">{t("Saves guardados")}</h4>
        {error && <ErrorText>{error}</ErrorText>}
        {data?.length === 0 && (
          <p className="text-sm text-soft">{t("Nenhum ainda. A Arcádia guarda uma cópia sempre que o jogo fecha.")}</p>
        )}
        <ul className="max-h-56 overflow-y-auto pt-1 text-sm">
          {data?.map((backup) => (
            <li key={key(backup)} className="flex items-center justify-between gap-4 py-1">
              <span className="text-narrow">
                {when.format(backup.id * 1000)}
                <span className="text-soft">
                  , {size(backup.bytes)}
                  {backup.archived && t(", de quando o jogo foi arquivado, com as configurações")}
                </span>
              </span>
              {confirm === key(backup) ? (
                <span className="flex items-center gap-1.5">
                  <span className="text-soft">{t("Os saves atuais são guardados antes.")}</span>
                  <Button onClick={() => setConfirm(undefined)}>{t("Não")}</Button>
                  <Button
                    onClick={() => {
                      setConfirm(undefined);
                      run("restore", () =>
                        (backup.archived ? api.restore(copy) : api.restoreBackup(copy, backup.id)).finally(reload),
                      );
                    }}
                  >
                    {t("Sim, voltar")}
                  </Button>
                </span>
              ) : (
                <Button disabled={busy} onClick={() => setConfirm(key(backup))}>
                  {t("Voltar a este")}
                </Button>
              )}
            </li>
          ))}
        </ul>
        {reply("restore")}
      </section>
    </>
  );
}
