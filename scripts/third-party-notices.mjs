// Writes THIRD-PARTY-NOTICES.txt: every third-party package compiled into MCS (Rust crates built
// for Windows, Linux or macOS, one file for all) with its license, and
// the license files each package ships, copied verbatim (identical texts printed once, under every package that uses them).
// Nothing here is written from memory: a package without a license file is listed as such.
//
//   node scripts/third-party-notices.mjs          (re-run after changing dependencies)
//   node scripts/third-party-notices.mjs --check  (fails if the file is out of date)
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const OUT = path.join(ROOT, "THIRD-PARTY-NOTICES.txt");
const LICENSE_FILE = /^(licen[cs]e|copying|notice|unlicense|copyright)([-._].*)?$/i;
const OWN = new Set([
  "mcs",
  "mcs-util",
  "mcs-net",
  "mcs-mission",
  "mcs-convert",
  "mcs-serve",
  "mcs-vehicle",
  "mcs-map",
  "mcs-logic",
  "mcs-plugin",
  "mcs-dataflash",
  "mcs-ulog",
  "mcs-joystick",
  "mcs-relay",
  "mcs-rtk",
  "mcs-video",
  "mcs-firmware",
  "mcs-flash",
  "mcs-mcp",
  "mcs-web-std",
]);

const opts = (cwd) => ({ cwd, encoding: "utf8", maxBuffer: 1 << 28 });
const run = (cmd, args, cwd) => execFileSync(cmd, args, opts(cwd));

function licenseFiles(dir) {
  let names = [];
  try {
    names = fs.readdirSync(dir).filter((n) => LICENSE_FILE.test(n) && fs.statSync(path.join(dir, n)).isFile());
  } catch {}
  return names.sort().map((n) => ({ name: n, text: fs.readFileSync(path.join(dir, n), "utf8").replace(/\r\n/g, "\n").trimEnd() }));
}

// License files a crate keeps in a folder of its own: the fonts egui comes with, each under another
// license than egui.
const NESTED = { epaint_default_fonts: "fonts" };
const nested = (name, dir) =>
  !NESTED[name]
    ? []
    : fs
        .readdirSync(path.join(dir, NESTED[name]))
        .filter((n) => n.endsWith(".txt"))
        .sort()
        .map((n) => ({ name: `${NESTED[name]}/${n}`, text: fs.readFileSync(path.join(dir, NESTED[name], n), "utf8").replace(/\r\n/g, "\n").trimEnd() }));

// Rust: the crates `cargo tree` builds for the released targets (normal dependencies only): the
// Windows, Linux and macOS (universal: both architectures) builds of .github/workflows/build.yml, and
// the app for the browser (scripts/build-web.mjs).
const TARGETS = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-apple-darwin", "wasm32-unknown-unknown"];
const cargoDir = ROOT;
const meta = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--locked"], cargoDir));
// Tools for developing MCS: nobody is given them.
const DEV = meta.packages.filter((p) => path.relative(ROOT, p.manifest_path).replaceAll("\\", "/").startsWith("crates/dev/")).map((p) => p.name);
const built = new Set(
  TARGETS.flatMap((t) => run("cargo", ["tree", "--locked", "-e", "normal", "--target", t, "--prefix", "none", ...(t.startsWith("wasm32") ? ["-p", "mcs"] : ["--workspace", ...DEV.flatMap((d) => ["--exclude", d])])], cargoDir).split("\n"))
    .map((l) =>
      l
        .replace(/ \(\*\)$/, "")
        .replace(/ \(.*\)$/, "")
        .trim(),
    )
    .filter(Boolean),
);
const rust = meta.packages
  .filter((p) => built.has(`${p.name} v${p.version}`) && !OWN.has(p.name))
  .map((p) => ({
    eco: "Rust crate",
    name: p.name,
    version: p.version,
    license: p.license ?? (p.license_file ? `see ${p.license_file}` : "not stated"),
    url: p.repository ?? "",
    files: licenseFiles(path.dirname(p.manifest_path)),
    nested: nested(p.name, path.dirname(p.manifest_path)),
  }));

// Packages published without a license file: the texts in licenses/third-party/, each taken from
// the exact source its sources.json names, used only for the versions listed there.
const EXTRA = path.join(ROOT, "licenses", "third-party");
const extra = JSON.parse(fs.readFileSync(path.join(EXTRA, "sources.json"), "utf8")).folders;
// A package used in two versions has a folder for each.
const used = new Set();
for (const p of rust) {
  const hit = Object.entries(extra).find(([, f]) => f.packages[p.name] === p.version);
  if (hit && !p.files.length) {
    p.files = licenseFiles(path.join(EXTRA, hit[0]));
    p.from = hit[1].from;
    used.add(`${p.name} ${p.version}`);
  }
  p.files.push(...p.nested);
}
const unused = Object.entries(extra).flatMap(([folder, f]) =>
  Object.entries(f.packages)
    .filter(([name, version]) => !used.has(`${name} ${version}`))
    .map(([name, version]) => `${name} ${version} (${folder})`),
);

// Data files compiled into MCS from other projects: each folder's SOURCE.txt names the source
// (a commit URL) and the license; its license file is copied verbatim like a package's.
const VENDORED = [
  { name: "dronecan/DSDL", dir: path.join(cargoDir, "crates", "mcs-dronecan", "dsdl") },
  { name: "HYG star database", dir: path.join(cargoDir, "crates", "ui", "mcs-render", "stars") },
];
const vendored = VENDORED.map(({ name, dir }) => {
  const source = fs.readFileSync(path.join(dir, "SOURCE.txt"), "utf8");
  const url = source.match(/^Source: (\S+)/m)?.[1] ?? "";
  return {
    eco: "vendored data",
    name,
    version: url.match(/[0-9a-f]{40}/)?.[0].slice(0, 12) ?? "unknown",
    license: source.match(/^License: (\w[\w.-]*)/m)?.[1] ?? "not stated",
    url,
    files: licenseFiles(dir),
  };
});

const all = [...rust, ...vendored].sort(
  (a, b) => a.eco.localeCompare(b.eco) || a.name.localeCompare(b.name) || a.version.localeCompare(b.version),
);

// Identical license texts are printed once.
const texts = new Map();
for (const p of all) for (const f of p.files) if (!texts.has(f.text)) texts.set(f.text, texts.size + 1);

const rule = "=".repeat(78);
const out = [
  "THIRD-PARTY NOTICES",
  "",
  "MCS is licensed under the GNU General Public License v3.0 or later (see LICENSE).",
  "It is built with the third-party packages listed below, each under its own license.",
  "Each package's license files are reproduced verbatim in the second part, as",
  "[T<n>] (a text shared by several packages is printed once).",
  "It lists the packages of the Windows, Linux and macOS builds; each build",
  "contains the ones its platform uses. Every package ships this file and LICENSE",
  "with the program.",
  "The ArduPilot SITL simulators shipped with the Windows installer have their own",
  "notice: sitl\\NOTICE.txt in the installed program (written by scripts/fetch-sitl.mjs).",
  "",
  "Generated by scripts/third-party-notices.mjs; do not edit by hand.",
  "",
  rule,
  "PACKAGES",
  rule,
  "",
];
for (const p of all) {
  const refs = p.files.map((f) => `${f.name} [T${texts.get(f.text)}]`);
  out.push(`${p.name} ${p.version} (${p.eco})`, `  License: ${p.license}`);
  if (p.url) out.push(`  Source: ${p.url}`);
  out.push(refs.length ? `  License files: ${refs.join(", ")}` : "  License files: none in the package");
  if (p.from) out.push(`  (not in the published package; text from ${p.from})`);
  out.push("");
}
out.push(rule, "LICENSE TEXTS", rule, "");
for (const [text, n] of texts) out.push(`----- [T${n}] -----`, "", text, "");
// LF, and compared ignoring CRLF, so a Windows checkout (autocrlf) and a Linux one both pass.
const result = out.join("\n");

const missing = all.filter((p) => !p.files.length);
if (process.argv.includes("--check")) {
  const now = fs.existsSync(OUT) ? fs.readFileSync(OUT, "utf8").replace(/\r\n/g, "\n") : "";
  if (now !== result) {
    console.error("THIRD-PARTY-NOTICES.txt is out of date: run node scripts/third-party-notices.mjs");
    process.exit(1);
  }
  console.log("THIRD-PARTY-NOTICES.txt is up to date");
} else {
  fs.writeFileSync(OUT, result);
  console.log(
    `${all.length} packages (${rust.length} Rust, ${vendored.length} vendored), ${texts.size} distinct license texts, ${missing.length} without a license file`,
  );
}
for (const u of unused) console.log(`  not used any more, remove it from licenses/third-party/sources.json: ${u}`);
for (const p of missing) console.log(`  no license file: ${p.name} ${p.version} (${p.license})`);
