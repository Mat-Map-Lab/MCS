// `npm run dev` (tauri.conf.json beforeDevCommand): the Vite dev server on :1420, after clearing
// a leftover one. The Tauri CLI only stops the npm -> cmd -> vite tree when it exits normally;
// when `tauri dev` is killed instead (a stopped background task, a killed terminal, Task
// Manager) Windows leaves that tree running and holding :1420, and with strictPort the next
// `tauri dev` can't start. A Vite of this repo on :1420 when a new one starts is such a leftover,
// and is killed, unless an MCS dev build of this repo is still running: its window loads every
// screen from that server, so killing it (and later the new one) would leave that MCS blank
// ("Failed to fetch dynamically imported module", then "can't connect to localhost"). Then this
// stops instead. Anything else on the port is reported and left alone.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const PORT = 1420;
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const viteBin = path.join(root, "node_modules", "vite", "bin", "vite.js");
// The PID of the server this script started; its command line alone (`node scripts/dev.mjs`,
// relative) doesn't say which repository it belongs to.
const pidFile = path.join(root, "node_modules", ".cache", "mcs-dev-server.pid");

/** PIDs listening on PORT (netstat: fast, unlike starting PowerShell). */
function listeners() {
  let out = "";
  try {
    out = execFileSync("netstat", ["-ano", "-p", "tcp"], { encoding: "utf8" });
    out += execFileSync("netstat", ["-ano", "-p", "tcpv6"], { encoding: "utf8" });
  } catch {
    return [];
  }
  const pids = new Set();
  for (const line of out.split(/\r?\n/)) {
    const cols = line.trim().split(/\s+/);
    if (cols[0] === "TCP" && cols[3] === "LISTENING" && cols[1].endsWith(`:${PORT}`)) {
      pids.add(Number(cols[4]));
    }
  }
  return [...pids].filter((pid) => pid > 0);
}

function commandLine(pid) {
  try {
    return execFileSync(
      "powershell",
      ["-NoProfile", "-Command", `(Get-CimInstance Win32_Process -Filter 'ProcessId=${pid}').CommandLine`],
      { encoding: "utf8" },
    ).trim();
  } catch {
    return "";
  }
}

const norm = (s) => s.replaceAll("\\", "/").replace(/\/+/g, "/").toLowerCase();

/** Started by this script, or by a plain `vite` of this repo (before this script existed). */
function isOurVite(pid) {
  try {
    if (Number(fs.readFileSync(pidFile, "utf8")) === pid) return true;
  } catch {
    // No PID file.
  }
  const cmd = norm(commandLine(pid));
  return cmd.includes(`${norm(root)}/node_modules/`) && cmd.includes("/vite/bin/vite.js");
}

/** PIDs of this repo's MCS dev builds (src-tauri/target/…/mcs.exe) that are running. */
function runningDevMcs() {
  let out = "";
  try {
    out = execFileSync(
      "powershell",
      ["-NoProfile", "-Command", "Get-CimInstance Win32_Process -Filter \"Name='mcs.exe'\" | ForEach-Object { \"$($_.ProcessId)|$($_.ExecutablePath)\" }"],
      { encoding: "utf8" },
    );
  } catch {
    return [];
  }
  const target = `${norm(root)}/src-tauri/target/`;
  return out
    .split(/\r?\n/)
    .map((l) => l.trim().split("|"))
    .filter(([pid, exe]) => pid && exe && norm(exe).startsWith(target))
    .map(([pid]) => Number(pid));
}

function clearLeftover() {
  const pids = listeners();
  if (pids.length === 0) return;
  const inUse = runningDevMcs();
  if (inUse.length && pids.every(isOurVite)) {
    console.error(`[dev] MCS is already running from this repository (mcs.exe PID ${inUse.join(", ")}) and loads its screens from the`);
    console.error(`[dev] Vite server on port ${PORT}: replacing that server would leave it blank. Close that MCS first.`);
    process.exit(1);
  }
  for (const pid of pids) {
    if (!isOurVite(pid)) {
      const cmd = commandLine(pid) || "unknown";
      console.error(`[dev] port ${PORT} is in use by another program (PID ${pid}): ${cmd}`);
      process.exit(1);
    }
    console.log(`[dev] stopping a leftover Vite dev server on port ${PORT} (PID ${pid})`);
    try {
      execFileSync("taskkill", ["/T", "/F", "/PID", String(pid)], { stdio: "ignore" });
    } catch {
      // Already gone.
    }
  }
  // The port is released a moment after the process ends.
  const until = Date.now() + 5000;
  while (listeners().length > 0 && Date.now() < until) {
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 100);
  }
}

if (process.platform === "win32") {
  clearLeftover();
  fs.mkdirSync(path.dirname(pidFile), { recursive: true });
  fs.writeFileSync(pidFile, String(process.pid));
}

// Run Vite in this process (arguments after `npm run dev --` reach it through process.argv).
await import(pathToFileURL(viteBin).href);
