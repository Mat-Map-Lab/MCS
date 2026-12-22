// The UI's message catalogs (src/locales/<locale>/messages.po), read the way Lingui compiles them:
// what a language shows for a message, and every message id (a build that shows ids instead of text,
// like 0.9.0 did, shows these).
import { readFileSync } from "node:fs";
import path from "node:path";
import { generateMessageId } from "@lingui/message-utils/generateMessageId";

const LOCALES = path.resolve(import.meta.dirname, "../../src/locales");

interface Entry {
  context?: string;
  message: string;
  translation: string;
}

/** A PO string literal's value (the parts of a multi-line one joined). */
const unquote = (parts: string[]) => parts.map((p) => JSON.parse(p) as string).join("");

function readCatalog(locale: string): Entry[] {
  const text = readFileSync(path.join(LOCALES, locale, "messages.po"), "utf8");
  const entries: Entry[] = [];
  for (const block of text.split(/\r?\n\r?\n/)) {
    const fields: Record<string, string[]> = {};
    let current: string[] | undefined;
    for (const line of block.split(/\r?\n/)) {
      const m = /^(msgctxt|msgid|msgstr) (".*")$/.exec(line);
      if (m) fields[m[1]] = current = [m[2]];
      else if (/^".*"$/.test(line) && current) current.push(line);
      else current = undefined;
    }
    if (!fields.msgid) continue;
    const message = unquote(fields.msgid);
    if (!message) continue; // the header
    entries.push({ context: fields.msgctxt && unquote(fields.msgctxt), message, translation: unquote(fields.msgstr ?? ['""']) });
  }
  return entries;
}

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
