/** O que as telas lembram depois de fechar o app. */

export function load<T>(key: string, start: T): T {
  try {
    const saved: unknown = JSON.parse(window.localStorage.getItem(key) ?? "{}");
    return { ...start, ...(saved as Partial<T>) };
  } catch {
    return start;
  }
}

export function keep(key: string, value: unknown) {
  window.localStorage.setItem(key, JSON.stringify(value));
}

/** A versão nova, se a aberta antes era outra. Na primeira instalação, nada. */
export function updatedTo(last: string | null, current: string): string | undefined {
  return last !== null && last !== current ? current : undefined;
}

/**
 * Até a 1.1 a versão aberta não era guardada, mas a aba da biblioteca era: quem já a
 * tem está atualizando. Lido ao carregar, antes de esta abertura gravar a dela.
 */
const USED_BEFORE = window.localStorage.getItem("biblioteca") !== null;

/** O aviso vale até ser fechado, também depois de recarregar a tela. */
const UPDATED = "atualizada";

/** Anota a versão aberta e diz se ela acabou de mudar. */
export function openedVersion(current: string): string | undefined {
  const version = updatedTo(window.localStorage.getItem("versao") ?? (USED_BEFORE ? "" : null), current);
  window.localStorage.setItem("versao", current);
  if (version) window.sessionStorage.setItem(UPDATED, version);
  return window.sessionStorage.getItem(UPDATED) ?? undefined;
}

export function forgetUpdated() {
  window.sessionStorage.removeItem(UPDATED);
}
