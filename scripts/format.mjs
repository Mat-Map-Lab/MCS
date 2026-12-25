// Formats Rust (rustfmt, rustfmt.toml), a whole file at a time, and only the files you change: the
// library crates aren't all formatted yet, so files catch up as they are edited
// (.agents/skills/mcs-format/SKILL.md).
//   node scripts/format.mjs                  files changed against origin/main, committed or not
//   node scripts/format.mjs <files…>      those files
//   node scripts/format.mjs --all         every file (the one-time reformat, not done yet)
//   node scripts/format.mjs --done        every file but those of the crates in NOT_YET (CI, with --check)
//   --check                         report, don't write; exit 1 if a file would change
//   --base <ref>                    files changed since <ref> instead of origin/main (CI: the PR's base)
//   --staged                        the pre-commit hook (.githooks/pre-commit): the staged files;
//                                   fully staged ones are formatted and staged again, partly staged
//                                   ones only checked (formatting them would stage the rest too)
// Rust goes through rustfmt's stdin so one file is formatted, not the modules it declares.
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const RUSTFMT_CONFIG = path.join(ROOT, "rustfmt.toml");

/** Crates with files not formatted yet. Never add one: a new crate is formatted from its first
 *  commit. Take one out when all its files are. */
const NOT_YET = ["convert", "dataflash", "joystick", "logic", "map", "mission", "net", "plugin", "serve", "util", "vehicle"].map((c) => `crates/mcs-${c}/`);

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

/** Runs rustfmt on the text: { error } when it didn't start, else { status, stdout, stderr }. */
const rustfmt = (text) =>
  new Promise((done) => {
    const p = spawn("rustfmt", ["--config-path", RUSTFMT_CONFIG, "--emit", "stdout"]);
    let stdout = "";
    let stderr = "";
    p.stdout.setEncoding("utf8").on("data", (d) => (stdout += d));
    p.stderr.setEncoding("utf8").on("data", (d) => (stderr += d));
    p.on("error", (error) => done({ error }));
    p.on("close", (status) => done({ status, stdout, stderr }));
    p.stdin.on("error", () => {}); // it stopped reading: its status and message say why
    p.stdin.end(text);
  });

let rustfmtMissing = false;
/** The formatted text, or throws with rustfmt's message. Null: skipped. */
async function format(file, k, text) {
  if (k === "rust") {
    if (rustfmtMissing) return null;
    const r = await rustfmt(text);
    if (r.error) {
      if (!rustfmtMissing) console.warn("format: rustfmt not found (rustup component add rustfmt): Rust files skipped.");
      rustfmtMissing = true;
      return null;
    }
    if (r.status !== 0) throw new Error(r.stderr.trim() || `rustfmt ended with ${r.status}`);
    return r.stdout;
  }
  return null;
}

let files;
let partly = new Set();
if (staged) {
  files = diffFiles("--cached");
  partly = new Set(lines(git("diff", "-z", "--name-only")));
} else if (flag("--all")) {
  files = lines(git("ls-files", "-z"));
} else if (flag("--done")) {
  files = lines(git("ls-files", "-z")).filter((f) => !NOT_YET.some((dir) => f.startsWith(dir)));
} else if (named.length) {
  files = named.map((f) => path.relative(ROOT, path.resolve(f)).split(path.sep).join("/"));
} else {
  files = changedFiles();
}
const kinds = new Map();
for (const f of new Set(files)) {
  if (!fs.existsSync(path.join(ROOT, f))) continue;
  if (f.endsWith(".rs")) kinds.set(f, "rust");
}
files = [...kinds.keys()];

// Several at a time; what they say comes below, in order.
const results = new Map();
const waiting = [...files];
async function work() {
  for (let file; (file = waiting.shift()); ) {
    // A partly staged file is checked as staged (the index's copy), never written.
    const fromIndex = staged && partly.has(file);
    const text = fromIndex ? git("show", `:${file}`) : fs.readFileSync(path.join(ROOT, file), "utf8");
    try {
      results.set(file, { fromIndex, text, out: await format(file, kinds.get(file), text) });
    } catch (error) {
      results.set(file, { error });
    }
  }
}
await Promise.all(Array.from({ length: Math.min(8, os.availableParallelism()) }, work));

const unformatted = [];
const failed = [];
const written = [];
const skipped = [];
const ok = [];
for (const file of files) {
  const { error, fromIndex, text, out } = results.get(file);
  if (error) {
    failed.push(`${file}: ${String(error.message ?? error).split("\n")[0]}`);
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
  for (const f of skipped) console.log(`  skipped     ${f} (no rustfmt)`);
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
if (!checked) console.log("format: no Rust files");
else
  console.log(
    `format: ${checked} file${checked === 1 ? "" : "s"} (rustfmt)${counts.length ? ": " + counts.map(([n, w]) => `${n} ${w}`).join(", ") : ""}`,
  );
for (const f of failed) console.error(`format: could not format ${f}`);
if (unformatted.length) {
  console.error(`format: not formatted:\n${unformatted.map((f) => `  ${f}`).join("\n")}`);
  console.error(
    staged
      ? "These are partly staged: stage them whole, or run `node scripts/format.mjs <file>` and stage the result."
      : "Run `node scripts/format.mjs` (or `node scripts/format.mjs <file>`) and commit the result.",
  );
}
process.exit(unformatted.length || failed.length ? 1 : 0);
