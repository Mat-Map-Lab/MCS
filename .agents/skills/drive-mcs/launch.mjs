// Start MCS for driving (`npm run tauri dev` with a throwaway profile and the debug port), wait
// until the main window has rendered, then exit and leave the app running. Fails fast with the
// log tail and stops what it started, instead of waiting on a launch that went wrong.
//
//   node .agents/skills/drive-mcs/launch.mjs <scratch dir>          start; exit 0 when ready
//   node .agents/skills/drive-mcs/launch.mjs --stop <scratch dir>   stop what it started
//   … --background <scratch dir>: the window opens 1600 × 900 behind every other window and never
//   takes the focus (MCS_BACKGROUND=1), so the person at the PC keeps working undisturbed
//
// Other env vars (MCS_AUTOCONNECT, MCS_START_SCREEN…) pass through to the app.
//
// Deadlines: compiling may take minutes, but never goes quiet for long (STALL_S). Once cargo runs
// mcs.exe the app starts in about a second, so it must be rendered within APP_S.
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const APP_S = Number(process.env.MCS_LAUNCH_APP_S ?? 15);
const STALL_S = Number(process.env.MCS_LAUNCH_STALL_S ?? 180);
const PORT = Number(process.env.MCS_CDP_PORT ?? 9334);
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");

const background = process.argv.includes("--background");
const args = process.argv.slice(2).filter((a) => a !== "--background");
const stopOnly = args[0] === "--stop";
const dir = path.resolve(stopOnly ? args[1] ?? "" : args[0] ?? "");
if (!(stopOnly ? args[1] : args[0])) {
  console.error("usage: node launch.mjs [--stop] [--background] <scratch dir>");
  process.exit(2);
}
fs.mkdirSync(dir, { recursive: true });
const logFile = path.join(dir, "mcs.log");
const pidFile = path.join(dir, "mcs.pid");
const t0 = Date.now();
const secs = () => ((Date.now() - t0) / 1000).toFixed(1);

function killTree(pid) {
  try {
    execFileSync("taskkill", ["/T", "/F", "/PID", String(pid)], { stdio: "ignore" });
  } catch {
    // Already gone.
  }
}

function stopPrevious() {
  let pid;
  try {
    pid = Number(fs.readFileSync(pidFile, "utf8"));
  } catch {
    return false;
  }
  killTree(pid);
  fs.rmSync(pidFile, { force: true });
  return true;
}

if (stopOnly) {
  console.log(stopPrevious() ? "stopped" : "nothing to stop (no mcs.pid in that folder)");
  process.exit(0);
}

async function cdpTargets() {
  try {
    const r = await fetch(`http://127.0.0.1:${PORT}/json`, { signal: AbortSignal.timeout(1000) });
    return await r.json();
  } catch {
    return null;
  }
}

/** Evaluate in the main window: is the UI rendered, or is Vite showing an error? */
async function pageState(target) {
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  try {
    await new Promise((r, j) => {
      ws.onopen = r;
      ws.onerror = j;
    });
    const expression = `JSON.stringify({
      ready: document.readyState === "complete" && (document.getElementById("root")?.childElementCount ?? 0) > 0,
      viteError: document.querySelector("vite-error-overlay")?.shadowRoot?.querySelector(".message")?.textContent ?? null })`;
    const reply = await new Promise((r) => {
      ws.onmessage = (m) => r(JSON.parse(m.data));
      ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
    });
    return JSON.parse(reply.result?.result?.value ?? "{}");
  } catch {
    return {};
  } finally {
    ws.close();
  }
}

// Something already answering on the debug port is another MCS (or a browser): driving it would
// test an old build or the wrong program.
if (await cdpTargets()) {
  stopPrevious();
  await new Promise((r) => setTimeout(r, 1000));
  if (await cdpTargets()) {
    console.error(`FAILED: something is already listening on the debug port ${PORT}: another MCS started with`);
    console.error(`the debug port? Stop it (close its window, or --stop with its scratch dir) and launch again.`);
    process.exit(1);
  }
}

const env = {
  ...process.env,
  WEBVIEW2_USER_DATA_FOLDER: process.env.WEBVIEW2_USER_DATA_FOLDER ?? path.join(dir, "wv2"),
  MCS_LOGIC_FILE: process.env.MCS_LOGIC_FILE ?? path.join(dir, "logic.json"),
  MCS_PLAN_FILE: process.env.MCS_PLAN_FILE ?? path.join(dir, "plan.mission"),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: [
    `--remote-debugging-port=${PORT}`,
    // Behind other windows, Chromium would slow the page down (timers, frames) as if hidden.
    ...(background
      ? ["--disable-features=CalculateNativeWinOcclusion", "--disable-renderer-backgrounding", "--disable-background-timer-throttling", "--disable-backgrounding-occluded-windows"]
      : []),
  ].join(" "),
  ...(background ? { MCS_BACKGROUND: "1" } : {}),
};
// The Tauri CLI directly: through npm (detached, output to a file) Windows loses the output.
const tauriCli = path.join(root, "node_modules", "@tauri-apps", "cli", "tauri.js");
let exited = null;
let child;
if (background) {
  // A detached process has no console, so cargo and mcs.exe (console programs it starts) would
  // each open a new, visible console window that takes the focus. Start-Process -WindowStyle
  // Hidden gives cmd a console whose window stays hidden; everything under it shares that console.
  fs.writeFileSync(logFile, "");
  const sq = (s) => `'${String(s).replace(/'/g, "''")}'`;
  const command = `/d /s /c ""${process.execPath}" "${tauriCli}" dev > "${logFile}" 2>&1"`;
  const ps = `$ProgressPreference = 'SilentlyContinue'; (Start-Process -FilePath $env:ComSpec -ArgumentList ${sq(command)} -WorkingDirectory ${sq(root)} -WindowStyle Hidden -PassThru).Id`;
  const out = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-EncodedCommand", Buffer.from(ps, "utf16le").toString("base64")], {
    env,
    windowsHide: true,
    stdio: ["ignore", "pipe", "ignore"],
  });
  const pid = Number(String(out).trim());
  child = { pid, unref() {} };
  const watch = setInterval(() => {
    try {
      process.kill(pid, 0);
    } catch {
      exited = "gone";
      clearInterval(watch);
    }
  }, 500);
  watch.unref();
} else {
  const log = fs.openSync(logFile, "w");
  child = spawn(process.execPath, [tauriCli, "dev"], {
    cwd: root,
    env,
    detached: true,
    windowsHide: true,
    stdio: ["ignore", log, log],
  });
  child.on("exit", (code) => (exited = code ?? "signal"));
}
fs.writeFileSync(pidFile, String(child.pid));

function tail(n = 40) {
  const lines = fs.readFileSync(logFile, "utf8").replace(ANSI, "").split(/\r?\n/).filter(Boolean);
  return lines.slice(-n).join("\n");
}

// Known causes, as a hint under the failure (each cost an agent time once).
const HINTS = [
  [/panicked at crates.tauri-cli/, "the Tauri CLI panics when another cargo build runs at the same time (e.g. sim_vehicle): let that finish, then launch again"],
  [/LNK1104|failed to remove file/, "mcs.exe is locked: an MCS is still running (close it, or --stop its scratch dir)"],
  [/\[dev\] port \d+ is in use/, "another program holds the Vite port 1420: see the line above"],
  [/\[dev\] MCS is already running from this repository/, "the user's own MCS dev build is running: launching would take its dev server away and blank its window. Ask the user to close it (or close it if they allow that), then launch again"],
];

function fail(why) {
  killTree(child.pid);
  fs.rmSync(pidFile, { force: true });
  const log = tail();
  const hint = HINTS.find(([re]) => re.test(log))?.[1];
  console.error(`FAILED after ${secs()} s: ${why}${hint ? `\nLikely: ${hint}` : ""}\n--- last lines of ${logFile} ---\n${log}`);
  process.exit(1);
}

// Lines that mean the launch is over: a compile error (also a locked mcs.exe: "error: failed to
// remove file"), the linker unable to write it, the dev server's port taken, the Tauri CLI giving
// up. Matched after stripping cargo's colors. Not "Access is denied" alone: cargo prints it as a
// harmless note when another cargo holds an incremental folder.
const FATAL = [
  /^error(\[E\d+\])?: /m,
  /^\s*Error /m,
  /LNK1104/,
  /\[dev\] port \d+ is in use/,
  /\[dev\] MCS is already running from this repository/,
  /Port \d+ is already in use/,
];
const ANSI = /\x1b\[[0-9;]*m/g;

/** Has this launch's mcs.exe started? (The log line can be missed.) Only an mcs.exe descended from
 *  the `tauri dev` this launch spawned (node → cargo → mcs.exe) counts: a release build or any
 *  other MCS (the user's own `tauri dev`, an elevated one) is someone else's. Matching on the
 *  process tree, not the exe path, also holds for CARGO_TARGET_DIR, `--target <triple>` and a
 *  checkout reached through a short (8.3) or junction path. CIM, not Get-Process: it needs no
 *  rights on the process, so an elevated MCS prints no error. */
function exeRunning() {
  const script = `$p = @{}
Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name | ForEach-Object { $p[[int]$_.ProcessId] = $_ }
foreach ($m in @($p.Values | Where-Object Name -eq 'mcs.exe')) {
  $id = $m.ParentProcessId
  for ($i = 0; $i -lt 10 -and $id; $i++) { if ($id -eq ${child.pid}) { 'yes'; exit }; $id = $p[[int]$id].ParentProcessId }
}`;
  try {
    const out = execFileSync("powershell", ["-NoProfile", "-Command", script], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    });
    return out.includes("yes");
  } catch {
    return false;
  }
}

let size = 0;
let tick = 0;
let lastGrowth = Date.now();
let runningAt = null;
for (;;) {
  await new Promise((r) => setTimeout(r, 250));
  const text = fs.readFileSync(logFile, "utf8").replace(ANSI, "");
  if (text.length !== size) {
    size = text.length;
    lastGrowth = Date.now();
  }
  const fatal = FATAL.find((re) => re.test(text));
  if (fatal) fail(`the log shows an error (${fatal})`);
  if (exited !== null) fail(`tauri dev exited (code ${exited})`);

  // Ready is checked whatever the log says: the window is the proof.
  const main = (await cdpTargets())?.find((t) => t.type === "page" && t.url.startsWith("http://localhost:1420/"));
  if (main) {
    const st = await pageState(main);
    if (st.viteError) fail(`Vite shows an error in the window: ${st.viteError.split("\n")[0]}`);
    if (st.ready) {
      const app = runningAt ? ` (${((Date.now() - runningAt) / 1000).toFixed(1)} s after mcs.exe started)` : "";
      console.log(`READY in ${secs()} s${app}. CDP port ${PORT}, log ${logFile}`);
      console.log(`Stop: node .agents/skills/drive-mcs/launch.mjs --stop "${dir}"`);
      child.unref();
      process.exit(0);
    }
  }

  if (runningAt === null) {
    if (size === 0 && Date.now() - t0 > 20000) fail("no output at all in 20 s: the launch is not running");
    if (/Running `[^`]*mcs(\.exe)?`/.test(text) || (++tick % 4 === 0 && exeRunning())) {
      runningAt = Date.now();
      console.log(`[${secs()} s] built, mcs.exe started; waiting up to ${APP_S} s for the window`);
    } else if (Date.now() - lastGrowth > STALL_S * 1000) {
      fail(`no build output for ${STALL_S} s, and mcs.exe never started`);
    }
  } else if (Date.now() - runningAt > APP_S * 1000) {
    fail(
      main
        ? `the window exists but the UI did not render within ${APP_S} s (look for a script error in the log)`
        : `no WebView debug target within ${APP_S} s of mcs.exe starting (crashed? debug port ${PORT} not applied?)`,
    );
  }
}
