// Fetch the ArduPilot SITL simulators that ship inside the MCS installer, into
// src-tauri/sitl-bundle/ (bundled as $INSTDIR\sitl by tauri.conf.json `bundle.resources`).
// Runs before every `npm run tauri build` (beforeBuildCommand); files already there are kept,
// so later builds are offline. `node scripts/fetch-sitl.mjs --update` fetches them again.
//
// Same Windows (cygwin) builds Mission Planner and MCS download: the current *stable* release
// of ArduPlane, ArduCopter and ArduRover, the cygwin DLLs they share, and the default
// parameter files MCS starts them with (crates/mcs-core/src/sitl.rs, `preset`). ArduPilot
// only publishes Windows SITL builds for the current stable / beta / master, not older versions.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const OUT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "sitl-bundle");
const SITL = "https://firmware.ardupilot.org/Tools/MissionPlanner/sitl/";
const PARAMS = "https://raw.githubusercontent.com/ArduPilot/ardupilot/master/Tools/autotest/";
const BINARIES = [
  ["PlaneStable/ArduPlane.elf", "ArduPlane.exe"],
  ["CopterStable/ArduCopter.elf", "ArduCopter.exe"],
  ["RoverStable/ArduRover.elf", "ArduRover.exe"],
];
const DLLS = [
  "cygatomic-1.dll", "cyggcc_s-1.dll", "cyggcc_s-seh-1.dll", "cyggomp-1.dll", "cygiconv-2.dll",
  "cygintl-8.dll", "cygquadmath-0.dll", "cygssp-0.dll", "cygstdc++-6.dll", "cygwin1.dll",
];
// The stable builds share one set of DLLs: take them from the Plane folder.
const FILES = [
  ...BINARIES.map(([from, to]) => [SITL + from, to]),
  ...DLLS.map((d) => [SITL + "PlaneStable/" + encodeURIComponent(d), d]),
  ...[
    "models/plane.parm",
    "default_params/quadplane.parm",
    "default_params/copter.parm",
    "default_params/rover.parm",
    "default_params/motorboat.parm",
  ].map((p) => [PARAMS + p, "params/" + p]),
];

const update = process.argv.includes("--update");
fs.mkdirSync(OUT, { recursive: true });
let fetched = 0;
for (const [url, rel] of FILES) {
  const dest = path.join(OUT, rel);
  if (!update && fs.existsSync(dest)) continue;
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  process.stdout.write(`SITL bundle: ${rel} … `);
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  const bytes = Buffer.from(await res.arrayBuffer());
  fs.writeFileSync(dest + ".part", bytes);
  fs.renameSync(dest + ".part", dest);
  console.log(`${(bytes.length / 1048576).toFixed(1)} MB`);
  fetched++;
}

// Record which versions are in the bundle (from the version string inside each binary).
const versions = BINARIES.map(([, exe]) => {
  const text = fs.readFileSync(path.join(OUT, exe)).toString("latin1");
  return text.match(/Ardu[A-Za-z]+ V\d+\.\d+\.\d+[\w-]*/)?.[0] ?? `${exe}: version unknown`;
});
fs.writeFileSync(path.join(OUT, "VERSION.txt"), versions.join("\r\n") + "\r\n");
console.log(`SITL bundle: ${fetched ? `fetched ${fetched} file(s)` : "up to date"} (${versions.join(", ")})`);
