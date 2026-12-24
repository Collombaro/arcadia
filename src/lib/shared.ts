import { useSyncExternalStore } from "react";

/**
 * Uma leitura do banco que várias partes da tela usam. Pergunta uma vez só, e de novo
 * quando o motor avisa que mudou.
 */
export function shared<T>(load: () => Promise<T>, watch: (changed: () => void) => () => void, empty: T) {
  let value = empty;
  let latest = 0;
  let stop: (() => void) | undefined;
  const listeners = new Set<() => void>();

  function reload() {
    const id = ++latest;
    load().then(
      (next) => {
        if (id !== latest) return;
        value = next;
        listeners.forEach((listener) => listener());
      },
      // Fica o que já está na tela; quem mostra o erro é a página do assunto.
      () => {},
    );
  }

  function subscribe(listener: () => void) {
    listeners.add(listener);
    if (!stop) {
      stop = watch(reload);
      reload();
    }
    return () => {
      listeners.delete(listener);
      if (listeners.size > 0) return;
      stop?.();
      stop = undefined;
    };
  }

  /** `find` tem que devolver algo de dentro do valor, e não um objeto novo. */
  return <R>(find: (value: T) => R): R => useSyncExternalStore(subscribe, () => find(value));
}
