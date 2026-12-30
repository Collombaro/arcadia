/**
 * O andamento geral da sincronização, de 0 a 1. As lojas não dizem quanto falta: o que
 * se sabe é quem já terminou e quanto cada uma levou da última vez.
 */
import { useEffect, useRef, useState } from "react";
import type { Store } from "./api";
import { keep, load } from "./saved";

export interface Step {
  store: Store;
  state: "syncing" | "done" | "failed";
}

export type Durations = Partial<Record<Store, number>>;

const DURATIONS = "duracao-da-sincronizacao";
/** Para uma loja que ainda não terminou nenhuma vez, em ms. */
const UNKNOWN = 15_000;
const TICK = 200;

/**
 * Cada loja pesa pelo tempo que costuma levar. A que segue em andamento se aproxima do
 * fim sem chegar lá: 92% no tempo de costume. Só dá 1 quando todas terminam.
 */
export function overall(steps: Step[], elapsed: number, usual: Durations): number {
  let weight = 0;
  let ready = 0;
  for (const { store, state } of steps) {
    const time = Math.max(usual[store] ?? UNKNOWN, 500);
    weight += time;
    ready += time * (state === "syncing" ? 1 - Math.exp((-2.5 * elapsed) / time) : 1);
  }
  if (weight === 0) return 0;
  const fraction = ready / weight;
  return steps.some((step) => step.state === "syncing") ? Math.min(fraction, 0.99) : 1;
}

/** A loja mostrada: elas sincronizam juntas, e vale a primeira que ainda não terminou. */
export const current = (steps: Step[]): Store | undefined => steps.find((step) => step.state === "syncing")?.store;

/** Muda no máximo uma vez por ponto percentual, e nunca volta atrás na mesma rodada. */
export function useOverall(steps: Step[]): number {
  const [percent, setPercent] = useState(0);
  const latest = useRef(steps);
  latest.current = steps;
  const since = useRef(0);
  const usual = useRef<Durations>({});
  const running = steps.some((step) => step.state === "syncing");

  useEffect(() => {
    if (!running) return;
    since.current = performance.now();
    usual.current = load<Durations>(DURATIONS, {});
    setPercent(0);
    const timer = window.setInterval(() => {
      const now = Math.floor(overall(latest.current, performance.now() - since.current, usual.current) * 100);
      setPercent((before) => Math.max(before, now));
    }, TICK);
    return () => window.clearInterval(timer);
  }, [running]);

  // Só o tempo de quem terminou bem: sem internet, a falha é imediata.
  const noted = useRef(new Set<Store>());
  useEffect(() => {
    for (const { store, state } of steps) {
      if (state === "syncing") noted.current.add(store);
      else if (noted.current.delete(store) && state === "done") {
        keep(DURATIONS, { ...load<Durations>(DURATIONS, {}), [store]: Math.round(performance.now() - since.current) });
      }
    }
  }, [steps]);

  return running ? percent / 100 : steps.length > 0 ? 1 : 0;
}
