import { useCallback, useEffect, useState } from "react";
import { api, type Achievement, type CopyAchievements, type Store } from "../lib/api";
import { day, syncedAt } from "../lib/format";
import { STORE_NAME } from "../lib/stores";
import { useQuery } from "../lib/useQuery";
import { Fixable, TextButton } from "./Page";
import { t } from "../lib/i18n";

interface Props {
  group: number;
  /** Na aba de uma loja, só as conquistas dela. */
  store: Store | null;
  revision: number;
  onClose: () => void;
}

/** As conquistas de cada cópia do jogo. */
export function AchievementsPanel({ group, store, revision, onClose }: Props) {
  const load = useCallback(
    () => api.achievements(group).then((list) => list.filter((copy) => !store || copy.store === store)),
    [group, store, revision],
  );
  const { data, error, reload } = useQuery(load);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string>();

  const refresh = useCallback(() => {
    setBusy(true);
    setFailure(undefined);
    api
      .refreshAchievements(group)
      .catch((e) => setFailure(String(e)))
      .finally(() => {
        setBusy(false);
        reload();
      });
  }, [group, reload]);

  // Na primeira vez, pergunta às lojas sozinho.
  const never = data?.some((copy) => copy.updatedAt === null) ?? false;
  const [asked, setAsked] = useState(false);
  useEffect(() => {
    if (never && !asked) {
      setAsked(true);
      refresh();
    }
  }, [never, asked, refresh]);

  return (
    <section aria-label={t("Conquistas")} className="px-gutter pt-5">
      <div className="flex items-baseline justify-between gap-6">
        <h2 className="font-semibold">{t("Conquistas")}</h2>
        <span className="flex gap-5">
          <TextButton onClick={refresh} disabled={busy}>
            {busy ? t("Atualizando") : t("Atualizar")}
          </TextButton>
          <TextButton onClick={onClose}>{t("Fechar")}</TextButton>
        </span>
      </div>
      {(failure ?? error) && !busy && (
        <Fixable message={failure ?? error} label={t("Tentar de novo")} onFix={failure ? refresh : reload} />
      )}
      {data?.length === 0 && (
        <p className="text-soft">{t("Só a Steam, a GOG e a Epic informam conquistas.")}</p>
      )}
      {data?.map((copy) => <Copy key={copy.copyId} copy={copy} />)}
    </section>
  );
}

function Copy({ copy }: { copy: CopyAchievements }) {
  const [all, setAll] = useState(false);
  const done = copy.items.filter((item) => item.unlocked).length;
  const shown = all ? copy.items : copy.items.slice(0, 8);
  return (
    <div className="border-t border-line py-2">
      <p>
        {copy.version}, {STORE_NAME[copy.store]}
        <span className="text-soft">
          {copy.items.length > 0 && t(": {done} de {length}", { done, length: copy.items.length })}
          {copy.updatedAt === null && t(": ainda não consultado")}
          {copy.updatedAt !== null && copy.items.length === 0 && t(": este jogo não tem")}
          {copy.updatedAt !== null && t(", atualizado {updatedAt}", { updatedAt: syncedAt(copy.updatedAt) })}
        </span>
      </p>
      {copy.items.length > 0 && (
        <progress className="h-1 w-full max-w-md" value={done} max={copy.items.length} />
      )}
      <ul className="text-narrow grid grid-cols-2 gap-x-8 gap-y-2 pt-1 text-sm">
        {shown.map((item) => (
          <Item key={item.key} item={item} />
        ))}
      </ul>
      {copy.items.length > 8 && (
        <TextButton onClick={() => setAll(!all)}>
          {all ? t("Mostrar menos") : t("Mostrar todas ({length})", { length: copy.items.length })}
        </TextButton>
      )}
    </div>
  );
}

function Item({ item }: { item: Achievement }) {
  return (
    <li className={`flex gap-3 ${item.unlocked ? "" : "text-soft"}`}>
      {item.iconUrl ? (
        <img src={item.iconUrl} alt="" loading="lazy" className="size-10 shrink-0 bg-raised" />
      ) : (
        <span aria-hidden="true" className="size-10 shrink-0 bg-raised" />
      )}
      <span className="min-w-0">
        <span className="block font-medium">
          {item.hidden && !item.unlocked ? t("Conquista oculta") : item.name}
        </span>
        <span className="block text-soft">
          {item.unlocked
            ? item.unlockedAt
              ? t("Conseguida em {unlockedAt}", { unlockedAt: day(item.unlockedAt) })
              : t("Conseguida")
            : item.description}
        </span>
      </span>
    </li>
  );
}
