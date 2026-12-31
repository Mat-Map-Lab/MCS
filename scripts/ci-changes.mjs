// Decides which jobs of .github/workflows/check.yml run, and says what changed and why each job runs
// or is skipped: in the log, and on GitHub on the run's summary page.
//   node scripts/ci-changes.mjs                 what a PR of this branch's commits would run
//   node scripts/ci-changes.mjs --base <ref>   compared with <ref> instead of origin/main
// On GitHub, check.yml sets EVENT (what started the run) and PACKAGES ("true": the packages were asked
// for). A PR is checked out as its merge commit, whose first parent is the base.
// A new job: add it to JOBS here, and to check.yml.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");

/** Files the app's jobs don't look at: a PR of only these skips them. */
const NOT_APP = /^(site\/|\.agents\/.*\.md$|(AGENTS|CLAUDE)\.md$)/;
/** Files the packages are made or tested with: a PR that changes one builds and installs them. */
const PACKAGING =
  /^(packaging\/|scripts\/(package|build-web|try-web|try-screens|own-files|download|build-tools|fetch-[a-z-]+|set-version)\.mjs$|build\.rs$|\.github\/(workflows\/build\.yml$|actions\/linux-deps\/))/;
/** The tables of Cargo.toml the packages are made from: not every dependency update builds them. */
const PACKAGING_TABLE = /^\[(package\.metadata|profile\.(release|dist))[\].]/;

/** The jobs, and the decision each follows (none: it always runs). */
const JOBS = [
  ["Router and skills", null],
  ["Lint (Windows, Linux)", "app"],
  ["Rust tests (Windows, Linux)", "app"],
  ["Compiles for the browser", "app"],
  ["Third-party notices", "app"],
  ["Packages, built and installed", "packages"],
];

/** Where a file belongs, for the summary: the first that matches. */
const AREAS = [
  [/^site\//, "Website (site/)"],
  [/^(\.agents\/|(AGENTS|CLAUDE)\.md$)/, "Agents' instructions"],
  [/^\.github\//, "CI and GitHub (.github/)"],
  [/^packaging\//, "Packaging (packaging/)"],
  [/^scripts\//, "Scripts (scripts/)"],
  [/^docs\//, "Docs (docs/)"],
  [/^src\//, "App (src/)"],
  [/^crates\/(?:.*?\/)?(mcs-[a-z0-9-]+)\//, (m) => `Crate ${m[1]}`],
  [/^Cargo\.(toml|lock)$/, "Dependencies and build settings (Cargo.toml, Cargo.lock)"],
  [/^/, "Other"],
];

const git = (...a) => execFileSync("git", a, { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20 });
/** A file name as shown: nothing in it can end the code it is in, or start a line of the log. */
const shown = (file) => file.replace(/[\x00-\x1f\x7f`|]/g, "?");
const count = (list) => `${list.length} ${list.length === 1 ? "file" : "files"}`;
const suchAs = (list) => `${count(list)}, such as \`${shown(list[0])}\``;

/** The files changed since `base`: `{ status, file }`, a renamed one as deleted and added. */
function changedFiles(base) {
  const out = git("diff", "-z", "--name-status", "--no-renames", base, "HEAD").split("\0");
  const files = [];
  for (let i = 0; i + 1 < out.length; i += 2) files.push({ status: out[i], file: out[i + 1] });
  return files;
}

/** The lines of Cargo.toml at `ref` that the packages are made from. */
function packagingSettings(ref) {
  let keep = false;
  const lines = git("show", `${ref}:Cargo.toml`).split(/\r?\n/);
  return lines.filter((line) => (line.startsWith("[") ? (keep = PACKAGING_TABLE.test(line)) : keep)).join("\n");
}

/** Whether the app's jobs run, and why. */
function decideApp(names) {
  if (names.length === 0) return { run: true, why: "No changed files found: checked to be safe" };
  const app = names.filter((f) => !NOT_APP.test(f));
  if (app.length === 0) return { run: false, why: "Only the website or the agents' instructions changed" };
  return { run: true, why: `Changed outside the website and the agents' instructions: ${suchAs(app)}` };
}

/** Whether the packages are built, and why. */
function decidePackages(names, base) {
  const why = [];
  const files = names.filter((f) => PACKAGING.test(f));
  if (files.length > 0) why.push(suchAs(files));
  if (packagingSettings(base) !== packagingSettings("HEAD")) why.push("the package metadata or release profile in `Cargo.toml`");
  if (why.length === 0) return { run: false, why: "Nothing the packages are made with changed" };
  return { run: true, why: `Packaging changed: ${why.join("; ")}` };
}

function whatChanged(files, base) {
  const areas = new Map();
  for (const { file } of files) {
    const [pattern, name] = AREAS.find(([p]) => p.test(file));
    const area = typeof name === "string" ? name : name(file.match(pattern));
    areas.set(area, (areas.get(area) ?? 0) + 1);
  }
  return [
    "### What changed",
    "",
    git("diff", "--shortstat", "--no-renames", base, "HEAD").trim() || "Nothing",
    "",
    "| Area | Files |",
    "|---|---|",
    ...[...areas].sort(([a], [b]) => a.localeCompare(b)).map(([area, n]) => `| ${area} | ${n} |`),
    "",
    "<details><summary>Every file (A added, M modified, D deleted)</summary>",
    "",
    "```",
    ...files.map(({ status, file }) => `${status}  ${shown(file)}`),
    "```",
    "",
    "</details>",
    "",
  ];
}

const event = process.env.EVENT;
const baseAt = process.argv.indexOf("--base");
const report = [];
let decisions;
if (!event || event === "pull_request") {
  const ref = baseAt >= 0 ? process.argv[baseAt + 1] : event ? "HEAD^1" : "origin/main";
  const base = git("merge-base", ref, "HEAD").trim();
  const files = changedFiles(base);
  const names = files.map((f) => f.file);
  decisions = { app: decideApp(names), packages: decidePackages(names, base) };
  report.push(...whatChanged(files, base));
} else {
  const asked = process.env.PACKAGES === "true";
  decisions = {
    app: { run: true, why: `Not a pull request (${event}): the app is always checked` },
    packages: { run: asked, why: asked ? "Asked for when the run was started" : "Not a pull request, and not asked for" },
  };
}

report.push("### What is tested because of it", "", "| Job | This run | Why |", "|---|---|---|");
for (const [job, key] of JOBS) {
  const { run, why } = key ? decisions[key] : { run: true, why: "Always" };
  report.push(`| ${job} | ${run ? "runs" : "skipped"} | ${why} |`);
}
const text = `${report.join("\n")}\n`;
process.stdout.write(text);
if (process.env.GITHUB_STEP_SUMMARY) fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, text);
if (process.env.GITHUB_OUTPUT) {
  const outputs = Object.entries(decisions).map(([key, { run }]) => `${key}=${run}\n`);
  fs.appendFileSync(process.env.GITHUB_OUTPUT, outputs.join(""));
}
