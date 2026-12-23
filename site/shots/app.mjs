// Start or stop one copy of the full desktop app for the guide's pictures, with ArduPilot's own
// simulator behind it. Slots (1-9) don't meet: each has its own ports and scratch folder, and
// nothing reaches the settings, plans or simulators of the MCS you use. MCS shows its folders on some
// screens: give a scratch folder without your name in it (C:\Users\Public\mcs-docs\slot1).
//
//   npx tauri build --no-bundle                                    once, from the repo root
//   node site/shots/app.mjs start <slot> <scratch dir> [plane|copter|none]   (default plane)
//   node site/shots/app.mjs stop  <slot> <scratch dir>
//
// Slot n: the app's debug port is 9340 + n, its simulator listens on TCP 5760 + 10 n (SITL's -I n).
// "none": no simulator and not connected; use it for the SIMULATE screen, which starts its own
// (always on TCP 5760: one slot at a time).
//
// MCS_SITL_BIN: a folder with PlaneStable\ArduPlane.exe and CopterStable\ArduCopter.exe (default:
// the ones MCS installed for you, which Windows Firewall already knows).
import fs from "node:fs";
import path from "node:path";
import { execFileSync, spawn } from "node:child_process";
import { connect } from "node:net";
import { launchApp, stopApp } from "../../e2e/driver/launch.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const [cmd, slotArg, dirArg, vehicle = "plane"] = process.argv.slice(2);
const slot = Number(slotArg);
const VEHICLES = {
  plane: { exe: "PlaneStable/ArduPlane.exe", model: "plane", params: ["models/plane.parm"] },
  copter: { exe: "CopterStable/ArduCopter.exe", model: "+", params: ["default_params/copter.parm"] },
  none: null,
};
if (!["start", "stop"].includes(cmd) || !(slot >= 1 && slot <= 9) || !dirArg || !(vehicle in VEHICLES)) {
  console.error("usage: node site/shots/app.mjs start|stop <slot 1-9> <scratch dir> [plane|copter|none]");
  process.exit(2);
}
const dir = path.resolve(dirArg);
const simPid = path.join(dir, "sitl.pid");
const simPort = 5760 + 10 * slot;

function stop() {
  stopApp(path.join(dir, "app"));
  if (!fs.existsSync(simPid)) return;
  const pid = fs.readFileSync(simPid, "utf8");
  // Only if that process is still a simulator (Windows reuses ids).
  const name = execFileSync("tasklist", ["/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], { encoding: "utf8" });
  if (/Ardu(Plane|Copter)\.exe/i.test(name)) execFileSync("taskkill", ["/T", "/F", "/PID", pid], { stdio: "ignore" });
  fs.rmSync(simPid);
}

const listening = (port) =>
  new Promise((resolve) => {
    const s = connect(port, "127.0.0.1");
    s.once("connect", () => (s.destroy(), resolve(true)));
    s.once("error", () => resolve(false));
  });

stop();
if (cmd === "stop") process.exit(0);

const v = VEHICLES[vehicle];
if (v) {
  if (await listening(simPort)) throw new Error(`TCP ${simPort} is taken: use another slot`);
  const bin = process.env.MCS_SITL_BIN ?? path.join(process.env.LOCALAPPDATA, "MCS", "sitl");
  const exe = path.join(bin, v.exe);
  const run = path.join(dir, "sitl", vehicle);
  fs.mkdirSync(run, { recursive: true });
  const params = v.params.map((p) => path.join(ROOT, "src-tauri/sitl-bundle/params", p));
  const log = fs.openSync(path.join(run, "sitl.log"), "w");
  // Meigs Field, Chicago (closed; now a park): a public place, where the web demo flies too.
  const args = [`-M${v.model}`, "-O41.8584,-87.6083,181,0", "-s1", `-I${slot}`, "--serial0", "tcp:0", "--defaults", params.join(",")];
  const sim = spawn(exe, args, { cwd: run, env: { ...process.env, HOME: run }, detached: true, windowsHide: true, stdio: ["ignore", log, log] });
  sim.on("error", (e) => {
    console.error(`the simulator did not start: ${e.message}`);
    process.exit(1);
  });
  sim.unref();
  fs.writeFileSync(simPid, String(sim.pid));
}

if (v) process.env.MCS_AUTOCONNECT = `tcp:127.0.0.1:${simPort}`;
else delete process.env.MCS_AUTOCONNECT;
try {
  const exe = process.env.MCS_SHOTS_EXE ?? path.join(ROOT, "target/release/mcs.exe");
  const app = await launchApp({ dir: path.join(dir, "app"), exe, port: 9340 + slot });
  console.log(`READY in ${app.readyS.toFixed(1)} s: slot ${slot}, ${vehicle}`);
  process.exit(0);
} catch (e) {
  stop();
  console.error(e.message);
  process.exit(1);
}
