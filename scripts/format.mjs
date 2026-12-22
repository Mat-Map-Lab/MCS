// `npm run format`: formats Rust (rustfmt, rustfmt.toml) and every file type Prettier
// knows (TS, JS, CSS, JSON, YAML, HTML, Markdown: .prettierrc.json, minus .prettierignore), a
// whole file at a time, and only the files you change: the repository isn't formatted yet, so
// files catch up as they are edited (.agents/skills/mcs-format/SKILL.md).
//   npm run format                  files changed against origin/main, committed or not
//   npm run format -- <files…>      those files
//   npm run format -- --all         every file (the one-time reformat, not done yet)
//   --check                         report, don't write; exit 1 if a file would change
//   --base <ref>                    files changed since <ref> instead of origin/main (CI: the PR's base)
//   --staged                        the pre-commit hook (.githooks/pre-commit): the staged files;
//                                   fully staged ones are formatted and staged again, partly staged
//                                   ones only checked (formatting them would stage the rest too)
// Rust goes through rustfmt's stdin so one file is formatted, not the modules it declares.
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const RUSTFMT_CONFIG = path.join(ROOT, "rustfmt.toml");

const args = process.argv.slice(2);
const flag = (f) => args.includes(f);
const check = flag("--check");
const staged = flag("--staged");
const baseAt = args.indexOf("--base");
const base = baseAt >= 0 ? args[baseAt + 1] : null;
const named = args.filter((a, i) => !a.startsWith("--") && !(baseAt >= 0 && i === baseAt + 1));

const git = (...a) => execFileSync("git", a, { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20 });
const lines = (out) => out.split("\0").filter(Boolean);
/** The files a `git diff` (args: what it compares) adds or changes. A file only moved or renamed,
 *  its content unchanged (R100), isn't one: moving a folder doesn't make its files yours to format. */
function diffFiles(...args) {
  const out = lines(git("diff", "-z", "--name-status", "--diff-filter=ACMR", ...args));
  const files = [];
  for (let i = 0; i < out.length;) {
    const status = out[i++];
    if (status[0] === "R" || status[0] === "C") {
      i++; // the old path
      const file = out[i++];
      if (status !== "R100") files.push(file);
    } else files.push(out[i++]);
  }
  return files;
}

/** Says what is compared: the base, the head, the commits between them and uncommitted changes.
 *  In CI the head is GitHub's merge commit of the PR into its target and the base its first
 *  parent (the target's tip), so the commits listed are the PR's. */
function logRange(ref, mergeBase) {
  const MAX_COMMITS = 30;
  const describe = (rev) => git("log", "-1", "--format=%h %s", rev).trim();
  const refSha = git("rev-parse", ref).trim();
  const baseNote = refSha === mergeBase ? "" : ` (where HEAD left ${ref}, now at ${refSha.slice(0, 9)})`;
  const commits = git("log", "--no-merges", "--format=%h %s", `${mergeBase}..HEAD`).split("\n").filter(Boolean);
  const out = ["format: checking the files changed between", `  base  ${ref}: ${describe(mergeBase)}${baseNote}`, `  head  HEAD: ${describe("HEAD")}`];
  out.push(`  ${commits.length} commit${commits.length === 1 ? "" : "s"} in between (merge commits not listed)${commits.length ? ":" : ""}`);
  for (const c of commits.slice(0, MAX_COMMITS)) out.push(`    ${c}`);
  if (commits.length > MAX_COMMITS) out.push(`    … and ${commits.length - MAX_COMMITS} more`);
  if (git("status", "--porcelain").trim()) out.push("  plus uncommitted and untracked changes in the working tree");
  console.log(out.join("\n"));
}

function changedFiles() {
  let ref = base ?? "origin/main";
  if (!base) {
    try {
      git("rev-parse", "--verify", "--quiet", ref);
    } catch {
      ref = "main";
    }
  }
  const mergeBase = git("merge-base", ref, "HEAD").trim();
  logRange(ref, mergeBase);
  return [...diffFiles(mergeBase), ...lines(git("ls-files", "-z", "--others", "--exclude-standard"))];
}

let prettier = null;
async function loadPrettier() {
  try {
    prettier ??= await import("prettier");
  } catch {
    console.error("format: Prettier isn't installed: run `npm install`.");
    process.exit(1);
  }
  return prettier;
}

/** Which formatter a file goes to: "rust", "prettier", "ignored" (Prettier knows the type but
 *  .gitignore / .prettierignore leave it out: listed as skipped), or null (no formatter: not listed). */
async function kind(file) {
  if (file.endsWith(".rs")) return "rust";
  const p = await loadPrettier();
  const abs = path.join(ROOT, file);
  const info = await p.getFileInfo(abs, { ignorePath: [path.join(ROOT, ".gitignore"), path.join(ROOT, ".prettierignore")] });
  if (!info.ignored) return info.inferredParser ? "prettier" : null;
  // An ignored file gets no parser: ask again without the ignore files.
  return (await p.getFileInfo(abs, { ignorePath: [] })).inferredParser ? "ignored" : null;
}

let rustfmtMissing = false;
/** The formatted text, or throws with rustfmt's / Prettier's message. Null: skipped. */
async function format(file, k, text) {
  const abs = path.join(ROOT, file);
  if (k === "ignored") return null;
  if (k === "rust") {
    if (rustfmtMissing) return null;
    const r = spawnSync("rustfmt", ["--config-path", RUSTFMT_CONFIG, "--emit", "stdout"], { input: text, encoding: "utf8", maxBuffer: 64 << 20 });
    if (r.error) {
      rustfmtMissing = true;
      console.warn("format: rustfmt not found (rustup component add rustfmt): Rust files skipped.");
      return null;
    }
    if (r.status !== 0) throw new Error(r.stderr.trim());
    return r.stdout;
  }
  const p = await loadPrettier();
  const options = (await p.resolveConfig(abs)) ?? {};
  return p.format(text, { ...options, filepath: abs });
}

let files;
let partly = new Set();
if (staged) {
  files = diffFiles("--cached");
  partly = new Set(lines(git("diff", "-z", "--name-only")));
} else if (flag("--all")) {
  files = lines(git("ls-files", "-z"));
} else if (named.length) {
  files = named.map((f) => path.relative(ROOT, path.resolve(f)).split(path.sep).join("/"));
} else {
  files = changedFiles();
}
const kinds = new Map();
for (const f of new Set(files)) {
  if (!fs.existsSync(path.join(ROOT, f))) continue;
  const k = await kind(f);
  if (k) kinds.set(f, k);
}
files = [...kinds.keys()];

const unformatted = [];
const failed = [];
const written = [];
const skipped = [];
const ok = [];
for (const file of files) {
  // A partly staged file is checked as staged (the index's copy), never written.
  const fromIndex = staged && partly.has(file);
  const text = fromIndex ? git("show", `:${file}`) : fs.readFileSync(path.join(ROOT, file), "utf8");
  let out;
  try {
    out = await format(file, kinds.get(file), text);
  } catch (e) {
    failed.push(`${file}: ${String(e.message ?? e).split("\n")[0]}`);
    continue;
  }
  if (out === null) {
    skipped.push(file);
    continue;
  }
  if (out === text) {
    ok.push(file);
    continue;
  }
  if (check || fromIndex) unformatted.push(file);
  else {
    fs.writeFileSync(path.join(ROOT, file), out);
    written.push(file);
  }
}

if (staged && written.length) git("add", "--", ...written);
// Every file and what happened to it, except in the hook (there only what changed), so a pass
// says what was checked.
if (!staged) {
  for (const f of ok) console.log(`  ok          ${f}`);
  for (const f of skipped) console.log(`  skipped     ${f} (in .prettierignore / .gitignore, or no rustfmt)`);
}
for (const f of written) console.log(`  formatted   ${f}`);
const counts = [
  [ok.length, "already formatted"],
  [written.length, "formatted"],
  [unformatted.length, "not formatted"],
  [failed.length, "failed"],
  [skipped.length, "skipped"],
].filter(([n]) => n);
const checked = files.length;
if (!checked) console.log("format: no files rustfmt or Prettier formats");
else
  console.log(
    `format: ${checked} file${checked === 1 ? "" : "s"} (rustfmt, Prettier)${counts.length ? ": " + counts.map(([n, w]) => `${n} ${w}`).join(", ") : ""}`,
  );
for (const f of failed) console.error(`format: could not format ${f}`);
if (unformatted.length) {
  console.error(`format: not formatted:\n${unformatted.map((f) => `  ${f}`).join("\n")}`);
  console.error(
    staged
      ? "These are partly staged: stage them whole, or run `npm run format -- <file>` and stage the result."
      : "Run `npm run format` (or `npm run format -- <file>`) and commit the result.",
  );
}
process.exit(unformatted.length || failed.length ? 1 : 0);
