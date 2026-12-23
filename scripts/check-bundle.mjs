// `npm run check:bundle`: the JavaScript and CSS the UI must load before its first render stay
// within scripts/startup-budget.json. Bytes are the same on every PC, unlike milliseconds, so this
// runs with every `npm run check`; timing is `npm run check:startup` (scripts/startup-bench).
//
// Startup assets = the entry chunk, every chunk it imports statically, and their CSS. Chunks
// loaded with `import()` (lazy) and workers don't count: lazy loading is how to stay in budget.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { languageFiles, sharedFiles } from "./lib/shared-files.mjs";

const ROOT = path.resolve(import.meta.dirname, "..");
const budget = JSON.parse(fs.readFileSync(path.join(ROOT, "scripts", "startup-budget.json"), "utf8")).bundle;
const out = fs.mkdtempSync(path.join(os.tmpdir(), "mcs-bundle-"));
try {
  const vite = path.join(ROOT, "node_modules", "vite", "bin", "vite.js");
  execFileSync(process.execPath, [vite, "build", "--outDir", out, "--emptyOutDir", "--manifest", "--logLevel", "warn"], {
    cwd: ROOT,
    stdio: "inherit",
  });
  const manifest = JSON.parse(fs.readFileSync(path.join(out, ".vite", "manifest.json"), "utf8"));
  const entry = "index.html"; // not recovery.html, loaded only after crashes
  const seen = new Set();
  const js = [];
  const css = new Set();
  const visit = (key) => {
    if (seen.has(key)) return;
    seen.add(key);
    const chunk = manifest[key];
    js.push(chunk.file);
    for (const c of chunk.css ?? []) css.add(c);
    for (const i of chunk.imports ?? []) visit(i);
  };
  visit(entry);
  const size = (files) => [...files].reduce((n, f) => n + fs.statSync(path.join(out, f)).size, 0);
  const jsBytes = size(js);
  const cssBytes = size(css);
  const kb = (n) => `${(n / 1000).toFixed(0)} kB`;
  const lines = [
    [`startup JS (${js.length} chunk${js.length > 1 ? "s" : ""})`, jsBytes, budget.startupJsBytes],
    [`startup CSS (${css.size} file${css.size > 1 ? "s" : ""})`, cssBytes, budget.startupCssBytes],
  ];
  let over = false;
  for (const [what, n, max] of lines) {
    const ok = n <= max;
    over ||= !ok;
    console.log(`bundle: ${what}: ${kb(n)} of ${kb(max)} (${((n / max) * 100).toFixed(0)} %)${ok ? "" : "  OVER BUDGET"}`);
  }
  // No limits, only numbers to follow; `npm run analyze` shows what they are made of.
  const shared = sharedFiles(out);
  for (const line of [...(shared?.lines ?? []), languageFiles(out).line]) console.log(`bundle: ${line}`);
  if (over) {
    console.error(
      "bundle: over the startup budget. Load what the first screen doesn't need with import(), or raise the\n" +
        "budget in scripts/startup-budget.json on purpose (say why in the commit): .agents/skills/mcs-startup/SKILL.md",
    );
    process.exit(1);
  }
} finally {
  fs.rmSync(out, { recursive: true, force: true });
}
