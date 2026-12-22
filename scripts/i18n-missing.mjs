// Lists the messages each translated language is missing (src/locales/<locale>/messages.po,
// an empty msgstr), for the person who has to translate them: printed, and in CI also written
// to the job summary and as a notice on the pull request. A missing message is shown in English, so
// it fails nothing until a release: `--require` (`npm run check:i18n:release`, run by release.yml)
// exits 1 when there is one. No dependencies: release.yml runs it without npm ci.
// .agents/skills/mcs-i18n/SKILL.md.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const LOCALES = ["es", "he", "zh-Hans", "pt-BR", "uk", "ja", "de"];

/** The entries of a .po file: msgctxt, msgid, msgstr (continuation lines joined). */
function entries(text) {
  const out = [];
  let cur = {};
  let field = null;
  const unquote = (s) => JSON.parse(s);
  for (const line of text.split(/\r?\n/)) {
    const m = line.match(/^(msgctxt|msgid|msgstr) (".*")$/);
    if (m) {
      // A msgctxt starts an entry; so does a msgid, unless it follows that entry's msgctxt.
      const starts = m[1] === "msgctxt" || (m[1] === "msgid" && !(cur.msgctxt !== undefined && cur.msgid === undefined));
      if (starts) {
        if ("msgstr" in cur) out.push(cur);
        cur = {};
      }
      field = m[1];
      cur[field] = unquote(m[2]);
    } else if (/^".*"$/.test(line) && field) {
      cur[field] += unquote(line);
    } else if (line.trim() === "") {
      field = null;
    }
  }
  if ("msgstr" in cur) out.push(cur);
  return out.filter((e) => e.msgid !== "");
}

const missing = {};
for (const locale of LOCALES) {
  const file = path.join(root, "src", "locales", locale, "messages.po");
  missing[locale] = entries(fs.readFileSync(file, "utf8")).filter((e) => e.msgstr === "");
}

const total = LOCALES.reduce((n, l) => n + missing[l].length, 0);
const lines = [];
if (total === 0) {
  lines.push("Every message is translated in " + LOCALES.join(", ") + ".");
} else {
  lines.push(`### Untranslated messages: ${total}`, "");
  lines.push(
    "Translate each in `src/locales/<locale>/messages.po` (its `msgstr`), keeping `{placeholders}` and `<0>tags</0>`. " +
      "New or changed text: run `npm run i18n:extract` first. See `.agents/skills/mcs-i18n/SKILL.md`.",
    "",
  );
  for (const locale of LOCALES) {
    if (missing[locale].length === 0) continue;
    lines.push(`**${locale}** (${missing[locale].length})`, "");
    for (const e of missing[locale]) lines.push(`- \`${e.msgid.replace(/`/g, "'")}\`` + (e.msgctxt ? ` (context: ${e.msgctxt})` : ""));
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
