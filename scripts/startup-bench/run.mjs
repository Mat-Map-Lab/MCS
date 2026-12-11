// Startup benchmark: launches the release exe again and again and reports how long each startup
// step takes, from the moment it is launched (as a user double-clicking it would) to the first
// frame of the opening screen and its map. Timeline marks: src-tauri/src/startup.rs, src/core/startup.ts.
//
//   npx tauri build --no-bundle      (once: the release exe in src-tauri/target/release/mcs.exe)
//   node scripts/startup-bench/run.mjs [runs=10] [exe] [--check]
//   npm run check:startup        (= 11 runs --check: fails over scripts/startup-budget.json "timing")
//
// Uses a throwaway WebView2 profile in the temp folder (never the user's settings). The first run
// is "cold" (new profile: WebView2 creates it); the others are "warm", like every later start.
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "../..");
const args = process.argv.slice(2).filter((a) => a !== "--check");
const check = process.argv.includes("--check");
const runs = Number(args[0] ?? 10);
const exe = args[1] ?? path.join(ROOT, "src-tauri", "target", "release", "mcs.exe");
if (!fs.existsSync(exe)) {
  console.error(`${exe} not found: build it with \`npx tauri build --no-bundle\``);
  process.exit(1);
}
const work = fs.mkdtempSync(path.join(os.tmpdir(), "mcs-startup-"));
const profile = path.join(work, "wv2");

/** One launch: marks in ms after the launch. */
function launch(i) {
  const report = path.join(work, `run${i}.json`);
  return new Promise((resolve, reject) => {
    const t0 = Date.now();
    const child = spawn(exe, [], {
      env: { ...process.env, MCS_STARTUP_REPORT: report, MCS_STARTUP_EXIT: "1", WEBVIEW2_USER_DATA_FOLDER: profile },
      stdio: "ignore",
    });
    const timer = setTimeout(() => {
      child.kill();
      reject(new Error(`run ${i}: no report within 30 s`));
    }, 30_000);
    child.on("exit", () => {
      clearTimeout(timer);
      if (!fs.existsSync(report)) return reject(new Error(`run ${i}: MCS exited without a report`));
      const marks = JSON.parse(fs.readFileSync(report, "utf8"));
      resolve(Object.fromEntries(marks.map((m) => [m.name, m.atMs - t0])));
    });
  });
}

const results = [];
for (let i = 0; i < runs; i++) {
  results.push(await launch(i));
  process.stdout.write(i ? "." : "cold run done ");
  await new Promise((r) => setTimeout(r, 1500)); // let WebView2's processes exit
}
console.log();

const order = Object.entries(results[results.length - 1]).sort((a, b) => a[1] - b[1]).map(([k]) => k);
const median = (xs) => {
  const s = xs.filter((x) => x !== undefined).sort((a, b) => a - b);
  return s.length ? s[Math.floor(s.length / 2)] : NaN;
};
const warm = results.slice(1);
const pad = (s, n) => String(s).padStart(n);
console.log(`${"step".padEnd(30)} ${pad("cold", 8)} ${pad("warm median", 12)} ${pad("warm max", 9)}   (ms after launch)`);
for (const k of order) {
  const w = warm.map((r) => r[k]);
  console.log(`${k.padEnd(30)} ${pad(results[0][k]?.toFixed(0) ?? "-", 8)} ${pad(median(w).toFixed(0), 12)} ${pad(Math.max(...w.filter((x) => x !== undefined)).toFixed(0), 9)}`);
}
fs.writeFileSync(path.join(work, "all.json"), JSON.stringify(results, null, 2));
console.log(`\nraw: ${path.join(work, "all.json")}`);

if (check) {
  const budget = JSON.parse(fs.readFileSync(path.join(ROOT, "scripts", "startup-budget.json"), "utf8")).timing;
  const got = {
    windowShownWarmMedianMs: median(warm.map((r) => r["rust:window-shown"])),
    firstFrameWarmMedianMs: median(warm.map((r) => r["ui:first-frame"])),
    firstFrameColdMs: results[0]["ui:first-frame"],
    // The first screen's map drawn (its code loads with import() after the first frame).
    mapReadyWarmMedianMs: median(warm.map((r) => r["ui:map-ready"])),
    mapReadyColdMs: results[0]["ui:map-ready"],
  };
  // The bench's first screen (DATA, fresh profile) has a map: a run without ui:map-ready (the
  // report gave up waiting for it) fails, rather than leaving the median.
  const noMap = results.filter((r) => r["ui:map-ready"] === undefined).length;
  let over = noMap > 0;
  if (noMap) console.log(`startup: ${noMap} of ${results.length} runs without ui:map-ready  FAILED`);
  for (const [k, max] of Object.entries(budget)) {
    const ok = got[k] <= max; // a missing mark (NaN, undefined) fails
    over ||= !ok;
    console.log(`startup: ${k}: ${(got[k] ?? NaN).toFixed(0)} of ${max} ms${ok ? "" : "  OVER BUDGET"}`);
  }
  if (over) {
    console.error("startup: over the timing budget in scripts/startup-budget.json: .agents/skills/mcs-startup/SKILL.md");
    process.exit(1);
  }
}
