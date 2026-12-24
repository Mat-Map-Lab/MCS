// Start MCS for driving and testing: `tauri dev` with a throwaway WebView2 profile, scratch logic
// and plan files and the debug port, wait until the main window has rendered, and leave it running.
// Fails fast with the reason, a hint and the log tail, and stops what it started, instead of waiting
// on a launch that went wrong. Used by the drive-mcs launcher (.agents/skills/drive-mcs/launch.mjs),
// drive scripts (e2e/drive.ts) and the app-dev tests.
//
// Deadlines: compiling may take minutes, but never goes quiet for long (stallS). Once cargo runs
// mcs.exe the app starts in about a second, so it must be rendered within appS.
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "../..");
const ANSI = /\x1b\[[0-9;]*m/g;

export interface LaunchOptions {
  /** Scratch folder: the profile (wv2), logic.json, plan.mission, the data folder (data), logs
   *  (tlogs), mcs.log, mcs.pid; for a release also its LOCALAPPDATA (appdata). */
  dir: string;
  /** A release mcs.exe (installed, or unpacked from the portable zip) instead of `tauri dev`. */
  exe?: string;
  /** WebView2 debug port (default 9334; the user's own `tauri dev` has 9333). */
  port?: number;
  /** Open the window 1600 x 900 behind every other window, never taking the focus. */
  background?: boolean;
  /** Seconds for the window to render once mcs.exe runs (default 15; a release: 30, the first
   *  start of WebView2 on a fresh runner is slow). */
  appS?: number;
  /** Seconds the build may go quiet before the launch counts as stuck (default 180). */
  stallS?: number;
  /** Progress lines (default: none). */
  progress?: (line: string) => void;
}

export interface Launched {
  port: number;
  dir: string;
  logFile: string;
  /** Seconds from the launch to the rendered window, and from mcs.exe starting (if seen). */
  readyS: number;
  appS: number | null;
}

/** A launch that went wrong: the message has the reason, a likely cause and the log's last lines. */
export class LaunchError extends Error {}

const pidFileOf = (dir: string) => path.join(dir, "mcs.pid");

function killTree(pid: number) {
  try {
    execFileSync("taskkill", ["/T", "/F", "/PID", String(pid)], { stdio: "ignore" });
  } catch {
    // Already gone.
  }
}

/** Stop the MCS launched with scratch folder `dir`; false if there was none. */
export function stopApp(dir: string): boolean {
  let pid: number;
  try {
    pid = Number(fs.readFileSync(pidFileOf(path.resolve(dir)), "utf8"));
  } catch {
    return false;
  }
  killTree(pid);
  fs.rmSync(pidFileOf(path.resolve(dir)), { force: true });
  return true;
}

interface Target {
  type: string;
  url: string;
  webSocketDebuggerUrl: string;
}

async function cdpTargets(port: number): Promise<Target[] | null> {
  try {
    const r = await fetch(`http://127.0.0.1:${port}/json`, { signal: AbortSignal.timeout(1000) });
    return (await r.json()) as Target[];
  } catch {
    return null;
  }
}

/** Evaluate in the main window: is the UI rendered, or is Vite showing an error? Gives up (an
 *  empty answer) after 5 s or when the socket closes, so the launcher's deadlines still run. */
async function pageState(target: Target): Promise<{ ready?: boolean; viteError?: string | null }> {
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const giveUp = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error("no answer")), 5000);
    ws.onclose = () => reject(new Error("closed"));
  });
  giveUp.catch(() => {});
  try {
    await Promise.race([
      new Promise((resolve, reject) => {
        ws.onopen = resolve;
        ws.onerror = reject;
      }),
      giveUp,
    ]);
    const expression = `JSON.stringify({
      ready: document.readyState === "complete" && (document.getElementById("root")?.childElementCount ?? 0) > 0,
      viteError: document.querySelector("vite-error-overlay")?.shadowRoot?.querySelector(".message")?.textContent ?? null })`;
    const reply = await Promise.race([
      new Promise<{ result?: { result?: { value?: string } } }>((resolve) => {
        ws.onmessage = (m) => resolve(JSON.parse(String(m.data)));
        ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
      }),
      giveUp,
    ]);
    return JSON.parse(reply.result?.result?.value ?? "{}");
  } catch {
    return {};
  } finally {
    clearTimeout(timer);
    ws.close();
  }
}

// Known causes, as a hint under the failure (each cost an agent time once).
const HINTS: [RegExp, string][] = [
  [
    /panicked at crates.tauri-cli/,
    "the Tauri CLI panics when another cargo build runs at the same time (e.g. sim_vehicle): let that finish, then launch again",
  ],
  [/LNK1104|failed to remove file/, "mcs.exe is locked: an MCS is still running (close it, or --stop its scratch dir)"],
  [/\[dev\] port \d+ is in use/, "another program holds the Vite port 1420: see the line above"],
  [
    /\[dev\] MCS is already running from this repository/,
    "the user's own MCS dev build is running: launching would take its dev server away and blank its window. Ask the user to close it (or close it if they allow that), then launch again",
  ],
];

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

/** Has the mcs.exe of the `tauri dev` with process id `root` started? (The log line can be
 *  missed.) Only an mcs.exe descended from it (node → cargo → mcs.exe) counts: a release build or
 *  any other MCS (the user's own `tauri dev`, an elevated one) is someone else's. Matching on the
 *  process tree, not the exe path, also holds for CARGO_TARGET_DIR, `--target <triple>` and a
 *  checkout reached through a short (8.3) or junction path. CIM, not Get-Process: it needs no
 *  rights on the process, so an elevated MCS prints no error. */
function exeRunning(root: number): boolean {
  const script = `$p = @{}
Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name | ForEach-Object { $p[[int]$_.ProcessId] = $_ }
foreach ($m in @($p.Values | Where-Object Name -eq 'mcs.exe')) {
  $id = $m.ParentProcessId
  for ($i = 0; $i -lt 10 -and $id; $i++) { if ($id -eq ${root}) { 'yes'; exit }; $id = $p[[int]$id].ParentProcessId }
}`;
  try {
    return execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).includes("yes");
  } catch {
    return false;
  }
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** The main window's target: a dev build's (Vite on :1420) or a release's (tauri.localhost). */
const isMain = (t: Target) => t.type === "page" && !t.url.includes("popout.html") && /^http:\/\/(localhost:1420|tauri\.localhost)\//.test(t.url);

/**
 * Start MCS isolated in `dir` (`tauri dev`, or the release `exe`), and resolve once its main
 * window has rendered. Nothing it does reaches the user's own MCS: settings (the WebView2
 * profile), logic functions, the plan, the data folder and telemetry logs all go to `dir`; a
 * release also gets its own LOCALAPPDATA (system log, network settings, plugins, crash log).
 */
export async function launchApp(o: LaunchOptions): Promise<Launched> {
  const dir = path.resolve(o.dir);
  const port = o.port ?? 9334;
  const exe = o.exe && path.resolve(o.exe);
  if (exe && !fs.existsSync(exe)) throw new LaunchError(`no such program: ${exe}`);
  const appS = o.appS ?? (exe ? 30 : 15);
  const stallS = o.stallS ?? 180;
  const progress = o.progress ?? (() => {});
  fs.mkdirSync(dir, { recursive: true });
  // A release writes its log itself, under its LOCALAPPDATA; tauri dev's output goes to mcs.log.
  const appData = path.join(dir, "appdata");
  const logFile = exe ? path.join(appData, "MCS", "mcs.log") : path.join(dir, "mcs.log");
  const pidFile = pidFileOf(dir);
  const t0 = Date.now();
  const secs = () => ((Date.now() - t0) / 1000).toFixed(1);

  // Something already answering on the debug port is another MCS (or a browser): driving it would
  // test an old build or the wrong program.
  if (await cdpTargets(port)) {
    stopApp(dir);
    await sleep(1000);
    if (await cdpTargets(port)) {
      throw new LaunchError(
        `something is already listening on the debug port ${port}: another MCS started with the debug port? Stop it (close its window, or --stop with its scratch dir) and launch again.`,
      );
    }
  }

  // A path set in the environment is kept (a run on purpose with other data), unless empty: MCS
  // reads an empty one as unset, which is the user's own folder. The WebView2 profile is always
  // the run's: scripts and tests clear its localStorage.
  const given = (name: string, scratch: string) => process.env[name] || path.join(dir, scratch);
  const env = {
    ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: path.join(dir, "wv2"),
    MCS_LOGIC_FILE: given("MCS_LOGIC_FILE", "logic.json"),
    MCS_PLAN_FILE: given("MCS_PLAN_FILE", "plan.mission"),
    MCS_PASSTHROUGH_FILE: given("MCS_PASSTHROUGH_FILE", "passthrough.json"),
    MCS_DATA_DIR: given("MCS_DATA_DIR", "data"),
    MCS_TLOG_DIR: given("MCS_TLOG_DIR", "tlogs"),
    // Not for tauri dev: the build tools keep their own caches there.
    ...(exe ? { LOCALAPPDATA: appData } : {}),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: [
      `--remote-debugging-port=${port}`,
      // Behind other windows, Chromium would slow the page down (timers, frames) as if hidden.
      ...(o.background
        ? [
            "--disable-features=CalculateNativeWinOcclusion",
            "--disable-renderer-backgrounding",
            "--disable-background-timer-throttling",
            "--disable-backgrounding-occluded-windows",
          ]
        : []),
    ].join(" "),
    ...(o.background ? { MCS_BACKGROUND: "1" } : {}),
  };
  // The Tauri CLI directly: through npm (detached, output to a file) Windows loses the output.
  const tauriCli = path.join(ROOT, "node_modules", "@tauri-apps", "cli", "tauri.js");
  let exited: string | number | null = null;
  let pid: number;
  let unref = () => {};
  if (exe) {
    // A release is a windowed program: no console to hide, nothing to build.
    fs.mkdirSync(appData, { recursive: true });
    const child = spawn(exe, [], { cwd: path.dirname(exe), env, detached: true, stdio: "ignore" });
    child.on("exit", (code) => (exited = code ?? "signal"));
    child.on("error", (e) => (exited = e.message));
    pid = child.pid!;
    unref = () => child.unref();
  } else if (o.background) {
    // A detached process has no console, so cargo and mcs.exe (console programs it starts) would
    // each open a new, visible console window that takes the focus. Start-Process -WindowStyle
    // Hidden gives cmd a console whose window stays hidden; everything under it shares that console.
    fs.writeFileSync(logFile, "");
    const sq = (s: string) => `'${s.replace(/'/g, "''")}'`;
    const command = `/d /s /c ""${process.execPath}" "${tauriCli}" dev > "${logFile}" 2>&1"`;
    const ps = `$ProgressPreference = 'SilentlyContinue'; (Start-Process -FilePath $env:ComSpec -ArgumentList ${sq(command)} -WorkingDirectory ${sq(ROOT)} -WindowStyle Hidden -PassThru).Id`;
    const out = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-EncodedCommand", Buffer.from(ps, "utf16le").toString("base64")], {
      env,
      windowsHide: true,
      stdio: ["ignore", "pipe", "ignore"],
    });
    pid = Number(String(out).trim());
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
    const child = spawn(process.execPath, [tauriCli, "dev"], { cwd: ROOT, env, detached: true, windowsHide: true, stdio: ["ignore", log, log] });
    child.on("exit", (code) => (exited = code ?? "signal"));
    pid = child.pid!;
    unref = () => child.unref();
  }
  fs.writeFileSync(pidFile, String(pid));

  const read = () => (fs.existsSync(logFile) ? fs.readFileSync(logFile, "utf8") : "");
  const tail = (n = 40) => read().replace(ANSI, "").split(/\r?\n/).filter(Boolean).slice(-n).join("\n");
  const fail = (why: string): never => {
    killTree(pid);
    fs.rmSync(pidFile, { force: true });
    const log = tail();
    const hint = HINTS.find(([re]) => re.test(log))?.[1];
    throw new LaunchError(`${why} (after ${secs()} s)${hint ? `\nLikely: ${hint}` : ""}\n--- last lines of ${logFile} ---\n${log}`);
  };

  let size = 0;
  let tick = 0;
  let lastGrowth = Date.now();
  let runningAt: number | null = null;
  for (;;) {
    await sleep(250);
    const text = read().replace(ANSI, "");
    if (text.length !== size) {
      size = text.length;
      lastGrowth = Date.now();
    }
    const fatal = !exe && FATAL.find((re) => re.test(text));
    if (fatal) fail(`the log shows an error (${fatal})`);
    if (exited !== null) fail(`${exe ? "mcs.exe" : "tauri dev"} exited (code ${exited})`);

    // Ready is checked whatever the log says: the window is the proof.
    const main = (await cdpTargets(port))?.find(isMain);
    if (main) {
      const st = await pageState(main);
      if (st.viteError) fail(`Vite shows an error in the window: ${st.viteError.split("\n")[0]}`);
      if (st.ready) {
        unref();
        return { port, dir, logFile, readyS: (Date.now() - t0) / 1000, appS: runningAt ? (Date.now() - runningAt) / 1000 : null };
      }
    }

    if (exe) runningAt ??= t0;
    if (runningAt === null) {
      if (size === 0 && Date.now() - t0 > 20000) fail("no output at all in 20 s: the launch is not running");
      if (/Running `[^`]*mcs(\.exe)?`/.test(text) || (++tick % 4 === 0 && exeRunning(pid))) {
        runningAt = Date.now();
        progress(`[${secs()} s] built, mcs.exe started; waiting up to ${appS} s for the window`);
      } else if (Date.now() - lastGrowth > stallS * 1000) {
        fail(`no build output for ${stallS} s, and mcs.exe never started`);
      }
    } else if (Date.now() - runningAt > appS * 1000) {
      fail(
        main
          ? `the window exists but the UI did not render within ${appS} s (look for a script error in the log)`
          : `no WebView debug target within ${appS} s of mcs.exe starting (crashed? debug port ${port} not applied? WebView2 ignores it from an elevated terminal: e2e/README.md)`,
      );
    }
  }
}
