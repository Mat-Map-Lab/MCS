// The UI's message catalogs: src/locales/<locale>/<folder>.po, one for each folder of src/ and one
// for each panel folder (src/panels/plan/ → panels/plan.po), so changes to different parts of the UI
// don't meet in one file. Used by lingui.config.ts, the i18n scripts and e2e/driver/catalog.ts. No
// dependencies: release.yml runs scripts/i18n-missing.mjs without npm ci.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
export const LOCALES_DIR = path.join(root, "src", "locales");
const NOT_UI = new Set(["locales", "test"]);

const folders = (dir) =>
  fs
    .readdirSync(path.join(root, dir), { withFileTypes: true })
    .filter((e) => e.isDirectory())
    .map((e) => e.name)
    .sort();

/** Every catalog: its name (the path under src/locales/<locale>/) and the sources it takes. */
export function catalogGroups() {
  return [
    { name: "main", include: ["src/*.{ts,tsx}"] },
    { name: "panels", include: ["src/panels/*.{ts,tsx}"] },
    ...folders("src/panels").map((d) => ({ name: `panels/${d}`, include: [`src/panels/${d}`] })),
    ...folders("src")
      .filter((d) => d !== "panels" && !NOT_UI.has(d))
      .map((d) => ({ name: d, include: [`src/${d}`] })),
  ];
}

/** The locale's catalog files, as names ("panels/plan"). */
export function catalogNames(locale) {
  return fs
    .readdirSync(path.join(LOCALES_DIR, locale), { recursive: true })
    .map(String)
    .filter((f) => f.endsWith(".po"))
    .map((f) => f.slice(0, -3).replaceAll("\\", "/"))
    .sort();
}

export const catalogFile = (locale, name) => path.join(LOCALES_DIR, locale, `${name}.po`);

/** The entries of a .po file's text, without its header. `raw` is msgstr as written in the file. */
export function parseCatalog(text) {
  const entries = [];
  for (const block of text.split(/\r?\n(?:\r?\n)+/)) {
    const fields = {};
    let current;
    for (const line of block.split(/\r?\n/)) {
      const m = /^(msgctxt|msgid|msgstr) (".*")$/.exec(line);
      if (m) fields[m[1]] = current = [m[2]];
      else if (/^".*"$/.test(line) && current) current.push(line);
      else current = undefined;
    }
    const value = (parts) => parts.map((p) => JSON.parse(p)).join("");
    if (!fields.msgid || value(fields.msgid) === "") continue;
    const msgstr = fields.msgstr ?? ['""'];
    entries.push({
      context: fields.msgctxt && value(fields.msgctxt),
      message: value(fields.msgid),
      translation: value(msgstr),
      raw: msgstr.join("\n"),
      block,
    });
  }
  return entries;
}

/** What makes two entries the same message. */
export const messageKey = (e) => JSON.stringify([e.context ?? null, e.message]);

export const readCatalog = (locale, name) => parseCatalog(fs.readFileSync(catalogFile(locale, name), "utf8"));

/** Messages used in several of the catalogs `among` whose translations differ: the UI would show whichever loads last. */
export function conflicts(locale, among) {
  const seen = new Map();
  for (const name of catalogNames(locale).filter((n) => among.includes(n))) {
    for (const e of readCatalog(locale, name)) {
      const key = messageKey(e);
      if (!seen.has(key)) seen.set(key, { message: e.message, context: e.context, in: [] });
      seen.get(key).in.push({ name, translation: e.translation });
    }
  }
  return [...seen.values()].filter((m) => new Set(m.in.map((x) => x.translation)).size > 1);
}
