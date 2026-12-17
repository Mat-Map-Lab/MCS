// `npm run format`: formats Rust (rustfmt, src-tauri/rustfmt.toml) and TS / JS (Prettier,
// .prettierrc.json), a whole file at a time, and only the files you change: the repository isn't
// formatted yet, so files catch up as they are edited (.agents/skills/mcs-format/SKILL.md).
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
const RUSTFMT_CONFIG = path.join(ROOT, "src-tauri", "rustfmt.toml");
const PRETTIER_EXT = new Set([".ts", ".tsx", ".mts", ".cts", ".js", ".mjs", ".cjs"]);

const args = process.argv.slice(2);
const flag = (f) => args.includes(f);
const check = flag("--check");
const staged = flag("--staged");
const baseAt = args.indexOf("--base");
const base = baseAt >= 0 ? args[baseAt + 1] : null;
const named = args.filter((a, i) => !a.startsWith("--") && !(baseAt >= 0 && i === baseAt + 1));

const git = (...a) => execFileSync("git", a, { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20 });
const lines = (out) => out.split("\0").filter(Boolean);
const kind = (f) => (f.endsWith(".rs") ? "rust" : PRETTIER_EXT.has(path.extname(f)) ? "prettier" : null);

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
  console.log(`format: files changed since ${ref} (${mergeBase.slice(0, 10)})`);
  return [...lines(git("diff", "-z", "--name-only", "--diff-filter=ACMR", mergeBase)), ...lines(git("ls-files", "-z", "--others", "--exclude-standard"))];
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

let rustfmtMissing = false;
/** The formatted text, or throws with rustfmt's / Prettier's message. Null: not ours to format. */
async function format(file, text) {
  const abs = path.join(ROOT, file);
  if (kind(file) === "rust") {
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
  const info = await p.getFileInfo(abs, { ignorePath: [path.join(ROOT, ".gitignore"), path.join(ROOT, ".prettierignore")] });
  if (info.ignored || !info.inferredParser) return null;
  const options = (await p.resolveConfig(abs)) ?? {};
  return p.format(text, { ...options, filepath: abs });
}

let files;
let partly = new Set();
if (staged) {
  files = lines(git("diff", "-z", "--cached", "--name-only", "--diff-filter=ACMR"));
  partly = new Set(lines(git("diff", "-z", "--name-only")));
} else if (flag("--all")) {
  files = lines(git("ls-files", "-z"));
} else if (named.length) {
  files = named.map((f) => path.relative(ROOT, path.resolve(f)).split(path.sep).join("/"));
} else {
  files = changedFiles();
}
files = [...new Set(files)].filter((f) => kind(f) && fs.existsSync(path.join(ROOT, f)));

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
    out = await format(file, text);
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
  for (const f of skipped) console.log(`  skipped     ${f} (ignored, or no rustfmt)`);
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
if (!checked) console.log("format: no Rust or TS / JS files to check");
else
  console.log(
    `format: ${checked} file${checked === 1 ? "" : "s"} (Rust, TS / JS)${counts.length ? ": " + counts.map(([n, w]) => `${n} ${w}`).join(", ") : ""}`,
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
