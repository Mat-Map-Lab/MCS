// The UI's texts and their translations (crates/ui/mcs-ui/src/i18n/mod.rs, locales/):
//   node scripts/i18n.mjs                 how many of each language are missing or no longer used
//   node scripts/i18n.mjs --missing de    list them
//   node scripts/i18n.mjs --check         the counts, and fail if any is missing (a release)
//   node scripts/i18n.mjs --update de     add the missing ones to its .po files, empty, to be translated
//                                         (a new language: any new name); drop those no longer used
// For translators, or before a release: a change that adds a text to the code never edits locales/,
// so two of them can't conflict there. No line numbers or dates in the files, for the same reason.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const LOCALES = path.join(ROOT, "locales");
const [mode, language] = process.argv.slice(2);
if (mode && mode !== "--check" && !(["--missing", "--update"].includes(mode) && /^[A-Za-z-]+$/.test(language ?? ""))) {
  console.error("usage: i18n.mjs [--check | --missing <language> | --update <language>]");
  process.exit(2);
}

const STRING = String.raw`"((?:[^"\\]|\\[\s\S])*)"`;
const CALL = new RegExp(String.raw`\b(?:tr|msg)!\(\s*(?:${STRING}\s*=>\s*)?${STRING}(?:\s*\|\s*${STRING}\s*%)?`, "g");
const unescape = (s) => s?.replace(/\\\r?\n\s*/g, "").replace(/\\u\{([0-9a-fA-F]+)\}|\\(.)/g, (_, u, c) => (u ? String.fromCodePoint(parseInt(u, 16)) : { n: "\n", t: "\t" }[c] ?? c));
const quote = (s) => `"${s.replace(/[\\"]/g, "\\$&").replace(/\n/g, "\\n").replace(/\t/g, "\\t")}"`;
const keyOf = (e) => `${e.context}\u0004${e.id}`;

/** Every text in the code, by key, with the .po file it goes in: its crate and top module. */
function inCode() {
  const found = new Map();
  const files = execFileSync("git", ["ls-files", "-co", "--exclude-standard", "src/*.rs", "crates/ui/*.rs"], { cwd: ROOT, encoding: "utf8" });
  for (const file of files.split("\n").filter((f) => f && f !== "crates/ui/mcs-ui/src/i18n/mod.rs" && fs.existsSync(path.join(ROOT, f)))) {
    const [, crate, module] = file.match(/^(?:crates\/ui\/([^/]+)\/)?src\/([^/.]+)/) ?? [];
    if (!module) continue;
    const code = fs.readFileSync(path.join(ROOT, file), "utf8").replace(/^\s*\/\/.*$/gm, "");
    for (const [, context, id, plural] of code.matchAll(CALL)) {
      const e = { context: unescape(context) ?? "", id: unescape(id), plural: unescape(plural) ?? "", file: `${crate ?? "mcs"}/${module}.po` };
      if (!found.has(keyOf(e))) found.set(keyOf(e), e);
    }
  }
  return found;
}

function readPo(file) {
  const all = [];
  for (const block of fs.readFileSync(file, "utf8").split(/\r?\n\s*\r?\n/)) {
    const e = { context: "", id: "", plural: "", texts: [], comments: [] };
    let put = () => {};
    for (const line of block.split(/\r?\n/)) {
      if (line.startsWith("#")) e.comments.push(line);
      const [, word, text] = line.match(/^\s*(msg\w+(?:\[\d\])?)?\s*"(.*)"\s*$/) ?? [];
      if (text === undefined) continue;
      if (word === "msgctxt") put = (t) => (e.context += t);
      else if (word === "msgid") put = (t) => (e.id += t);
      else if (word === "msgid_plural") put = (t) => (e.plural += t);
      else if (word) {
        const at = e.texts.push("") - 1;
        put = (t) => (e.texts[at] += t);
      }
      put(unescape(text));
    }
    if (e.id) all.push(e);
  }
  return all;
}

const poFiles = (dir) =>
  fs.existsSync(dir) ? fs.readdirSync(dir, { recursive: true }).map(String).filter((f) => f.endsWith(".po")).map((f) => f.replaceAll("\\", "/")).sort() : [];

function translated(code) {
  const all = new Map();
  for (const file of poFiles(path.join(LOCALES, code))) {
    for (const e of readPo(path.join(LOCALES, code, file))) if (!all.has(keyOf(e))) all.set(keyOf(e), { ...e, file });
  }
  return all;
}

const done = (e) => e?.texts.length && e.texts.every(Boolean) && !e.comments.some((c) => c.startsWith("#,") && c.includes("fuzzy"));

const code = inCode();
const FORMS = { ja: 1, "zh-Hans": 1, he: 3, uk: 3 };

function update(language) {
  const old = translated(language);
  const files = new Map();
  for (const e of code.values()) {
    const kept = old.get(keyOf(e));
    const texts = kept?.texts ?? Array(e.plural ? (FORMS[language] ?? 2) : 1).fill("");
    if (!files.has(e.file)) files.set(e.file, []);
    files.get(e.file).push({ ...e, texts, comments: kept?.comments ?? [] });
  }
  const dir = path.join(LOCALES, language);
  for (const f of poFiles(dir)) if (!files.has(f)) fs.rmSync(path.join(dir, f));
  for (const [file, entries] of files) {
    // Sorted by the text, not by where it is in the code: moving code changes nothing here.
    entries.sort((a, b) => (keyOf({ context: a.id, id: a.context }) < keyOf({ context: b.id, id: b.context }) ? -1 : 1));
    const blocks = entries.map((e) =>
      [
        ...e.comments,
        ...(e.context ? [`msgctxt ${quote(e.context)}`] : []),
        `msgid ${quote(e.id)}`,
        ...(e.plural ? [`msgid_plural ${quote(e.plural)}`, ...e.texts.map((t, i) => `msgstr[${i}] ${quote(t)}`)] : [`msgstr ${quote(e.texts[0])}`]),
      ].join("\n"),
    );
    const header = `msgid ""\nmsgstr ""\n"Language: ${language}\\n"\n"Content-Type: text/plain; charset=UTF-8\\n"`;
    fs.mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
    fs.writeFileSync(path.join(dir, file), [header, ...blocks].join("\n\n") + "\n");
  }
}

if (mode === "--update") update(language);
for (const l of language ? [language] : fs.readdirSync(LOCALES).sort()) {
  const have = translated(l);
  const missing = [...code.values()].filter((e) => !done(have.get(keyOf(e))));
  const unused = [...have.values()].filter((e) => !code.has(keyOf(e)));
  console.log(`${l}: ${code.size - missing.length} of ${code.size} translated, ${unused.length} no longer used`);
  if (mode === "--check" && missing.length) {
    console.error(`::error::${l}: ${missing.length} texts are not translated: node scripts/i18n.mjs --missing ${l}`);
    process.exitCode = 1;
  }
  if (mode === "--missing") for (const e of missing) console.log(`  ${e.file}: ${e.context ? `[${e.context}] ` : ""}${e.id}`);
}
