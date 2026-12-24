/**
 * Idiomas da interface. A chave de cada texto é ele mesmo em português; as
 * traduções ficam em `locales/texts.ts`. O idioma vale desde que o app abre, e trocar
 * recarrega a janela, então `t` pode ser chamado em qualquer lugar.
 */
import { ENGINE, TEXTS } from "./locales/texts";

export type Language = "pt" | "en" | "es";

export const LANGUAGES: { id: Language; name: string; locale: string }[] = [
  { id: "pt", name: "Português", locale: "pt-BR" },
  { id: "en", name: "English", locale: "en-US" },
  { id: "es", name: "Español", locale: "es-ES" },
];

const STORED = "idioma";

/** O idioma do sistema; o que não for português nem espanhol vê em inglês. */
export function detect(tag: string): Language {
  const prefix = tag.slice(0, 2).toLowerCase();
  return prefix === "pt" || prefix === "es" ? prefix : "en";
}

function initial(): Language {
  // Fora do navegador (testes) vale o português.
  if (typeof window === "undefined") return "pt";
  const saved = window.localStorage.getItem(STORED);
  return LANGUAGES.find((l) => l.id === saved)?.id ?? detect(navigator.language);
}

export const language: Language = initial();
export const locale = LANGUAGES.find((l) => l.id === language)!.locale;

export function setLanguage(next: Language) {
  window.localStorage.setItem(STORED, next);
  window.location.reload();
}

const column = { pt: 0, en: 1, es: 2 }[language];
const dictionary: Record<string, string> | undefined =
  column === 0 ? undefined : Object.fromEntries([...ENGINE, ...TEXTS].map((row) => [row[0], row[column]]));

type Values = Record<string, unknown>;

const fill = (text: string, values: Values) =>
  text.replace(/\{(\w+)\}/g, (all, name) => (name in values ? String(values[name] ?? "") : all));

export function t(key: string, values: Values = {}): string {
  return fill(dictionary?.[key] ?? key, values);
}

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** As chaves com lacunas, da mais específica para a mais solta. */
const patterns = Object.keys(dictionary ?? {})
  .filter((key) => /\{\w+\}/.test(key))
  .sort((a, b) => b.replace(/\{\w+\}/g, "").length - a.replace(/\{\w+\}/g, "").length)
  .map((key) => {
    const names: string[] = [];
    const source = key
      .split(/\{(\w+)\}/)
      .map((part, i) => (i % 2 ? (names.push(part), "([\\s\\S]*?)") : escape(part)))
      .join("");
    return { key, names, match: new RegExp(`^${source}$`) };
  });

/**
 * Traduz uma frase que o motor do app mandou pronta, em português. O que
 * ocupa as lacunas também passa por aqui: um erro costuma carregar outro.
 */
export function tb(message: string): string {
  if (!dictionary) return message;
  const exact = dictionary[message];
  if (exact !== undefined) return exact;
  for (const { key, names, match } of patterns) {
    // Uma chave que é quase só lacunas casaria com qualquer coisa.
    if (key.replace(/\{\w+\}/g, "").trim().length < 6) continue;
    const found = match.exec(message);
    if (found) {
      return fill(dictionary[key], Object.fromEntries(names.map((n, i) => [n, tb(found[i + 1])])));
    }
  }
  return message;
}
