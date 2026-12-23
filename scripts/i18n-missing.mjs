// Lists the messages each translated language is missing (an empty msgstr in
// src/locales/<locale>/**/*.po), for the person who has to translate them: printed, and in CI also written
// to the job summary and as a notice on the pull request. A missing message is shown in English, so
// it fails nothing until a release: `--require` (`npm run check:i18n:release`, run by release.yml)
// exits 1 when there is one. No dependencies: release.yml runs it without npm ci.
// .agents/skills/mcs-i18n/SKILL.md.
import fs from "node:fs";
import { catalogNames, messageKey, readCatalog } from "./lib/i18n-catalogs.mjs";

const LOCALES = ["es", "he", "zh-Hans", "pt-BR", "uk", "ja", "de"];

const missing = {};
for (const locale of LOCALES) {
  // A message used in several folders is listed once, with every catalog that lacks it.
  const byMessage = new Map();
  for (const name of catalogNames(locale)) {
    for (const e of readCatalog(locale, name)) {
      if (e.translation) continue;
      const key = messageKey(e);
      if (!byMessage.has(key)) byMessage.set(key, { ...e, files: [] });
      byMessage.get(key).files.push(`${name}.po`);
    }
  }
  missing[locale] = [...byMessage.values()].sort((a, b) => (a.files[0] < b.files[0] ? -1 : a.files[0] > b.files[0] ? 1 : 0));
}

const total = LOCALES.reduce((n, l) => n + missing[l].length, 0);
const lines = [];
if (total === 0) {
  lines.push("Every message is translated in " + LOCALES.join(", ") + ".");
} else {
  lines.push(`### Untranslated messages: ${total}`, "");
  lines.push(
    "Translate each in the file named after it, in `src/locales/<locale>/` (its `msgstr`; the same in each file named), keeping `{placeholders}` and `<0>tags</0>`. " +
      "New or changed text: run `npm run i18n:extract` first. See `.agents/skills/mcs-i18n/SKILL.md`.",
    "",
  );
  for (const locale of LOCALES) {
    if (missing[locale].length === 0) continue;
    lines.push(`**${locale}** (${missing[locale].length})`, "");
    for (const e of missing[locale])
      lines.push(`- \`${e.message.replace(/`/g, "'")}\`` + (e.context ? ` (context: ${e.context})` : "") + `: ${e.files.join(", ")}`);
    lines.push("");
  }
}
const report = lines.join("\n");
console.log(report);
if (process.env.GITHUB_STEP_SUMMARY) fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, report + "\n");

const required = process.argv.includes("--require");
if (total > 0 && process.env.GITHUB_ACTIONS) {
  const counts = LOCALES.filter((l) => missing[l].length > 0).map((l) => `${l} ${missing[l].length}`);
  const what = required ? "a release needs every message translated" : "shown in English until translated; needed before the next release";
  console.log(`::${required ? "error" : "notice"} title=Untranslated messages::${counts.join(", ")}: ${what}. The list is in the job summary.`);
}
if (total > 0 && required) process.exitCode = 1;
