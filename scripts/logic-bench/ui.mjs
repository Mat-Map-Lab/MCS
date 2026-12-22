// Drives a running MCS (npm run tauri dev, WebView2 debug port 9334, throwaway profile: see
// .agents/skills/drive-mcs) for the logic-function latency benchmark (README.md next to this).
//
//   node scripts/logic-bench/ui.mjs setup        install the 60 benchmark functions + probes
//   node scripts/logic-bench/ui.mjs load <pct>   keep the page's JS thread busy <pct> % (0 = off)
//   node scripts/logic-bench/ui.mjs stats        probe numbers since the last call (then reset)
//   node scripts/logic-bench/ui.mjs minimize|restore
import { execFileSync } from "node:child_process";
import { INSTALL_HELPERS, connect } from "../lib/cdp.mjs";

const RULES = 60; // must match logic_bench_vehicle.rs
const [cmd, arg] = process.argv.slice(2);
const m = await connect();

if (cmd === "setup") {
  await m.ev(INSTALL_HELPERS);
  const n = await m.ev(`(async () => {
    const e = await T.load("/src/logic/engine.ts");
    const rules = [];
    for (let b = 1; b <= ${RULES}; b++) rules.push({
      id: "bench" + b, name: "Bench " + b, enabled: true, confirm: false, match: "all", holdSec: 0,
      conditions: [{ id: "c" + b, input: "field:batteryRemaining", op: "between", values: [b - 0.5, b + 0.5] }],
      actions: [{ id: "a" + b, kind: "setServo", when: "start", params: { servo: b, pwm: 1500 } }],
    });
    e.saveRules(rules);
    // Probes: how often a 250 ms timer really fires (the engine's own interval), and when
    // telemetry reaches the page.
    const t = await T.load("/src/core/telemetry.ts");
    window.__bench = { timer: [], telem: [], last: performance.now(), lastT: performance.now() };
    clearInterval(window.__benchTimer);
    window.__benchTimer = setInterval(() => { const n = performance.now(); __bench.timer.push(n - __bench.last); __bench.last = n; }, 250);
    t.vehicleStore.subscribe(() => { const n = performance.now(); __bench.telem.push(n - __bench.lastT); __bench.lastT = n; });
    return e.rulesStore.get().length;
  })()`);
  console.log(`installed ${n} functions + probes`);
} else if (cmd === "load") {
  const pct = Number(arg ?? 0);
  await m.ev(`(() => {
    clearInterval(window.__benchLoad);
    if (${pct} > 0) window.__benchLoad = setInterval(() => { const end = performance.now() + ${pct}; while (performance.now() < end) {} }, 100);
    return true;
  })()`);
  console.log(pct ? `JS thread busy ${pct} ms of every 100 ms` : "load off");
} else if (cmd === "stats") {
  const s = await m.ev(`(() => {
    const q = (a, p) => { const s = [...a].sort((x, y) => x - y); return s.length ? s[Math.min(s.length - 1, Math.round((s.length - 1) * p))] : NaN; };
    const f = (a) => a.length ? \`n=\${a.length} median=\${q(a,.5).toFixed(0)} p95=\${q(a,.95).toFixed(0)} max=\${q(a,1).toFixed(0)} ms\` : "none";
    const r = { visibility: document.visibilityState, timer250: f(__bench.timer), telemetryGap: f(__bench.telem) };
    __bench.timer = []; __bench.telem = [];
    return JSON.stringify(r);
  })()`);
  console.log(s);
} else if (cmd === "minimize" || cmd === "restore") {
  // SW_MINIMIZE = 6, SW_RESTORE = 9 on the MCS main window.
  const show = cmd === "minimize" ? 6 : 9;
  execFileSync(
    "powershell.exe",
    [
      "-NoProfile",
      "-Command",
      `
    Add-Type -Name W -Namespace U -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);';
    $p = Get-Process mcs | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1;
    [U.W]::ShowWindow($p.MainWindowHandle, ${show}) | Out-Null`,
    ],
    { stdio: "inherit" },
  );
  console.log(cmd + "d");
}
m.close();
