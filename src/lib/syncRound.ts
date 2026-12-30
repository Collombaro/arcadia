/** A contagem da sincronização: quem entrou na rodada, quem terminou e quem falhou. */
import type { Store, StoreStatus } from "./api";

export interface SyncRound {
  running: boolean;
  /** As lojas que entraram nesta rodada. */
  members: Store[];
  /** Quantas delas já terminaram. */
  done: number;
  /** As que terminaram com erro que ninguém mais avisa. */
  failed: Store[];
  /** Terminou e nenhuma deu erro. */
  clean: boolean;
}

/** O login vencido fica por conta do aviso de entrar de novo. */
const failed = (s: StoreStatus) => s.connected && !s.syncing && !!s.error && s.fix !== "login";

/** A posição mostrada: a loja atual, nunca acima do total. */
export const position = (done: number, total: number) => Math.min(done + 1, total);

/**
 * A rodada depois desta leitura das lojas. `undefined` até haver o que contar.
 */
export function nextRound(previous: SyncRound | undefined, stores: StoreStatus[]): SyncRound | undefined {
  const syncing = stores.filter((s) => s.syncing).map((s) => s.store);
  if (syncing.length > 0) {
    // Na primeira leitura, uma loja pode já ter falhado enquanto as outras seguem.
    const earlier = previous
      ? previous.running
        ? previous.members
        : []
      : stores.filter((s) => s.connected && s.error).map((s) => s.store);
    const members = [...new Set([...earlier, ...syncing])];
    return { running: true, members, done: members.length - syncing.length, failed: [], clean: false };
  }
  // Sem rodada vista, um erro é de uma que terminou antes da primeira leitura.
  const members = previous?.members ?? stores.filter(failed).map((s) => s.store);
  if (members.length === 0) return previous;
  const mine = stores.filter((s) => members.includes(s.store));
  // Depois de terminada, só sai da lista quem deixou de ter erro; ninguém entra.
  const candidates = !previous || previous.running ? members : previous.failed;
  return {
    running: false,
    members,
    done: members.length,
    failed: mine.filter((s) => candidates.includes(s.store) && failed(s)).map((s) => s.store),
    clean: mine.every((s) => !s.error),
  };
}

export interface OpeningState {
  /** Ainda há o que esperar. */
  waiting: boolean;
  total: number;
  done: number;
  /** A primeira delas, para o texto de quando há uma só. */
  only: Store;
  /** Todas as que terminaram com erro, também o de login. */
  failed: Store[];
}

/** O que a abertura espera: todas as lojas conectadas, que sincronizam ao abrir o app. */
export function openingState(syncStarted: boolean, stores: StoreStatus[]): OpeningState {
  // Os avulsos não têm loja para consultar.
  const members = stores.filter((s) => s.connected && s.store !== "manual");
  const running = members.filter((s) => s.syncing).length;
  return {
    waiting: !syncStarted || running > 0,
    total: members.length,
    done: members.length - running,
    only: members[0]?.store,
    failed: members.filter((s) => !s.syncing && !!s.error).map((s) => s.store),
  };
}
