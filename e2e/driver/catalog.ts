// The UI's message catalogs (src/locales/<locale>/**/*.po), read the way Lingui compiles them:
// what a language shows for a message, and every message id (a build that shows ids instead of text,
// like 0.9.0 did, shows these).
import { generateMessageId } from "@lingui/message-utils/generateMessageId";
import { catalogNames, readCatalog as readFile } from "../../scripts/lib/i18n-catalogs.mjs";

interface Entry {
  context?: string;
  message: string;
  translation: string;
}

const readCatalog = (locale: string): Entry[] => catalogNames(locale).flatMap((name) => readFile(locale, name));

const cache = new Map<string, Entry[]>();
const catalog = (locale: string) => cache.get(locale) ?? cache.set(locale, readCatalog(locale)).get(locale)!;

/** What `locale` shows for `message` (in `context`). */
export function translate(locale: string, message: string, context?: string): string {
  if (locale === "en") return message;
  const e = catalog(locale).find((x) => x.message === message && x.context === context);
  if (!e) throw new Error(`No message "${message}"${context ? ` (${context})` : ""} in the ${locale} catalog`);
  return e.translation || message; // not translated yet: shown in English
}

/** The id of every message in the UI. */
export function messageIds(): Set<string> {
  return new Set(catalog("en").map((e) => generateMessageId(e.message, e.context)));
}
