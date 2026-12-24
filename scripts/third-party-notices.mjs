// Writes THIRD-PARTY-NOTICES.txt: every third-party package compiled into MCS (Rust crates built
// for Windows, Linux or macOS, one file for all; npm production dependencies) with its license, and
// the license files each package ships, copied verbatim (identical texts printed once, under every package that uses them).
// Nothing here is written from memory: a package without a license file is listed as such.
//
//   node scripts/third-party-notices.mjs          (re-run after changing dependencies)
//   node scripts/third-party-notices.mjs --check  (fails if the file is out of date)
import { execFileSync, execSync } from "node:child_process";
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
  "mcs-web",
  "mcs-convert",
  "mcs-serve",
  "mcs-vehicle",
  "mcs-map",
  "mcs-logic",
  "mcs-plugin",
  "mcs-dataflash",
  "mcs-ulog",
  "mcs-joystick",
  "mcs-rtk",
  "mcs-video",
  "mcs-firmware",
  "mcs-flash",
]);

const opts = (cwd) => ({ cwd, encoding: "utf8", maxBuffer: 1 << 28 });
// npm is a .cmd on Windows: run it through the shell (fixed arguments only).
const run = (cmd, args, cwd) => (cmd === "npm" ? execSync(`npm ${args.join(" ")}`, opts(cwd)) : execFileSync(cmd, args, opts(cwd)));

function licenseFiles(dir) {
  let names = [];
  try {
    names = fs.readdirSync(dir).filter((n) => LICENSE_FILE.test(n) && fs.statSync(path.join(dir, n)).isFile());
  } catch {}
  return names.sort().map((n) => ({ name: n, text: fs.readFileSync(path.join(dir, n), "utf8").replace(/\r\n/g, "\n").trimEnd() }));
}

// Rust: the crates `cargo tree` builds for the released targets (normal dependencies only): the
// Windows, Linux and macOS (universal: both architectures) builds of .github/workflows/build.yml.
const TARGETS = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-apple-darwin"];
const cargoDir = ROOT;
const meta = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--locked"], cargoDir));
const built = new Set(
  TARGETS.flatMap((t) => run("cargo", ["tree", "--locked", "-e", "normal", "--target", t, "--prefix", "none", "--workspace"], cargoDir).split("\n"))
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
  }));

// npm: production dependencies (what the UI bundle is built from).
const npmTree = JSON.parse(run("npm", ["ls", "--omit=dev", "--all", "--json", "--long"], ROOT));
const npmPkgs = new Map();
(function walk(deps) {
  for (const d of Object.values(deps ?? {})) {
    if (!d.path || !d.version) continue;
    const key = `${d.name}@${d.version}`;
    if (!npmPkgs.has(key) && !OWN.has(d.name)) {
      const pj = JSON.parse(fs.readFileSync(path.join(d.path, "package.json"), "utf8"));
      const lic = typeof pj.license === "string" ? pj.license : (pj.license?.type ?? "not stated");
      const repo = typeof pj.repository === "string" ? pj.repository : (pj.repository?.url ?? pj.homepage ?? "");
      npmPkgs.set(key, { eco: "npm package", name: d.name, version: d.version, license: lic, url: repo, files: licenseFiles(d.path) });
    }
    walk(d.dependencies);
  }
})(npmTree.dependencies);

// Packages published without a license file: the texts in licenses/third-party/, each taken from
// the exact source its sources.json names, used only for the versions listed there.
const EXTRA = path.join(ROOT, "licenses", "third-party");
const extra = JSON.parse(fs.readFileSync(path.join(EXTRA, "sources.json"), "utf8")).folders;
for (const p of [...rust, ...npmPkgs.values()]) {
  if (p.files.length) continue;
  const hit = Object.entries(extra).find(([, f]) => f.packages[p.name] === p.version);
  if (!hit) continue;
  p.files = licenseFiles(path.join(EXTRA, hit[0]));
  p.from = hit[1].from;
}

// Data files compiled into MCS from other projects: each folder's SOURCE.txt names the source
// (a commit URL) and the license; its license file is copied verbatim like a package's.
const VENDORED = [{ name: "dronecan/DSDL", dir: path.join(cargoDir, "crates", "mcs-vehicle", "dsdl") }];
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

const all = [...rust, ...npmPkgs.values(), ...vendored].sort(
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
  "It lists the packages of both the Windows and the Linux build; each build",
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
    `${all.length} packages (${rust.length} Rust, ${npmPkgs.size} npm, ${vendored.length} vendored), ${texts.size} distinct license texts, ${missing.length} without a license file`,
  );
}
for (const p of missing) console.log(`  no license file: ${p.name} ${p.version} (${p.license})`);
