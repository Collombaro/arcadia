import { useEffect, useRef, useState } from "react";
import type { LibrarySummary, Store } from "../lib/api";
import { t } from "../lib/i18n";
import { STORE_NAME } from "../lib/stores";
import { nextRound, position, type SyncRound } from "../lib/syncRound";

/** Quanto tempo o "Sincronizado" fica. */
const DONE_STAYS = 4000;

export type Indicator =
  | { kind: "syncing"; n: number; total: number; only: Store; fraction: number }
  | { kind: "done" }
  | { kind: "failed"; stores: Store[] };

/** O que a barra mostra sobre a sincronização, ou nada. */
export function useSyncIndicator(summary?: LibrarySummary): Indicator | undefined {
  const [round, setRound] = useState<SyncRound>();
  const [done, setDone] = useState(false);
  const last = useRef<SyncRound>(undefined);
  useEffect(() => {
    if (!summary?.syncStarted) return;
    const previous = last.current;
    const next = nextRound(previous, summary.stores);
    last.current = next;
    setRound(next);
    if (next?.running) setDone(false);
    else if (previous?.running && next?.clean) setDone(true);
  }, [summary]);
  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(() => setDone(false), DONE_STAYS);
    return () => clearTimeout(timer);
  }, [done]);

  if (round?.running) {
    const total = round.members.length;
    return { kind: "syncing", n: position(round.done, total), total, only: round.members[0], fraction: round.done / total };
  }
  if (round && round.failed.length > 0) return { kind: "failed", stores: round.failed };
  return done ? { kind: "done" } : undefined;
}

export function failureText(stores: Store[]): string {
  return stores.length === 1
    ? t("{store} não sincronizou", { store: STORE_NAME[stores[0]] })
    : t("{count} lojas não sincronizaram", { count: stores.length });
}

export function syncText(sync: Indicator): string {
  if (sync.kind === "done") return t("Sincronizado");
  if (sync.kind === "failed") return failureText(sync.stores);
  return sync.total === 1
    ? t("Sincronizando {store}", { store: STORE_NAME[sync.only] })
    : t("Sincronizando {n} de {m}", { n: sync.n, m: sync.total });
}

/** Linha de progresso de 2 px. Quem usa diz onde ela fica. */
export function ProgressLine({ fraction, className = "" }: { fraction: number; className?: string }) {
  return (
    <span aria-hidden="true" className={`block h-0.5 overflow-hidden bg-line ${className}`}>
      <span
        className="block h-full origin-left bg-ink transition-transform duration-300 motion-reduce:transition-none"
        style={{ transform: `scaleX(${fraction})` }}
      />
    </span>
  );
}
