import { useEffect, useRef, useState } from "react";
import { api, type RoomCandidate, type RoomPlan } from "../lib/api";
import { lastPlayed, size } from "../lib/format";
import { t } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { driveName } from "../lib/useGameAction";
import { Modal } from "./Modal";
import { ErrorText, TextButton } from "./Page";

interface Props {
  /** A cópia que se quer instalar. */
  copy: number;
  /** O download parado, que é retomado. `null` para instalar do começo. */
  download: number | null;
  onClose: () => void;
}

/** Propõe arquivar jogos parados para uma instalação caber. Nada sai sem o clique. */
export function MakeRoom({ copy, download, onClose }: Props) {
  const [plan, setPlan] = useState<RoomPlan | null>();
  const [marked, setMarked] = useState(new Set<number>());
  const [archiving, setArchiving] = useState<string>();
  const [gone, setGone] = useState<string[]>([]);
  const [error, setError] = useState<string>();
  /** O que falta fazer, quando tudo saiu e ainda não cabe. */
  const [after, setAfter] = useState<string>();
  const box = useRef<HTMLDivElement>(null);
  const working = useRef(false);

  useEffect(() => {
    let current = true;
    api.makeRoom(copy).then(
      (plan) => {
        if (!current) return;
        setPlan(plan);
        setMarked(new Set(plan?.candidates.filter((c) => c.chosen).map((c) => c.copyId)));
      },
      (e) => current && setError(String(e)),
    );
    return () => {
      current = false;
    };
  }, [copy]);

  // Fechar no meio esconderia um erro: a janela volta até terminar.
  function close() {
    if (working.current) box.current?.closest("dialog")?.showModal();
    else onClose();
  }

  async function archive(items: RoomCandidate[]) {
    working.current = true;
    setError(undefined);
    // Os da Steam por último: o espaço deles não aparece na hora.
    const order = [...items].sort((a, b) => Number(a.store === "steam") - Number(b.store === "steam"));
    const out: string[] = [];
    try {
      for (const item of order) {
        setArchiving(item.title);
        await api.archive(item.copyId);
        out.push(item.store === "steam" ? t("{title} (falta confirmar na Steam)", { title: item.title }) : item.title);
        setGone([...out]);
      }
      const left = await api.makeRoom(copy);
      if (!left) {
        if (download === null) await api.enqueue(copy, "install");
        else await api.setDownload(download, "queued");
        onClose();
        return;
      }
      setAfter(
        order.some((item) => item.store === "steam")
          ? t("Confirme a desinstalação na Steam e depois instale.")
          : t("Ainda faltam {falta} em {disco}", { falta: size(left.missingBytes), disco: driveName(left.drive) }),
      );
    } catch (e) {
      setError(String(e));
    } finally {
      working.current = false;
      setArchiving(undefined);
    }
  }

  const candidates = plan?.candidates ?? [];
  const everything = candidates.reduce((sum, c) => sum + c.freesBytes, 0);
  const possible = !!plan && everything >= plan.missingBytes;
  const chosen = candidates.filter((c) => marked.has(c.copyId));
  const total = chosen.reduce((sum, c) => sum + c.freesBytes, 0);
  const enough = !!plan && total >= plan.missingBytes;
  /** Já começou a arquivar: a lista não vale mais. */
  const started = archiving !== undefined || gone.length > 0 || (!!error && !!plan);

  function toggle(id: number) {
    const next = new Set(marked);
    if (!next.delete(id)) next.add(id);
    setMarked(next);
  }

  return (
    <Modal label={t("Liberar espaço")} onClose={close}>
      <div ref={box} className="p-6">
        <h2 className="title-wide pb-3 text-2xl">{t("Liberar espaço")}</h2>
        {plan === undefined && !error && <p role="status">{t("Procurando jogos parados")}</p>}
        {plan === null && <p>{t("Não achei falta de espaço neste disco. Feche e tente instalar.")}</p>}
        {plan && !started && (
          <>
            <p className="pb-3 font-medium">
              {t("Faltam {falta} em {disco}", { falta: size(plan.missingBytes), disco: driveName(plan.drive) })}
            </p>
            {!candidates.length && !plan.withoutSaves.length && !plan.savesTooBig.length && <p>{t("Não há jogo parado há mais de 90 dias nesse disco.")}</p>}
            {candidates.length > 0 && !possible && (
              <p className="pb-3">
                {t("Arquivando todos, sairiam {total}, e ainda faltariam {falta}.", {
                  total: size(everything),
                  falta: size(plan.missingBytes - everything),
                })}
              </p>
            )}
            <ul>
              {candidates.map((item) => (
                <li key={item.copyId} className="border-t border-line py-2">
                  <label className="flex items-baseline gap-3">
                    {possible && (
                      <input type="checkbox" checked={marked.has(item.copyId)} onChange={() => toggle(item.copyId)} />
                    )}
                    <span className="min-w-0 flex-1">
                      <span className="font-medium">{item.title}</span>{" "}
                      <span className="text-sm text-soft">{STORE_NAME[item.store]}</span>
                      <span className="text-narrow block text-sm text-soft">
                        {[
                          size(item.sizeBytes),
                          usage(item),
                          t("saves guardados: {tamanho}", { tamanho: size(item.savesBytes) }),
                        ].join(", ")}
                      </span>
                      {item.store === "steam" && (
                        <span className="block text-sm">
                          {t("A desinstalação é confirmada na janela da Steam, e o espaço não aparece na hora.")}
                        </span>
                      )}
                    </span>
                  </label>
                </li>
              ))}
            </ul>
            {plan.withoutSaves.length > 0 && (
              <p className="border-t border-line py-2 text-sm text-soft">
                {t("Sem saves achados, não proponho: {jogos}. Dá para desinstalar em Gerenciar.", {
                  jogos: plan.withoutSaves.join(", "),
                })}
              </p>
            )}
            {plan.savesTooBig.length > 0 && (
              <p className="border-t border-line py-2 text-sm text-soft">
                {t("Sem espaço para guardar os saves antes, não proponho: {jogos}.", { jogos: plan.savesTooBig.join(", ") })}
              </p>
            )}
            {possible && (
              <div className="border-t border-line pt-3">
                <p role="status" className="font-medium">
                  {enough
                    ? t("Saem {total}. Já basta.", { total: size(total) })
                    : t("Saem {total}. Ainda faltam {falta}.", { total: size(total), falta: size(plan.missingBytes - total) })}
                </p>
                <p className="py-2 text-sm">
                  {t("Os jogos marcados saem deste PC. Os saves voltam com um clique quando você instalar de novo.")}
                  {chosen.some((c) => c.store === "steam") &&
                    ` ${t("A desinstalação é confirmada na janela da Steam, e o espaço não aparece na hora.")}`}
                </p>
                <button type="button" disabled={!enough} onClick={() => void archive(chosen)} className="primary min-h-10 px-5 font-bold">
                  {t("Arquivar e instalar")}
                </button>
              </div>
            )}
          </>
        )}
        {archiving !== undefined && <p role="status">{t("Arquivando {title}", { title: archiving })}</p>}
        {gone.length > 0 && <p className="py-2 text-sm">{t("Já arquivados: {jogos}", { jogos: gone.join(", ") })}</p>}
        {after && <p role="status">{after}</p>}
        {error && <ErrorText>{error}</ErrorText>}
        {archiving === undefined && (
          <p className="pt-3">
            <TextButton onClick={onClose}>{t("Fechar")}</TextButton>
          </p>
        )}
      </div>
    </Modal>
  );
}

function usage({ lastPlayed: played, installedAt }: RoomCandidate): string {
  if (played) return t("jogado {lastPlayed}", { lastPlayed: lastPlayed(played) });
  return t("instalado {quando}, ainda não aberto", { quando: lastPlayed(installedAt!) });
}
