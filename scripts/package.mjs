// Builds MCS as it ships (Cargo's `dist` profile) and makes this PC's packages of it:
//
//   node scripts/package.mjs [nsis] [portable] [deb] [rpm] [dmg] [--target <triple>] [--no-build]
//
// The page MCS serves to browsers goes into the program: it is built first (scripts/build-web.mjs
// says what that needs), unless MCS_WEB_PAGE names the folder of one.
//
// Windows: the installer (packaging/windows/installer.nsi, NSIS) and the portable zip.
// Linux: .deb and .rpm (cargo-deb, cargo-generate-rpm: [package.metadata] in Cargo.toml).
// macOS: a .dmg for the target's CPU. None named: all of this system's. They go to
// <target folder>/package/<kind>/. Each has the program, LICENSE, THIRD-PARTY-NOTICES.txt and the
// command-line tools (bin/); on Windows also the simulators (sitl/, scripts/fetch-sitl.mjs).
//
// The version is Cargo.toml's (scripts/set-version.mjs). Names, install folders and package
// names are those of the packages MCS had before (Tauri's), so an installed MCS is upgraded.
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const PACKAGING = path.join(ROOT, "packaging");
const SITL = path.join(PACKAGING, "sitl-bundle");
const TOOLS = path.join(PACKAGING, "bin-bundle");
// Built from its own release zip, its SHA-256 pinned. The second address is a copy of the same file.
const NSIS = {
  version: "3.13",
  sha256: "ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8",
  urls: [
    "https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip",
    "https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip",
  ],
};
const KINDS = { win32: ["nsis", "portable"], linux: ["deb", "rpm"], darwin: ["dmg"] };

const args = process.argv.slice(2);
const targetAt = args.indexOf("--target");
const target = targetAt < 0 ? undefined : args[targetAt + 1];
const named = args.filter((a, i) => !a.startsWith("--") && (targetAt < 0 || i !== targetAt + 1));
const mine = KINDS[process.platform] ?? [];
const kinds = named.length ? named : mine;
for (const k of kinds) if (!mine.includes(k)) fail(`${k}: not made on ${process.platform} (${mine.join(", ")})`);

function fail(message) {
  console.error(`package: ${message}`);
  process.exit(1);
}
const run = (cmd, a, opts = {}) => execFileSync(cmd, a, { cwd: ROOT, stdio: "inherit", ...opts });
const output = (cmd, a, opts = {}) => execFileSync(cmd, a, { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 28, ...opts });
const system = (exe) => path.join(process.env.SystemRoot ?? "C:\\Windows", "System32", exe);

const meta = JSON.parse(output("cargo", ["metadata", "--format-version", "1", "--no-deps", "--locked"]));
const version = meta.packages.find((p) => p.name === "mcs").version;
const built = path.join(meta.target_directory, ...(target ? [target] : []), "dist", process.platform === "win32" ? "mcs.exe" : "mcs");
const OUT = path.join(meta.target_directory, ...(target ? [target] : []), "package");

// ---------------------------------------------------------------- build
if (!args.includes("--no-build")) {
  if (process.platform === "win32") run(process.execPath, ["scripts/fetch-sitl.mjs"]);
  run(process.execPath, ["scripts/build-tools.mjs", ...(target ? ["--target", target] : [])]);
  let page = process.env.MCS_WEB_PAGE;
  if (!page) {
    run(process.execPath, ["scripts/build-web.mjs", "remote"]);
    page = path.join(meta.target_directory, "web", "remote-gz");
  }
  // The commit the About dialog shows.
  let commit = process.env.MCS_COMMIT;
  try {
    commit ??= output("git", ["rev-parse", "HEAD"]).trim();
  } catch {
    // not a git checkout: "commit unknown"
  }
  run("cargo", ["build", "--profile", "dist", "--locked", "--bin", "mcs", ...(target ? ["--target", target] : [])], {
    env: { ...process.env, MCS_WEB_PAGE: page, ...(commit && { MCS_COMMIT: commit }) },
  });
}
if (!fs.existsSync(built)) fail(`${built} isn't built`);

// ---------------------------------------------------------------- what every package holds
/** An empty folder at `dir`. */
function fresh(dir) {
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
  return dir;
}
function copy(from, to) {
  fs.mkdirSync(path.dirname(to), { recursive: true });
  fs.cpSync(from, to, { recursive: true });
}
/** The license texts, which must ship with every copy, and the command-line tools. */
function common(dir) {
  copy(path.join(ROOT, "LICENSE"), path.join(dir, "LICENSE.txt"));
  copy(path.join(ROOT, "THIRD-PARTY-NOTICES.txt"), path.join(dir, "THIRD-PARTY-NOTICES.txt"));
  copy(TOOLS, path.join(dir, "bin"));
  fs.rmSync(path.join(dir, "bin", "README.md"), { force: true }); // for the repository only
}
const files = (dir) =>
  fs
    .readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => path.relative(dir, path.join(e.parentPath, e.name)))
    .sort();
const done = (file) => console.log(`package: ${file} (${(fs.statSync(file).size / 1e6).toFixed(1)} MB)`);

// ---------------------------------------------------------------- Windows
function stageWindows(dir) {
  fresh(dir);
  copy(built, path.join(dir, "mcs.exe"));
  common(dir);
  copy(SITL, path.join(dir, "sitl"));
  fs.rmSync(path.join(dir, "sitl", "README.md"), { force: true });
  for (const f of ["ArduPlane.exe", "ArduCopter.exe", "ArduRover.exe", "NOTICE.txt", "VERSION.txt", "licenses/GPL-3.0.txt"])
    if (!fs.existsSync(path.join(dir, "sitl", f))) fail(`sitl/${f} is missing: node scripts/fetch-sitl.mjs`);
  return dir;
}

/** makensis: MCS_MAKENSIS, else NSIS's zip, unpacked once into the target folder. */
async function makensis() {
  if (process.env.MCS_MAKENSIS) return process.env.MCS_MAKENSIS;
  const dir = path.join(meta.target_directory, "tools");
  const exe = path.join(dir, `nsis-${NSIS.version}`, "makensis.exe");
  if (fs.existsSync(exe)) return exe;
  const problems = [];
  for (const url of NSIS.urls) {
    try {
      const res = await fetch(url);
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const bytes = Buffer.from(await res.arrayBuffer());
      const sha256 = crypto.createHash("sha256").update(bytes).digest("hex");
      if (sha256 !== NSIS.sha256) throw new Error(`its SHA-256 is ${sha256}`);
      fs.mkdirSync(dir, { recursive: true });
      const zip = path.join(dir, "nsis.zip");
      fs.writeFileSync(zip, bytes);
      run(system("tar.exe"), ["-xf", zip, "-C", dir]);
      return exe;
    } catch (e) {
      problems.push(`${url}: ${e.message}`);
    }
  }
  return fail(`NSIS could not be downloaded\n  ${problems.join("\n  ")}`);
}

async function nsis() {
  const stage = stageWindows(path.join(OUT, "stage"));
  // What the uninstaller deletes: these files, then their folders if nothing else is in them.
  const list = files(stage);
  const folders = [...new Set(list.flatMap((f) => parents(f)))].sort((a, b) => b.length - a.length);
  const uninstall = path.join(OUT, "uninstall-files.nsh");
  // UTF-8 with a BOM, as NSIS wants it.
  const lines = [...list.map((f) => `Delete "$INSTDIR\\${f}"`), ...folders.map((f) => `RMDir "$INSTDIR\\${f}"`)];
  fs.writeFileSync(uninstall, `\ufeff${lines.join("\r\n")}\r\n`);
  const out = path.join(fresh(path.join(OUT, "nsis")), `MCS_${version}_x64-setup.exe`);
  run(await makensis(), [
    "/V3",
    "/WX",
    `/DVERSION=${version}`,
    `/DVERSION4=${version.split("-")[0]}.0`,
    `/DSTAGE=${stage}`,
    `/DFILES=${uninstall}`,
    `/DOUTFILE=${out}`,
    path.join(PACKAGING, "windows", "installer.nsi"),
  ]);
  fs.rmSync(stage, { recursive: true });
  done(out);
}
function parents(file) {
  const dir = path.dirname(file);
  return dir === "." ? [] : [dir, ...parents(dir)];
}

function portable() {
  const name = `MCS_${version}_x64-portable`;
  const dir = fresh(path.join(OUT, "portable"));
  const stage = stageWindows(path.join(dir, name));
  // The portable build starts offline (RFC #148), which the user may change; an administrator may
  // edit the file to set or lock more (mcs-net's policy.rs).
  fs.writeFileSync(path.join(stage, "mcs-policy.json"), '{ "network": { "value": "off", "locked": false } }\n');
  run(system("tar.exe"), ["-a", "-cf", `${name}.zip`, name], { cwd: dir });
  fs.rmSync(stage, { recursive: true });
  done(path.join(dir, `${name}.zip`));
}

// ---------------------------------------------------------------- Linux
/** The tree both packages install; Cargo.toml lists it under packaging/stage/. */
function stageLinux() {
  const stage = fresh(path.join(PACKAGING, "stage"));
  copy(built, path.join(stage, "usr/lib/MCS/mcs"));
  copy(path.join(PACKAGING, "linux/mcs-gcs"), path.join(stage, "usr/bin/mcs-gcs"));
  common(path.join(stage, "usr/lib/MCS"));
  copy(path.join(PACKAGING, "linux/MCS.desktop"), path.join(stage, "usr/share/applications/MCS.desktop"));
  for (const [size, icon] of Object.entries({ "32x32": "32x32", "128x128": "128x128", "256x256@2": "128x128@2x" }))
    copy(path.join(PACKAGING, "icons", `${icon}.png`), path.join(stage, `usr/share/icons/hicolor/${size}/apps/mcs.png`));
}
/** Both write a prerelease with "~", which sorts it before its release: 0.10.1~rc.1 (an .rpm can't
 *  have "-" at all). set-version.mjs allows no other character they don't. */
const linuxVersion = version.replaceAll("-", "~");
function deb() {
  stageLinux();
  const out = path.join(fresh(path.join(OUT, "deb")), `MCS_${version}_amd64.deb`);
  run("cargo", ["deb", "--no-build", "--no-strip", "--deb-version", linuxVersion, ...(target ? ["--target", target] : []), "--output", out]);
  done(out);
}
function rpm() {
  stageLinux();
  const out = path.join(fresh(path.join(OUT, "rpm")), `MCS-${version}-1.x86_64.rpm`);
  run("cargo", ["generate-rpm", "--auto-req", "disabled", "--set-metadata", `version = "${linuxVersion}"`, ...(target ? ["--target", target] : []), "--output", out]);
  done(out);
}

// ---------------------------------------------------------------- macOS
function dmg() {
  const arch = (target ?? process.arch).startsWith("x") ? "x64" : "aarch64";
  const dir = fresh(path.join(OUT, "dmg"));
  const stage = fresh(path.join(OUT, "stage"));
  const app = path.join(stage, "MCS.app");
  const contents = path.join(app, "Contents");
  copy(built, path.join(contents, "MacOS/mcs"));
  common(path.join(contents, "Resources"));
  copy(path.join(PACKAGING, "icons/icon.icns"), path.join(contents, "Resources/icon.icns"));
  const plist = fs.readFileSync(path.join(PACKAGING, "macos/Info.plist"), "utf8");
  fs.writeFileSync(path.join(contents, "Info.plist"), plist.replaceAll("@VERSION@", version));
  // Signed ad hoc only, not with an Apple Developer ID nor notarized (RELEASING.md). Inside first.
  for (const f of fs.readdirSync(TOOLS).filter((f) => !f.endsWith(".md"))) run("codesign", ["--force", "--sign", "-", path.join(contents, "Resources/bin", f)]);
  run("codesign", ["--force", "--sign", "-", app]);
  run("codesign", ["--verify", "--strict", app]);
  fs.symlinkSync("/Applications", path.join(stage, "Applications"));
  const out = path.join(dir, `MCS_${version}_${arch}.dmg`);
  run("hdiutil", ["create", "-volname", "MCS", "-srcfolder", stage, "-ov", "-format", "UDZO", out]);
  fs.rmSync(stage, { recursive: true });
  done(out);
}

const make = { nsis, portable, deb, rpm, dmg };
for (const kind of kinds) await make[kind]();
