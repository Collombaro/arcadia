import { useSyncExternalStore } from "react";

export interface Notice {
  message: string;
  /** Desfaz o que acabou de acontecer. */
  undo?: () => Promise<unknown>;
}

let current: Notice | undefined;
const listeners = new Set<() => void>();

/** Mostra uma frase no rodapé do app, no lugar da anterior. */
export function tell(notice?: Notice) {
  current = notice;
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export const useNotice = () => useSyncExternalStore(subscribe, () => current);
