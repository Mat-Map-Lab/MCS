// `npm run check:agents`: keeps AGENTS.md (the router) and .agents/skills/ honest, so agents are
// never sent to a file, script or skill that is gone (the layout follows tangency-labs/solidcraft):
// - every repository path named in AGENTS.md, .agents/skills/README.md or a SKILL.md (in backticks
//   or as a Markdown link) exists; placeholders (`<…>`, `*`) are skipped;
// - every `npm run <script>` names a script in package.json;
// - the AGENTS.md table and the README table each list exactly the skills that have a SKILL.md;
// - each SKILL.md has front matter `name` equal to its folder and a `description`;
// - AGENTS.md stays a router (ROUTER_MAX chars) and skills stay short (SKILL_MAX); `-- --sizes`
//   prints the room left in each (run before committing a skill edit: mcs-skills skill);
// - `.claude/skills`, when present, is the symlink `../.agents/skills` (not a second copy).
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const DIR = ".agents/skills";
const ROUTER_MAX = 5600;
const SKILL_MAX = 4000;
/** Skills written before the size cap. */
const LONG_SKILLS = new Set(["drive-mcs"]);
const problems = [];
const notes = [];
const read = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8").replace(/\r\n/g, "\n");
const exists = (rel) => fs.existsSync(path.join(ROOT, rel));

const skills = fs
  .readdirSync(path.join(ROOT, DIR), { withFileTypes: true })
  .filter((e) => e.isDirectory() && exists(`${DIR}/${e.name}/SKILL.md`))
  .map((e) => e.name)
  .sort();
const docs = ["AGENTS.md", `${DIR}/README.md`, ...skills.map((s) => `${DIR}/${s}/SKILL.md`)];
const roots = new Set(fs.readdirSync(ROOT));
const scripts = Object.keys(JSON.parse(read("package.json")).scripts ?? {});

for (const doc of docs) {
  const text = read(doc);
  const base = path.posix.dirname(doc);
  // Paths: `backticked` text that starts at a top-level entry, and relative Markdown links
  // (outside code: `![alt](./after.png)` is an example, not a link).
  const candidates = [
    ...[...text.matchAll(/`([^`\s]+)`/g)].map((m) => ({ p: m[1], rel: false })),
    ...[...text.replace(/`[^`\n]*`/g, "").matchAll(/\]\(([^)\s]+)\)/g)].map((m) => ({ p: m[1], rel: true })),
  ];
  for (const { p: raw, rel } of candidates) {
    const p = raw.replace(/[#?].*$/, "").replace(/[.,:;]+$/, "");
    if (!p || /[<>*$]|^https?:/.test(p)) continue;
    const full = rel ? path.posix.normalize(`${base}/${p}`) : p.replace(/^\.\//, "");
    if (!rel && !roots.has(full.split("/")[0])) continue; // not a repository path (a command, a type…)
    if (!exists(full)) problems.push(`${doc}: names \`${raw}\`, which does not exist`);
  }
  for (const m of text.matchAll(/npm run ([\w:-]+)/g))
    if (!scripts.includes(m[1])) problems.push(`${doc}: \`npm run ${m[1]}\` is not a script in package.json`);
}

/** Skill names in a doc's table rows (`| … skills/<name>/SKILL.md … |` or `[`<name>`](<name>/SKILL.md)`). */
function tableSkills(doc) {
  const names = new Set();
  for (const line of read(doc).split("\n")) {
    if (!line.startsWith("|")) continue;
    for (const m of line.matchAll(/(?:^|[/(`])([\w-]+)\/SKILL\.md/g)) names.add(m[1]);
  }
  return [...names].sort();
}
for (const doc of ["AGENTS.md", `${DIR}/README.md`]) {
  const listed = tableSkills(doc);
  for (const s of skills) if (!listed.includes(s)) problems.push(`${doc}: skill \`${s}\` is missing from the table`);
  for (const s of listed) if (!skills.includes(s)) problems.push(`${doc}: table lists \`${s}\`, which has no ${DIR}/${s}/SKILL.md`);
}

for (const s of skills) {
  const rel = `${DIR}/${s}/SKILL.md`;
  const text = read(rel);
  const fm = text.match(/^---\n([\s\S]*?)\n---\n/)?.[1];
  if (!fm) {
    problems.push(`${rel}: no front matter (--- name / description ---)`);
    continue;
  }
  const name = fm.match(/^name:\s*(.+)$/m)?.[1].trim();
  if (name !== s) problems.push(`${rel}: front matter name is \`${name}\`, must be the folder name \`${s}\``);
  if (!/^description:\s*\S/m.test(fm)) problems.push(`${rel}: front matter has no description`);
  if (!LONG_SKILLS.has(s) && text.length > SKILL_MAX)
    problems.push(`${rel}: ${text.length} chars, over ${SKILL_MAX}: keep skills short (move detail to code comments or docs)`);
}
const router = read("AGENTS.md");
// `-- --sizes`: each file's size against its limit, to see the room left before editing.
if (process.argv.includes("--sizes")) {
  const rows = [["AGENTS.md", router.length, ROUTER_MAX]];
  for (const s of skills) if (!LONG_SKILLS.has(s)) rows.push([s, read(`${DIR}/${s}/SKILL.md`).length, SKILL_MAX]);
  for (const [name, len, max] of rows.sort((a, b) => b[1] / b[2] - a[1] / a[2]))
    console.log(`agents: ${String(max - len).padStart(5)} chars left  ${name} (${len} / ${max})`);
}
if (router.length > ROUTER_MAX) problems.push(`AGENTS.md: ${router.length} chars, over ${ROUTER_MAX}: it is a router; put detail in a skill`);

// .claude/skills: the discovery link for Claude Code, or nothing yet (symlinks off on Windows).
const link = path.join(ROOT, ".claude", "skills");
const st = fs.lstatSync(link, { throwIfNoEntry: false });
if (!st) notes.push("`.claude/skills` is missing: Claude Code won't list the skills by itself (AGENTS.md still routes to them)");
else if (st.isSymbolicLink()) {
  const target = fs.readlinkSync(link).replaceAll("\\", "/");
  if (target !== "../.agents/skills") problems.push(`.claude/skills points to ${target}, not ../.agents/skills`);
} else if (st.isDirectory() && fs.readdirSync(link).length) {
  problems.push(".claude/skills is a folder with its own content: skills live in .agents/skills (make .claude/skills the symlink ../.agents/skills)");
} else if (st.isFile()) notes.push("`.claude/skills` is a text file (git symlinks off): enable Developer Mode and `git config core.symlinks true`, then check out again");
else notes.push("`.claude/skills` is not the symlink to ../.agents/skills yet (git symlinks off on this PC)");

for (const n of notes) console.log(`agents: note: ${n}`);
if (problems.length) {
  console.error(`agents: ${problems.length} problem(s):\n  ${problems.join("\n  ")}`);
  process.exit(1);
}
console.log(`agents: AGENTS.md and ${skills.length} skills are consistent`);
