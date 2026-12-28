import type { Copy, Store } from "./api";
import { STORE_NAME } from "./stores";
import { language, locale, t } from "./i18n";

const relative = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });

const startOfDay = (date: Date) =>
  new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();

/** Uma hora do SQLite, que vem em UTC e sem dizer isso. */
const moment = (utc: string) => new Date(`${utc.replace(" ", "T").replace(/Z$/, "")}Z`);

const monthYear = new Intl.DateTimeFormat(locale, { month: "long", year: "numeric" });

/** A data veio depois de uma hora guardada no banco? */
export const wasAfter = (when: Date, utc: string) => when > moment(utc);

/** "hoje", "ontem", "há 9 dias", "há 2 meses" ou, de um ano para trás, "em março de 2024". */
export function lastPlayed(utc: string): string {
  const then = moment(utc);
  const days = Math.round((startOfDay(then) - startOfDay(new Date())) / 86_400_000);
  if (days > -30) return relative.format(days, "day");
  if (days > -365) return relative.format(Math.round(days / 30), "month");
  return t("em {mes}", { mes: monthYear.format(then) });
}

/** "agora há pouco", "há 20 minutos", "há 3 horas"; de ontem para trás, os dias. */
export function syncedAt(utc: string): string {
  const minutes = Math.round((Date.now() - moment(utc).getTime()) / 60_000);
  if (minutes < 2) return t("agora há pouco");
  if (minutes < 60) return relative.format(-minutes, "minute");
  if (minutes < 12 * 60) return relative.format(-Math.round(minutes / 60), "hour");
  return lastPlayed(utc);
}

export function size(bytes: number): string {
  const gib = bytes / 1024 ** 3;
  if (gib >= 1024) return `${decimal(gib / 1024, 1)} TB`;
  // Acima de 100 GB a casa decimal só ocupa espaço.
  if (gib >= 1) return `${decimal(gib, gib < 100 ? 1 : 0)} GB`;
  if (bytes >= 1024 ** 2) return `${Math.round(bytes / 1024 ** 2)} MB`;
  return `${Math.ceil(bytes / 1024)} KB`;
}

const decimal = (value: number, places: number) => value.toFixed(places).replace(/\.0$/, "").replace(".", language === "en" ? "." : ",");

/** "12 MB/s". */
export function speed(bytes: number): string {
  const mib = bytes / 1024 ** 2;
  return mib >= 1 ? `${decimal(mib, mib < 10 ? 1 : 0)} MB/s` : `${Math.round(bytes / 1024)} KB/s`;
}

/** "menos de 1 min", "5 min", "1 h 20 min". */
export function duration(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  if (minutes < 1) return t("menos de 1 min");
  if (minutes < 60) return `${minutes} min`;
  const rest = minutes % 60;
  return rest ? `${Math.floor(minutes / 60)} h ${rest} min` : `${minutes / 60} h`;
}

export function playtime(minutes: number): string {
  return minutes < 60 ? `${minutes} min` : `${Math.round(minutes / 60)} h`;
}

/** "Steam + GOG", sem repetir. */
export function storeNames(stores: Store[]): string {
  return [...new Set(stores)].map((store) => STORE_NAME[store]).join(" + ");
}

/** O que um jogo e uma versão dele têm em comum. */
interface Owned {
  copies: Copy[];
}

/** Como `storeNames`, avisando quando a cópia é de outra pessoa da família. */
export function copyStores(item: Owned): string {
  const names = item.copies.map((copy) =>
    copy.family ? t("{nome} (da família)", { nome: STORE_NAME[copy.store] }) : STORE_NAME[copy.store],
  );
  return [...new Set(names)].join(" + ");
}

/** "Instalado", ou "Instalado pela GOG" quando há cópias em mais de uma loja. */
export function installedLabel(item: Owned): string | undefined {
  const copy = item.copies.find((c) => c.installed);
  if (!copy) return undefined;
  return new Set(item.copies.map((c) => c.store)).size > 1
    ? t("Instalado pela {nome}", { nome: STORE_NAME[copy.store] })
    : t("Instalado");
}

export const isInstalled = (item: Owned) => item.copies.some((copy) => copy.installed);

/** A moeda de quem não escolheu nenhuma. */
export const LOCAL_CURRENCY = { pt: "BRL", en: "USD", es: "EUR" }[language];

export const money = (cents: number, currency = LOCAL_CURRENCY) =>
  new Intl.NumberFormat(locale, { style: "currency", currency }).format(cents / 100);

/**
 * Lê um valor escrito à mão: "1.500", "1.500,90", "R$ 30", "19.99". `null` se não for
 * um valor. Três dígitos depois do último separador são milhares.
 */
export function cents(text: string): number | null {
  const plain = text.replace(/^\s*[^\d\s-]{1,4}\s*|\s*[^\d\s]{1,6}\s*$/g, "").replace(/\s/g, "");
  const parts = /^(\d{1,3}(?:[.,]\d{3})+|\d+)(?:[.,](\d{1,2}))?$/.exec(plain);
  if (!parts) return null;
  return Number(parts[1].replace(/[.,]/g, "")) * 100 + Number((parts[2] ?? "").padEnd(2, "0"));
}

const date = new Intl.DateTimeFormat(locale, { day: "2-digit", month: "2-digit", year: "numeric", timeZone: "UTC" });
const localDate = new Intl.DateTimeFormat(locale, { day: "2-digit", month: "2-digit", year: "numeric" });
/**
 * "2026-03-09" no formato do idioma (09/03/2026 em português). Uma data sem hora não
 * passa por fuso; uma com hora vem em UTC e vira o dia no relógio da pessoa.
 */
export const day = (iso: string) =>
  iso.length > 10 ? localDate.format(moment(iso)) : date.format(new Date(`${iso}T00:00:00Z`));
