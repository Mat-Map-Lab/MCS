// Fetch the ArduPilot SITL simulators that ship inside the MCS installer, into
// src-tauri/sitl-bundle/ (bundled as $INSTDIR\sitl by tauri.conf.json `bundle.resources`).
// Runs before every `npm run tauri build` (beforeBuildCommand); files already there are kept,
// so later builds are offline. `node scripts/fetch-sitl.mjs --update` fetches them again.
//
// Same Windows (cygwin) builds Mission Planner and MCS download: the current *stable* release
// of ArduPlane, ArduCopter and ArduRover, the cygwin DLLs they share, and the default
// parameter files MCS starts them with (crates/mcs-vehicle/src/sitl.rs, `frames!`). ArduPilot
// only publishes Windows SITL builds for the current stable / beta / master, not older versions.
import crypto from "node:crypto";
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
// Only the DLLs the 64-bit simulators load (as `DLLS` in crates/mcs-vehicle/src/sitl.rs); the
// server's folders also hold 32-bit ones they never use.
const DLLS = ["cyggcc_s-seh-1.dll", "cygiconv-2.dll", "cygintl-8.dll", "cygstdc++-6.dll", "cygwin1.dll"];
// The source of the Cygwin DLLs is attached to this version's GitHub Release
// (scripts/fetch-cygwin-sources.mjs, RELEASING.md); the notice links to it. A nightly
// (<version>-nightly.<date>, nightly.yml) links to the rolling `nightly` release instead.
const REPO_URL = "https://github.com/Mat-Map-Lab/MCS"; // as REPO_URL in src/shell/AboutDialog.tsx
const VERSION = JSON.parse(fs.readFileSync(path.join(OUT, "..", "..", "package.json"), "utf8")).version;
const RELEASE_URL = `${REPO_URL}/releases/tag/${VERSION.includes("-nightly.") ? "nightly" : `v${VERSION}`}`;
// Every default parameter file a physics model names (`frames!` in sitl.rs, the one list), so
// any model starts offline with its defaults. They are a few hundred bytes each.
const PARAM_FILES = [
  ...new Set(
    Array.from(
      fs.readFileSync(path.join(OUT, "..", "..", "crates", "mcs-vehicle", "src", "sitl.rs"), "utf8").matchAll(/"((?:models|default_params)\/[\w.-]+\.parm)"/g),
      (m) => m[1],
    ),
  ),
];
if (PARAM_FILES.length < 10) throw new Error(`sitl.rs: found only ${PARAM_FILES.length} parameter files`);
// The stable builds share one set of DLLs: take them from the Plane folder.
const FILES = [
  ...BINARIES.map(([from, to]) => [SITL + from, to]),
  ...DLLS.map((d) => [SITL + "PlaneStable/" + encodeURIComponent(d), d]),
  ...PARAM_FILES.map((p) => [PARAMS + p, "params/" + p]),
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
// DLLs an older version of this script fetched would otherwise still go into the installer.
for (const f of fs.readdirSync(OUT).filter((f) => f.toLowerCase().endsWith(".dll") && !DLLS.includes(f))) {
  fs.rmSync(path.join(OUT, f));
  console.log(`SITL bundle: removed ${f} (not used)`);
}

// License notice (installed as sitl\NOTICE.txt, licenses in sitl\licenses\): the simulators are
// ArduPilot (GPLv3) built against Cygwin. The installer holds no source code: the notice links
// to the exact ArduPilot commit (read from the binaries) and to this version's GitHub Release,
// where the Cygwin source packages are attached; it names them from cygwin-sources.json
// (scripts/fetch-cygwin-sources.mjs) when that file describes these exact DLLs.
const latin = (f) => fs.readFileSync(path.join(OUT, f)).toString("latin1");
const builds = BINARIES.map(([, exe]) => {
  const m = latin(exe).match(/(Ardu[A-Za-z]+ V\d+\.\d+\.\d+[\w-]*)(?: \(([0-9a-f]{7,40})\))?/);
  return { version: m?.[1] ?? `${exe}: version unknown`, commit: m?.[2] };
});
const versions = builds.map((b) => b.version);
const commits = [...new Set(builds.map((b) => b.commit).filter(Boolean))];
// One line per program, "ArduPlane V4.7.3 (7881f752)"; vite.config.ts reads the commits from it
// for the About dialog.
fs.writeFileSync(path.join(OUT, "VERSION.txt"), builds.map((b) => b.version + (b.commit ? ` (${b.commit})` : "")).join("\r\n") + "\r\n");
const commitUrl = (c) => `https://github.com/ArduPilot/ardupilot/tree/${c}`;
const cygwin = latin("cygwin1.dll").match(/cygwin-(\d+\.\d+\.\d+-\d+)\//)?.[1] ?? "unknown";
const gettext = latin("cygintl-8.dll").match(/gettext-\d+\.\d+(\.\d+)?/)?.[0] ?? "gettext";

const sha256 = (f) =>
  crypto
    .createHash("sha256")
    .update(fs.readFileSync(path.join(OUT, f)))
    .digest("hex");
let cygwinSources = [];
try {
  const list = JSON.parse(fs.readFileSync(path.join(OUT, "cygwin-sources.json"), "utf8"));
  const recorded = new Map(list.flatMap((s) => s.dlls.map((d) => [d.name, d.sha256])));
  if (DLLS.every((d) => recorded.get(d) === sha256(d))) cygwinSources = list;
} catch {
  // not there: named generically below
}
if (!cygwinSources.length) {
  console.warn(
    "SITL bundle: the Cygwin source packages of these DLLs are not recorded; for a release run node scripts/fetch-cygwin-sources.mjs (RELEASING.md)",
  );
}
/** The source package file attached to the release for a DLL, or a description of it. */
const sourceOf = (dll, pkg) => cygwinSources.find((s) => s.dlls.some((d) => d.name === dll))?.file ?? `the Cygwin ${pkg} source package`;

const notice = `ArduPilot SITL simulators shipped with MCS
==========================================

The files in this folder are not part of MCS's own code. They are unmodified
programs and libraries downloaded from ${SITL}
(the Windows SITL builds ArduPilot publishes) by scripts/fetch-sitl.mjs.

Where to get their source code
------------------------------
The installer does not contain it; it is available here:

  ArduPlane.exe, ArduCopter.exe, ArduRover.exe: ArduPilot's repository at the
  exact commit these programs were built from:
    ${commits.length ? commits.map(commitUrl).join("\n    ") : "https://github.com/ArduPilot/ardupilot (commit unknown)"}
  (git clone https://github.com/ArduPilot/ardupilot, git checkout <commit>,
  then git submodule update --init --recursive for the libraries it includes.)

  The Cygwin DLLs: the exact Cygwin source packages are attached to the
  MCS ${VERSION} release, as separate downloads beside the installer:
    ${RELEASE_URL}
${cygwinSources.length ? cygwinSources.map((s) => `    ${s.file}  (${s.packages.join(", ")})`).join("\n") : "    (one Cygwin source package for each library below)"}

ArduPlane.exe, ArduCopter.exe, ArduRover.exe
  ${versions.join(", ")}
  ArduPilot, licensed under the GNU General Public License version 3
  (licenses/GPL-3.0.txt).
  Source code: commit ${commits.join(", ") || "unknown"} of https://github.com/ArduPilot/ardupilot

cygwin1.dll (Cygwin ${cygwin})
  The Cygwin API library, licensed under the GNU Lesser General Public License
  version 3 or later (licenses/LGPL-3.0.txt, together with licenses/GPL-3.0.txt),
  with the Cygwin linking exception (https://cygwin.com/licensing.html).
  Source code: ${sourceOf("cygwin1.dll", "cygwin")} on the release page above;
  also https://cygwin.com/git/?p=newlib-cygwin.git (tag cygwin-${cygwin.replace(/-\d+$/, "")}).

cyggcc_s-seh-1.dll, cygstdc++-6.dll
  GCC runtime libraries (libgcc, libstdc++), licensed under the GNU General
  Public License version 3 with the GCC Runtime Library Exception version 3.1
  (licenses/GPL-3.0.txt, licenses/GCC-exception-3.1.txt).
  Source code: ${sourceOf("cyggcc_s-seh-1.dll", "gcc")} on the release page above.

cygiconv-2.dll (GNU libiconv), cygintl-8.dll (libintl, GNU ${gettext})
  GNU Lesser General Public License version 2.1 or later (licenses/LGPL-2.1.txt).
  Source code: ${sourceOf("cygiconv-2.dll", "libiconv")} and ${sourceOf("cygintl-8.dll", "gettext")}
  on the release page above.

params/
  Default parameter files from ArduPilot's Tools/autotest (GPLv3, as above).

The full license texts are in the licenses folder next to this file.
`;
fs.writeFileSync(path.join(OUT, "NOTICE.txt"), notice.replace(/\r?\n/g, "\r\n"));
fs.mkdirSync(path.join(OUT, "licenses"), { recursive: true });
// The top-level texts only (licenses/third-party/ is for MCS's own dependencies).
for (const f of fs
  .readdirSync(path.join(OUT, "..", "..", "licenses"), { withFileTypes: true })
  .filter((e) => e.isFile())
  .map((e) => e.name)) {
  fs.copyFileSync(path.join(OUT, "..", "..", "licenses", f), path.join(OUT, "licenses", f));
}
console.log(`SITL bundle: ${fetched ? `fetched ${fetched} file(s)` : "up to date"} (${versions.join(", ")})`);
