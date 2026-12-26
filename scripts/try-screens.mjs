// Checks what a built MCS has on screen, not only that it starts: every screen by its texts, a
// vehicle, a plan and a log. Fails when a text is missing, a panel has stopped working, a symbol is
// an empty box, or the log has an error. For build.yml, which gives it the packaged programs:
//
//   node scripts/try-screens.mjs <mcs program> <folder for the pictures> [--simulator]
//
// Each run is of a new user, offline, with files of its own and made-up map tiles; the vehicle is
// this script, on 127.0.0.1. --simulator also starts the one that comes with MCS (Windows): it
// listens on all interfaces, so on GitHub's PCs only.
import { spawn } from "node:child_process";
import dgram from "node:dgram";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { ownFiles } from "./own-files.mjs";

const args = process.argv.slice(2);
const simulator = args.includes("--simulator");
const [program, out] = args.filter((a) => !a.startsWith("--"));
if (!program || !out) {
  console.error("usage: try-screens.mjs <mcs program> <folder for the pictures> [--simulator]");
  process.exit(2);
}
if (simulator && process.env.GITHUB_ACTIONS !== "true") {
  console.error("--simulator: only on GitHub's PCs, it listens on all interfaces");
  process.exit(2);
}
const root = path.resolve(import.meta.dirname, "..");
const pictures = path.resolve(out);
fs.mkdirSync(pictures, { recursive: true });
const work = fs.mkdtempSync(path.join(os.tmpdir(), "mcs-screens-"));

// ---- MAVLink 1, as much as a plane needs to be seen (mavlink.io/en/guide/serialization.html)
const EXTRA = { 0: 50, 33: 104, 253: 83 }; // each message's CRC_EXTRA
let sequence = 0;
function frame(id, payload) {
  const b = Buffer.concat([Buffer.from([0xfe, payload.length, sequence++ & 255, 1, 1, id]), payload]);
  let crc = 0xffff;
  for (const byte of [...b.subarray(1), EXTRA[id]]) {
    let t = (byte ^ crc) & 255;
    t = (t ^ (t << 4)) & 255;
    crc = ((crc >> 8) ^ (t << 8) ^ (t << 3) ^ (t >> 4)) & 0xffff;
  }
  return Buffer.concat([b, Buffer.from([crc & 255, crc >> 8])]);
}
/** An ArduPlane in LOITER, armed. */
function heartbeat() {
  const p = Buffer.alloc(9);
  p.writeUInt32LE(12, 0);
  p.set([1, 3, 128 + 1, 4, 3], 4);
  return frame(0, p);
}
function position(seconds) {
  const p = Buffer.alloc(28);
  p.writeUInt32LE(seconds * 1000, 0);
  p.writeInt32LE(418594000 + seconds * 1000, 4);
  p.writeInt32LE(-876085000, 8);
  p.writeInt32LE(280000, 12);
  p.writeInt32LE(100000, 16);
  p.writeInt16LE(1100, 20);
  return frame(33, p);
}
function message(text) {
  const p = Buffer.alloc(51);
  p[0] = 6;
  p.write(text, 1, "latin1");
  return frame(253, p);
}

/** A telemetry log: each message after its time, µs. */
function sampleLog(file) {
  const parts = [];
  for (let s = 0; s < 60; s++) {
    const time = Buffer.alloc(8);
    time.writeBigUInt64BE(1_760_000_000_000_000n + BigInt(s) * 1_000_000n);
    for (const m of [heartbeat(), position(s), ...(s === 5 ? [message(LOGGED)] : [])]) parts.push(time, m);
  }
  fs.writeFileSync(file, Buffer.concat(parts));
}

async function freePort() {
  const s = dgram.createSocket("udp4");
  await new Promise((r) => s.bind(0, "127.0.0.1", r));
  const { port } = s.address();
  await new Promise((r) => s.close(r));
  return port;
}

// ---- One run of MCS
let failures = 0;
/** `steps`: for `--do`, before the picture; `expected`: texts that must be in it. */
async function look({ name, options, steps, expected }) {
  const dir = path.join(work, name);
  const [picture, texts] = [path.join(pictures, `${name}.png`), path.join(pictures, `${name}.txt`)];
  for (const f of [picture, texts]) fs.rmSync(f, { force: true });
  const env = { ...process.env, ...ownFiles(dir) };
  const started = Date.now();
  const ended = await new Promise((done) => {
    const p = spawn(program, ["--fake-tiles", ...options, "--do", steps, "--screenshot", picture, "--texts", texts], { env, stdio: "inherit" });
    const late = setTimeout(() => (p.kill(), done("it was still open after 4 minutes")), 240_000);
    p.on("error", (e) => (clearTimeout(late), done(`it did not start: ${e.message}`)));
    p.on("exit", (code, signal) => (clearTimeout(late), done(code === 0 ? null : `it ended with ${code ?? signal}`)));
  });
  const problems = ended ? [ended] : [];
  // A window that stayed empty makes a picture of a few kB.
  if (!fs.existsSync(picture) || fs.statSync(picture).size < 20_000) problems.push("no picture, or an empty one");
  const shown = fs.existsSync(texts) ? fs.readFileSync(texts, "utf8").split("\n").filter(Boolean) : [];
  for (const t of expected) if (!shown.includes(t)) problems.push(`not on screen: "${t}"`);
  for (const t of shown) {
    if (t.includes("stopped working")) problems.push(`on screen: "${t}"`);
    if (t.includes("\ufffd")) problems.push(`a symbol no font has (\ufffd): "${t}"`);
  }
  const file = path.join(dir, "mcs.log");
  const log = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
  if (!log) problems.push("it wrote no log");
  // "2026-12-03T14:05:09.123Z ERROR mcs::panic: …"; panics are errors too.
  problems.push(...log.split("\n").filter((l) => /^\S+Z ERROR /.test(l)).map((l) => `in its log: ${l}`));
  if (log.includes("DejaVu Sans is not installed")) problems.push("DejaVu Sans is not installed");
  console.log(`${problems.length ? "FAILED" : "ok"}: ${name} (${((Date.now() - started) / 1000).toFixed(1)} s, ${shown.length} texts)`);
  if (!problems.length) return;
  failures++;
  for (const p of problems) console.log(`  ${p}`);
  console.log(`  On screen: ${shown.join(" | ")}\n  Its log:\n${log}`);
}

/** The step that waits for a text. */
const see = (text) => `see:${text.replaceAll(" ", "_")}`;
const LOGGED = "Sample log message";
const TOP = ["FLIGHT", "MISSION", "REVIEW", "SIMULATE", "VEHICLE", "SETTINGS"];
// Tabs and pages a new user finds on each screen.
const SCREENS = {
  flight: ["HUD", "Quick", "Actions", "Messages", "Status", "Data Graph", "Flight Map", "Parameters", "NO VEHICLE"],
  mission: ["Mission Map", "Mission", "Mission Graph", "Waypoint", "Rally point", "Use vehicle home", "0 items"],
  review: ["Log Graph", "Log Map", "Log Messages", "Log Playback", "No log open."],
  simulate: ["HUD", "Flight Map", "Simulator", "Physics model", "Start", "Stop"],
  vehicle: ["CALIBRATE", "Accelerometer", "Failsafes", "Full Parameter Tree", "Install Firmware", "Preflight check"],
  settings: ["Logic Functions", "GCS Relay", "Online services", "Plugins", "Units", "Mission planning"],
};
const runs = Object.entries(SCREENS).map(([screen, titles]) => ({
  name: screen,
  options: ["--screen", screen],
  steps: see(titles.at(-1)),
  expected: [...TOP, ...titles],
}));

const port = await freePort();
const socket = dgram.createSocket("udp4");
socket.on("error", () => {}); // MCS isn't listening yet, or no more
let seconds = 0;
const vehicle = setInterval(() => {
  for (const m of [heartbeat(), position(seconds++)]) socket.send(m, port, "127.0.0.1");
}, 1000);
runs.push({
  name: "vehicle-connected",
  options: ["--screen", "flight", "--connect", `udp:${port}`],
  // "Disarm" is on the Actions tab only: the HUD too says ARMED, but for 5 s.
  steps: "see:Loiter press:Actions see:Disarm see:ARMED",
  expected: ["1-FIXED_WING", "Loiter", "ARMED"],
});

const plan = path.join(root, "samples", "Meigs Field Mission.waypoints");
runs.push({
  name: "plan",
  options: ["--screen", "mission", "--plan", plan],
  steps: see("9 items"),
  expected: ["9 items", "1.64 km", "TAKEOFF", "WAYPOINT"],
});

const log = path.join(work, "sample.tlog");
sampleLog(log);
runs.push({ name: "log", options: ["--screen", "review", "--log", log], steps: see(LOGGED), expected: [LOGGED, "sample.tlog", "GLOBAL_POSITION_INT"] });

// A few at a time: most of a run is waiting.
const waiting = [...runs];
const worker = async () => {
  while (waiting.length) await look(waiting.shift());
};
await Promise.all([worker(), worker(), worker()]);
clearInterval(vehicle);
socket.close();

// By itself: it needs the PC. The name is the vehicle's, in the top bar.
if (simulator) {
  await look({ name: "simulator", options: ["--screen", "simulate"], steps: "press:Start see:DISARMED", expected: ["1-FIXED_WING", "DISARMED"] });
}

fs.rmSync(work, { recursive: true, force: true, maxRetries: 5 });
console.log(failures ? `${failures} failed; the pictures and texts are in ${pictures}` : "All screens are as they should be");
process.exitCode = failures ? 1 : 0;
