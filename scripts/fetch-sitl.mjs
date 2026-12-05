// Fetch the ArduPilot SITL simulators that ship inside the MCS installer, into
// src-tauri/sitl-bundle/ (bundled as $INSTDIR\sitl by tauri.conf.json `bundle.resources`).
// Runs before every `npm run tauri build` (beforeBuildCommand); files already there are kept,
// so later builds are offline. `node scripts/fetch-sitl.mjs --update` fetches them again.
//
// Same Windows (cygwin) builds Mission Planner and MCS download: the current *stable* release
// of ArduPlane, ArduCopter and ArduRover, the cygwin DLLs they share, and the default
// parameter files MCS starts them with (crates/mcs-vehicle/src/sitl.rs, `preset`). ArduPilot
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

// License notice (installed as sitl\NOTICE.txt, licenses in sitl\licenses\): the simulators are
// ArduPilot (GPLv3) built against Cygwin; the source is named by the exact commit and version
// found inside the binaries, so the notice always matches what ships.
const latin = (f) => fs.readFileSync(path.join(OUT, f)).toString("latin1");
const commits = [...new Set(BINARIES.map(([, exe]) => latin(exe).match(/Ardu[A-Za-z]+ V[\d.]+[\w-]* \(([0-9a-f]{7,40})\)/)?.[1] ?? "unknown"))];
const cygwin = latin("cygwin1.dll").match(/cygwin-(\d+\.\d+\.\d+-\d+)\//)?.[1] ?? "unknown";
const gettext = latin("cygintl-8.dll").match(/gettext-\d+\.\d+(\.\d+)?/)?.[0] ?? "gettext";
const notice = `ArduPilot SITL simulators shipped with MCS
==========================================

The files in this folder are not part of MCS's own code. They are unmodified
programs and libraries downloaded from ${SITL}
(the Windows SITL builds ArduPilot publishes) by scripts/fetch-sitl.mjs.

ArduPlane.exe, ArduCopter.exe, ArduRover.exe
  ${versions.join(", ")}
  ArduPilot, licensed under the GNU General Public License version 3
  (licenses/GPL-3.0.txt).
  Source code: https://github.com/ArduPilot/ardupilot
  Exact source of these builds: commit ${commits.join(", ")}
    https://github.com/ArduPilot/ardupilot/tree/${commits[0]}

cygwin1.dll (Cygwin ${cygwin})
  The Cygwin API library, licensed under the GNU Lesser General Public License
  version 3 or later (licenses/LGPL-3.0.txt, together with licenses/GPL-3.0.txt),
  with the Cygwin linking exception (https://cygwin.com/licensing.html).
  Source code: https://cygwin.com/git/?p=newlib-cygwin.git (tag cygwin-${cygwin.replace(/-\d+$/, "")})
  and the Cygwin source packages on any Cygwin mirror (https://cygwin.com/mirrors.html).

cyggcc_s-1.dll, cyggcc_s-seh-1.dll, cygstdc++-6.dll, cygatomic-1.dll, cyggomp-1.dll, cygssp-0.dll
  GCC runtime libraries, licensed under the GNU General Public License version 3
  with the GCC Runtime Library Exception version 3.1 (licenses/GPL-3.0.txt,
  licenses/GCC-exception-3.1.txt).
cygquadmath-0.dll
  GCC's libquadmath, licensed under the GNU Lesser General Public License
  version 2.1 or later (licenses/LGPL-2.1.txt).
  Source code (GCC): https://gcc.gnu.org/git.html and the Cygwin gcc source
  package on any Cygwin mirror.

cygiconv-2.dll (GNU libiconv), cygintl-8.dll (libintl, GNU ${gettext})
  GNU Lesser General Public License version 2.1 or later (licenses/LGPL-2.1.txt).
  Source code: the Cygwin libiconv and gettext source packages on any Cygwin
  mirror; https://www.gnu.org/software/libiconv/, https://www.gnu.org/software/gettext/

params/
  Default parameter files from ArduPilot's Tools/autotest (GPLv3, as above).

The full license texts are in the licenses folder next to this file.
`;
fs.writeFileSync(path.join(OUT, "NOTICE.txt"), notice.replace(/\r?\n/g, "\r\n"));
fs.mkdirSync(path.join(OUT, "licenses"), { recursive: true });
// The top-level texts only (licenses/third-party/ is for MCS's own dependencies).
for (const f of fs.readdirSync(path.join(OUT, "..", "..", "licenses"), { withFileTypes: true }).filter((e) => e.isFile()).map((e) => e.name)) {
  fs.copyFileSync(path.join(OUT, "..", "..", "licenses", f), path.join(OUT, "licenses", f));
}
console.log(`SITL bundle: ${fetched ? `fetched ${fetched} file(s)` : "up to date"} (${versions.join(", ")})`);
