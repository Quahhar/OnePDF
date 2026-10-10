/**
 * The languages OnePDF speaks, and the words it shows in each.
 *
 * Words are written in English where they are used, and shown through
 * {@link t}: `t("Open file")`. The English is the key; each language's
 * catalog (`ui/<locale>.ts`) maps it to that language's words. A string with
 * something filled in names it in braces: `t("Opening {name}…", { name })`.
 * A count that decides the wording goes through {@link tn}, which picks the
 * form the language's own plural rules ask for.
 *
 * Text that is written in one place and shown in another (a tool's label in
 * a table, shown in a list) is marked where it is written with {@link msg},
 * which changes nothing, so `npm run i18n` finds it, and translated where it
 * is shown with `t(label)`.
 *
 * One language is in use at a time: the page's own, from its address
 * (`/onepdf/es/…` is Spanish). It is set before anything is drawn
 * ({@link setLocale} before the first render in the browser, and before each
 * page is drawn when the site is published), so the words a page is
 * published with are the words the browser draws over them.
 */

export const locales = ["en", "es", "pt", "fr", "de"] as const;
export type Locale = (typeof locales)[number];

export const defaultLocale: Locale = "en";

export interface LocaleInfo {
  /** The language's name in itself, for the language menu. */
  name: string;
  /** `<html lang>`, `hreflang` and Intl's tag. */
  tag: string;
  /** Open Graph's `og:locale`. */
  ogLocale: string;
}

export const localeInfo: Record<Locale, LocaleInfo> = {
  en: { name: "English", tag: "en", ogLocale: "en_US" },
  es: { name: "Español", tag: "es", ogLocale: "es_ES" },
  pt: { name: "Português", tag: "pt-BR", ogLocale: "pt_BR" },
  fr: { name: "Français", tag: "fr", ogLocale: "fr_FR" },
  de: { name: "Deutsch", tag: "de", ogLocale: "de_DE" },
};

export const isLocale = (value: string): value is Locale => (locales as readonly string[]).includes(value);

/** A language's words: the English as the key, theirs as the value. */
export type Catalog = Readonly<Record<string, string>>;

let current: Locale = defaultLocale;
let words: Catalog = {};
const catalogs: Partial<Record<Locale, Catalog>> = { en: {} };

/** The language in use. */
export function locale(): Locale {
  return current;
}

/** Hands a language's catalog over once it is loaded ({@link loadLocale}). */
export function provideCatalog(target: Locale, catalog: Catalog): void {
  catalogs[target] = catalog;
  if (target === current) words = catalog;
}

/**
 * Speak `target` from now on. Its catalog must have been provided: a
 * language whose words are not here would draw English under its own name.
 */
export function setLocale(target: Locale): void {
  const catalog = catalogs[target];
  if (!catalog) throw new Error(`The ${target} catalog is not loaded`);
  current = target;
  words = catalog;
}

/** Marks text to translate where it is shown, not here. Returns it unchanged. */
export const msg = <T extends string>(text: T): T => text;

const fill = (text: string, values?: Readonly<Record<string, string | number>>) =>
  values ? text.replace(/\{(\w+)\}/g, (whole, name: string) => (name in values ? String(values[name]) : whole)) : text;

/** `text` in the language in use, with `{name}`s filled from `values`. */
export function t(text: string, values?: Readonly<Record<string, string | number>>): string {
  return fill(words[text] ?? text, values);
}

/**
 * Text that depends on a count: `tn("{n} page", "{n} pages", count)`. The
 * language's own rules pick the form (French says "0 page", English "0
 * pages"); `{n}` is the count, written the language's way.
 */
export function tn(one: string, other: string, n: number, values?: Readonly<Record<string, string | number>>): string {
  const form = new Intl.PluralRules(localeInfo[current].tag).select(n) === "one" ? one : other;
  return t(form, { n: formatNumber(n), ...values });
}

/** A number written the language's way: 1,234 or 1.234 or 1 234. */
export function formatNumber(n: number, options?: Intl.NumberFormatOptions): string {
  return new Intl.NumberFormat(localeInfo[current].tag, options).format(n);
}

/** Where each language's catalog comes from: fetched only by a visitor who reads it. */
const loaders: Record<Exclude<Locale, "en">, () => Promise<{ catalog: Catalog }>> = {
  es: () => import("./ui/es"),
  pt: () => import("./ui/pt"),
  fr: () => import("./ui/fr"),
  de: () => import("./ui/de"),
};

/** Fetch a language's catalog, once, and provide it. */
export async function loadLocale(target: Locale): Promise<void> {
  if (catalogs[target]) return;
  if (target === "en") return;
  provideCatalog(target, (await loaders[target]()).catalog);
}

/** The language an address is in: `/onepdf/es/merge-pdf` is Spanish, given the site's folder. */
export function localeOfPath(path: string, base: string): Locale {
  const inside = base !== "" && path.startsWith(base) ? path.slice(base.length) : path;
  const first = inside.replace(/^\/+/, "").split("/")[0] ?? "";
  return isLocale(first) && first !== defaultLocale ? first : defaultLocale;
}
