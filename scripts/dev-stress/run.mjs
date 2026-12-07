// Dev environment stress test: starts and kills `npm run dev` (scripts/dev.mjs + Vite) in the
// combinations that have broken development before, and checks what each leaves behind: who
// serves the port, whether a running MCS kept its server, whether an unrelated program survived.
//
//   node scripts/dev-stress/run.mjs [case…]       all cases, or only those named
//
// Windows only (dev.mjs only guards on Windows). No Rust build: a "running MCS" is a copy of
// node.exe named mcs.exe in a throwaway CARGO_TARGET_DIR (debug/ for a dev build, release/ for a
// release one), which is all dev.mjs looks at. Port MCS_DEV_PORT (default 1520): never the user's
// :1420 session. Each case cleans up after itself.
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "../..");
const PORT = Number(process.env.MCS_DEV_PORT ?? 1520);
if (PORT === 1420) throw new Error("MCS_DEV_PORT must not be 1420 (the real dev session)");
const PID_FILE = path.join(ROOT, "node_modules", ".cache", `mcs-dev-server-${PORT}.pid`);
const work = fs.mkdtempSync(path.join(os.tmpdir(), "mcs-dev-stress-"));
const TARGET = path.join(work, "target");
const env = { ...process.env, MCS_DEV_PORT: String(PORT), CARGO_TARGET_DIR: TARGET };

const ANSI = /\x1b\[[0-9;]*m/g;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const spawned = new Set();

// --- processes ---------------------------------------------------------------------------------

/** PIDs listening on PORT (as dev.mjs sees them). */
function listeners() {
  let out = "";
  for (const p of ["tcp", "tcpv6"]) out += execFileSync("netstat", ["-ano", "-p", p], { encoding: "utf8" });
  const pids = new Set();
  for (const line of out.split(/\r?\n/)) {
    const c = line.trim().split(/\s+/);
    if (c[0] === "TCP" && c[3] === "LISTENING" && c[1].endsWith(`:${PORT}`)) pids.add(Number(c[4]));
  }
  return [...pids].filter((p) => p > 0);
}

function alive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

function kill(pid, tree) {
  try {
    execFileSync("taskkill", [...(tree ? ["/T"] : []), "/F", "/PID", String(pid)], { stdio: "ignore" });
  } catch {
    // Already gone.
  }
}

function track(child) {
  spawned.add(child.pid);
  return child;
}

/** `npm run dev` as tauri dev starts it (cmd -> npm -> node scripts/dev.mjs). Kill `wrapper` alone
 *  and the server stays behind: the leftover a killed `tauri dev` leaves. */
function startDev() {
  const child = track(spawn("cmd.exe", ["/d", "/c", "npm run dev"], { cwd: ROOT, env, windowsHide: true }));
  let out = "";
  const add = (d) => (out += String(d).replace(ANSI, ""));
  child.stdout.on("data", add);
  child.stderr.on("data", add);
  const exited = new Promise((r) => child.on("exit", (code) => r(code)));
  return { wrapper: child.pid, out: () => out, exited };
}

/** Something else on the port (another app, another checkout's server). */
async function startForeign(host = "127.0.0.1") {
  const code = `require("http").createServer((q, s) => s.end("foreign")).listen(${PORT}, "${host}")`;
  const child = track(spawn(process.execPath, ["-e", code], { windowsHide: true, stdio: "ignore" }));
  await until(() => listeners().includes(child.pid), 5000, "the foreign server to listen");
  return child.pid;
}

/** A running MCS of this repository: `debug` (loads its screens from Vite) or `release`. */
function startMcs(kind) {
  const exe = path.join(TARGET, kind, "mcs.exe");
  if (!fs.existsSync(exe)) {
    fs.mkdirSync(path.dirname(exe), { recursive: true });
    try {
      fs.linkSync(process.execPath, exe);
    } catch {
      fs.copyFileSync(process.execPath, exe);
    }
  }
  return track(spawn(exe, ["-e", "setInterval(() => {}, 1e9)"], { windowsHide: true, stdio: "ignore" })).pid;
}

// --- checks ------------------------------------------------------------------------------------

async function until(test, ms, what) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await test()) return;
    await sleep(100);
  }
  throw new Error(`timed out waiting for ${what}`);
}

/** What answers on the port: "vite", "foreign" or null. */
async function serving() {
  for (const host of ["127.0.0.1", "[::1]"]) {
    try {
      const r = await fetch(`http://${host}:${PORT}/`, { signal: AbortSignal.timeout(1000) });
      const text = await r.text();
      return text.includes("/@vite/client") ? "vite" : text === "foreign" ? "foreign" : "other";
    } catch {
      // Not on this address.
    }
  }
  return null;
}

/** Watches the port while a case runs: the moment Vite stops answering is a blank MCS. */
function watchVite() {
  let lost = false;
  let on = true;
  (async () => {
    while (on) {
      if ((await serving()) !== "vite") lost = true;
      await sleep(150);
    }
  })();
  return { stop: () => ((on = false), lost) };
}

const serverPid = () => listeners()[0];

/** `npm run dev` that must start: its own Vite is ready (not one that was already there). */
async function devServing() {
  const dev = startDev();
  let code = null;
  dev.exited.then((c) => (code = c));
  await until(() => /ready in/.test(dev.out()) || code !== null, 30000, `Vite to start (output: ${dev.out()})`);
  expect(code === null, `npm run dev exited (${code}):\n${dev.out()}`);
  await until(async () => (await serving()) === "vite", 5000, "Vite to answer");
  return { ...dev, pid: serverPid() };
}

function expect(ok, msg) {
  if (!ok) throw new Error(msg);
}

/** `npm run dev` that must refuse: exits non-zero, with `says` in its output. */
async function expectRefusal(says) {
  const dev = startDev();
  const code = await Promise.race([dev.exited, sleep(30000).then(() => "still running")]);
  expect(code !== 0 && code !== "still running", `npm run dev should have refused, but ${code === "still running" ? "it kept running" : "exited 0"}:\n${dev.out()}`);
  expect(dev.out().includes(says), `expected "${says}" in:\n${dev.out()}`);
}

// --- cases -------------------------------------------------------------------------------------

const cases = {
  /** Plain start, then stopped the way the Tauri CLI stops it: the port and PID file are freed. */
  async "clean start and stop"() {
    const dev = await devServing();
    kill(dev.wrapper, true);
    await until(() => listeners().length === 0, 5000, "the port to be freed");
  },

  /** `tauri dev` killed, Vite left behind: the next run clears it and serves. */
  async "leftover is cleared"() {
    const old = await devServing();
    kill(old.wrapper, false);
    expect(alive(old.pid), "the leftover should still be running before the new start");
    const dev = await devServing();
    expect(!alive(old.pid), "the leftover Vite should have been stopped");
    expect(dev.out().includes("stopping a leftover"), `expected the leftover message in:\n${dev.out()}`);
  },

  /** Leftover twice in a row (a run killed, then the next one killed too). */
  async "leftover of a leftover"() {
    const a = await devServing();
    kill(a.wrapper, false);
    const b = await devServing();
    kill(b.wrapper, false);
    await devServing();
    expect(!alive(a.pid) && !alive(b.pid), "both leftovers should have been stopped");
  },

  /** A dev MCS still uses the leftover's server: refuse, and the MCS never loses it. */
  async "dev MCS keeps its server"() {
    const old = await devServing();
    kill(old.wrapper, false);
    startMcs("debug");
    const watch = watchVite();
    await expectRefusal("MCS is already running from this repository");
    await sleep(500);
    expect(!watch.stop(), "the running MCS's Vite stopped answering (a blank MCS)");
    expect(alive(old.pid), "the running MCS's Vite was killed");
  },

  /** A release MCS doesn't use Vite: the leftover is cleared as usual. */
  async "release MCS doesn't block"() {
    const old = await devServing();
    kill(old.wrapper, false);
    startMcs("release");
    await devServing();
    expect(!alive(old.pid), "the leftover Vite should have been stopped");
  },

  /** Only another program on the port: reported, left alone. */
  async "foreign program is left alone"() {
    const foreign = await startForeign();
    await expectRefusal("in use by another program");
    expect(alive(foreign), "the other program was killed");
  },

  /** Our leftover Vite and another program on the port at once: nothing is killed. */
  async "leftover beside a foreign program"() {
    const old = await devServing();
    kill(old.wrapper, false);
    // Vite took one loopback address (IPv4 or IPv6); the other program takes the other one.
    let foreign;
    try {
      foreign = await startForeign("127.0.0.1");
    } catch {
      foreign = await startForeign("::1");
    }
    startMcs("debug");
    await expectRefusal("in use by another program");
    expect(alive(foreign), "the other program was killed");
    expect(alive(old.pid), "our Vite was killed before the refusal (a blank MCS)");
  },

  /** The PID file names a process that ended, and Windows gave its PID to another program on the
   *  port: that program must not be taken for our Vite and killed. */
  async "stale PID file names a foreign program"() {
    const foreign = await startForeign();
    fs.mkdirSync(path.dirname(PID_FILE), { recursive: true });
    fs.writeFileSync(PID_FILE, String(foreign));
    await expectRefusal("in use by another program");
    expect(alive(foreign), "the other program was taken for our Vite and killed");
  },

  /** Two `npm run dev` at the same moment (two terminals, a double launch): one serves, and once
   *  its `tauri dev` is killed the next run still recognizes it as our leftover. */
  async "two starts at once"() {
    // A race: which one wins varies, so a few rounds.
    for (let round = 1; round <= 5; round++) {
      const a = startDev();
      const b = startDev();
      await until(async () => (await serving()) === "vite", 30000, "Vite to serve");
      await Promise.race([Promise.any([a.exited, b.exited]), sleep(15000)]);
      await sleep(1000);
      const pid = serverPid();
      kill(a.wrapper, false);
      kill(b.wrapper, false);
      await devServing().catch((e) => {
        throw new Error(`round ${round}: ${e.message}\n--- race:\n${a.out()}\n${b.out()}`);
      });
      expect(!alive(pid), `round ${round}: the survivor of the race should have been cleared as a leftover`);
      await cleanup();
    }
  },
};

// --- run ---------------------------------------------------------------------------------------

async function cleanup() {
  for (const pid of spawned) kill(pid, true);
  spawned.clear();
  for (const pid of listeners()) {
    // Only what this script started can be on its port; a leftover of a failed case included.
    kill(pid, true);
  }
  fs.rmSync(PID_FILE, { force: true });
  await until(() => listeners().length === 0, 10000, `port ${PORT} to be free`);
}

if (process.platform !== "win32") {
  console.log("dev-stress: Windows only (scripts/dev.mjs guards only there)");
  process.exit(0);
}
if (listeners().length) {
  console.error(`port ${PORT} is in use before the run: set MCS_DEV_PORT to a free port`);
  process.exit(1);
}
const only = process.argv.slice(2);
const names = Object.keys(cases).filter((n) => only.length === 0 || only.some((o) => n.includes(o)));
let failed = 0;
for (const name of names) {
  const t = Date.now();
  try {
    await cases[name]();
    console.log(`ok    ${name} (${((Date.now() - t) / 1000).toFixed(1)} s)`);
  } catch (e) {
    failed++;
    console.log(`FAIL  ${name}: ${e.message}`);
  } finally {
    await cleanup();
  }
}
fs.rmSync(work, { recursive: true, force: true });
console.log(`${names.length - failed}/${names.length} passed`);
process.exit(failed ? 1 : 0);
