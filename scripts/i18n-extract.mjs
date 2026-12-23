// `npm run i18n:extract`: collects the UI's messages into src/locales/<locale>/<folder>.po
// (scripts/lib/i18n-catalogs.mjs), then does what Lingui doesn't: a message that is new to a catalog
// takes its translation from any other catalog that had it (a source moved to another folder, a message
// now used in two), and the catalogs of folders that are gone are deleted.
//
// It also splits the one messages.po each language had before: on a branch from then, merge main, keep
// the branch's messages.po files, and run this.
//
// `--check` (`npm run check:i18n`, after `lingui check sync`) changes nothing: it fails on a leftover
// catalog and on a message translated differently in two folders.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { LOCALES_DIR, catalogFile, catalogGroups, catalogNames, conflicts, messageKey, readCatalog } from "./lib/i18n-catalogs.mjs";

const check = process.argv.includes("--check");
const groups = new Set(catalogGroups().map((g) => g.name));
const locales = fs.readdirSync(LOCALES_DIR).filter((d) => fs.statSync(path.join(LOCALES_DIR, d)).isDirectory());
const leftovers = (locale) => catalogNames(locale).filter((n) => !groups.has(n));

if (!check) {
  // Every translation there is, before Lingui drops those whose source moved.
  const known = new Map();
  const original = new Map();
  for (const locale of locales) {
    const byMessage = new Map();
    for (const name of catalogNames(locale)) {
      const text = fs.readFileSync(catalogFile(locale, name), "utf8");
      original.set(catalogFile(locale, name), text);
      if (/^(<{7}|={7}|>{7})/m.test(text)) {
        console.error(`src/locales/${locale}/${name}.po has merge conflict markers: resolve them first.`);
        process.exit(1);
      }
      for (const e of readCatalog(locale, name)) {
        if (e.translation && !byMessage.has(messageKey(e))) byMessage.set(messageKey(e), e.raw);
      }
    }
    known.set(locale, byMessage);
  }

  const cli = path.join(LOCALES_DIR, "../../node_modules/@lingui/cli/dist/lingui.js");
  const run = spawnSync(process.execPath, [cli, "extract", "--clean"], { stdio: ["ignore", "ignore", "inherit"] });
  if (run.status !== 0) {
    // Lingui writes what it could read: put the catalogs back, or translations are lost.
    for (const locale of locales) {
      for (const file of catalogNames(locale).map((n) => catalogFile(locale, n))) if (!original.has(file)) fs.rmSync(file);
    }
    for (const [file, text] of original) fs.writeFileSync(file, text);
    console.error("Extracting failed (above): the catalogs are unchanged.");
    process.exit(run.status ?? 1);
  }

  for (const locale of locales) {
    let filled = 0;
    for (const name of catalogNames(locale)) {
      if (!groups.has(name)) continue;
      const file = catalogFile(locale, name);
      const before = fs.readFileSync(file, "utf8");
      let text = before;
      for (const e of readCatalog(locale, name)) {
        const raw = known.get(locale).get(messageKey(e));
        if (e.translation || !raw) continue;
        text = text.replace(e.block, () => e.block.replace(/^msgstr ""$/m, () => `msgstr ${raw}`));
        filled++;
      }
      if (text !== before) fs.writeFileSync(file, text);
    }
    const gone = leftovers(locale);
    for (const name of gone) fs.rmSync(catalogFile(locale, name));
    const all = catalogNames(locale).flatMap((n) => readCatalog(locale, n));
    const missing = new Set(all.filter((e) => !e.translation).map(messageKey)).size;
    const notes = [filled && `${filled} translations carried over`, gone.length && `deleted ${gone.join(", ")}`].filter(Boolean);
    console.log(
      `${locale}: ${new Set(all.map(messageKey)).size} messages` +
        (locale === "pseudo" ? "" : `, ${missing} untranslated`) +
        (notes.length ? ` (${notes.join("; ")})` : ""),
    );
  }
}

let problems = 0;
for (const locale of locales) {
  for (const name of leftovers(locale)) {
    console.error(`src/locales/${locale}/${name}.po belongs to no folder of src/: run \`npm run i18n:extract\`.`);
    problems++;
  }
  for (const m of conflicts(locale, [...groups])) {
    console.error(
      `${locale}: "${m.message}"${m.context ? ` (${m.context})` : ""} is translated differently: ` +
        m.in.map((x) => `${x.name}.po "${x.translation}"`).join(", "),
    );
    problems++;
  }
}
if (problems) process.exitCode = 1;
