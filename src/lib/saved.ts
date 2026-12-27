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
