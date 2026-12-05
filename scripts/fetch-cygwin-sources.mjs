// Fetch the Cygwin source packages for the runtime DLLs that ship with the SITL simulators
// (src-tauri/sitl-bundle/, from scripts/fetch-sitl.mjs), to attach to the GitHub Release beside
// the installer (RELEASING.md). They are NOT put in the installer.
//
// The DLLs carry no reliable package version, so each one is matched by content: the Cygwin
// binary packages on a mirror are downloaded and the DLL inside compared with the bundled one
// byte for byte, once Cygwin's rebase is undone (`unrebased`); the matching version's source
// package is then downloaded and checked against the mirror's SHA-512.
//
//   node scripts/fetch-cygwin-sources.mjs [--mirror https://…/cygwin]
//
// Writes the source packages to src-tauri/target/release/bundle/third-party-source/ and records
// them in src-tauri/sitl-bundle/cygwin-sources.json, which fetch-sitl.mjs reads to name them in
// sitl\NOTICE.txt. Needs Windows' own tar.exe (bsdtar: reads .tar.xz and .tar.zst).
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const BUNDLE = path.join(ROOT, "src-tauri", "sitl-bundle");
const OUT = path.join(ROOT, "src-tauri", "target", "release", "bundle", "third-party-source");
const MIRRORS = [
  "https://cygwin.mirror.constant.com",
  "https://mirrors.kernel.org/sourceware/cygwin",
  "https://mirror.clarkson.edu/cygwin",
];
// Bundled DLL → the Cygwin binary package that installs it (as usr/bin/<dll>).
const PACKAGES = {
  "cygwin1.dll": "cygwin",
  "cyggcc_s-seh-1.dll": "libgcc1",
  "cygstdc++-6.dll": "libstdc++6",
  "cygiconv-2.dll": "libiconv2",
  "cygintl-8.dll": "libintl8",
};
const TAR = path.join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");

const sha = (alg, bytes) => crypto.createHash(alg).update(bytes).digest("hex");

/**
 * A PE32+ DLL with Cygwin's `rebase` undone: an installed Cygwin rebases its DLLs (new ImageBase,
 * every absolute pointer moved by the same amount, new checksum), so the copy ArduPilot ships
 * differs from the package's only by that. Returns a copy with each DIR64 relocation made
 * relative to the image base and the ImageBase and CheckSum fields zeroed.
 */
function unrebased(buf) {
  const b = Buffer.from(buf);
  const pe = b.readUInt32LE(0x3c);
  const opt = pe + 24;
  if (b.readUInt32LE(pe) !== 0x4550 || b.readUInt16LE(opt) !== 0x20b) return b; // not PE32+
  const base = b.readBigUInt64LE(opt + 24);
  const sections = [];
  const nSections = b.readUInt16LE(pe + 6);
  const secTable = opt + b.readUInt16LE(pe + 20);
  for (let i = 0; i < nSections; i++) {
    const s = secTable + i * 40;
    sections.push({ va: b.readUInt32LE(s + 12), size: Math.max(b.readUInt32LE(s + 8), b.readUInt32LE(s + 16)), raw: b.readUInt32LE(s + 20) });
  }
  const offset = (rva) => {
    const s = sections.find((s) => rva >= s.va && rva < s.va + s.size);
    return s ? rva - s.va + s.raw : -1;
  };
  const relocRva = b.readUInt32LE(opt + 112 + 5 * 8);
  const relocSize = b.readUInt32LE(opt + 112 + 5 * 8 + 4);
  let p = offset(relocRva);
  const end = p + relocSize;
  while (p >= 0 && p + 8 <= end) {
    const page = b.readUInt32LE(p);
    const blockSize = b.readUInt32LE(p + 4);
    if (blockSize < 8) break;
    for (let e = p + 8; e + 2 <= p + blockSize; e += 2) {
      const entry = b.readUInt16LE(e);
      if (entry >> 12 !== 10) continue; // IMAGE_REL_BASED_DIR64
      const at = offset(page + (entry & 0xfff));
      if (at >= 0 && at + 8 <= b.length) b.writeBigUInt64LE(BigInt.asUintN(64, b.readBigUInt64LE(at) - base), at);
    }
    p += blockSize;
  }
  b.writeBigUInt64LE(0n, opt + 24);
  b.writeUInt32LE(0, opt + 64);
  return b;
}

async function get(url) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

async function setupIni() {
  const i = process.argv.indexOf("--mirror");
  for (const m of i > 0 ? [process.argv[i + 1]] : MIRRORS) {
    try {
      return { mirror: m.replace(/\/$/, ""), text: (await get(`${m}/x86_64/setup.ini`)).toString("utf8") };
    } catch (e) {
      console.warn(`Cygwin mirror ${m}: ${e.message}`);
    }
  }
  throw new Error("no Cygwin mirror reachable (try --mirror <url>, list at https://cygwin.com/mirrors.html)");
}

/** setup.ini → { package: [{ version, install: {path, sha512}, source: {path, sha512} }] }. */
function parse(text) {
  const pkgs = {};
  let list = null;
  for (const line of text.split(/\r?\n/)) {
    if (line.startsWith("@ ")) {
      list = pkgs[line.slice(2).trim()] = [];
    } else if (list && line.startsWith("version: ")) {
      list.push({ version: line.slice(9).trim() });
    } else if (list?.length && /^(install|source): /.test(line)) {
      const [key, rest] = line.split(": ");
      const [p, , sum] = rest.trim().split(/\s+/);
      list[list.length - 1][key] = { path: p, sha512: sum };
    }
  }
  return pkgs;
}

/** Version strings found in a DLL, to try the likely package versions first. */
function hints(dll, bytes) {
  const text = bytes.toString("latin1");
  const count = (re) => {
    const n = {};
    for (const m of text.matchAll(re)) n[m[1]] = (n[m[1]] ?? 0) + 1;
    return Object.entries(n).sort((a, b) => b[1] - a[1]).map(([v]) => v);
  };
  if (dll === "cygwin1.dll") return count(/cygwin-(\d+\.\d+\.\d+-\d+)\//g);
  if (dll === "cygintl-8.dll") return count(/gettext-(\d+\.\d+(?:\.\d+)?)/g);
  return count(/GCC: \(GNU\) (\d+\.\d+\.\d+)/g);
}

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "mcs-cygwin-src-"));
try {
  if (!fs.existsSync(TAR)) throw new Error(`${TAR} not found (Windows 10 1803 or later has it)`);
  const { mirror, text } = await setupIni();
  const pkgs = parse(text);
  const sources = new Map(); // source path → entry for cygwin-sources.json

  for (const [dll, pkg] of Object.entries(PACKAGES)) {
    const file = path.join(BUNDLE, dll);
    if (!fs.existsSync(file)) throw new Error(`${file} missing: run node scripts/fetch-sitl.mjs first`);
    const bytes = fs.readFileSync(file);
    const want = sha("sha256", bytes);
    const wantCode = sha("sha256", unrebased(bytes));
    const h = hints(dll, bytes);
    const rank = (v) => {
      const i = h.findIndex((x) => v.version === x || v.version.startsWith(x + "-"));
      return i < 0 ? h.length : i;
    };
    const candidates = (pkgs[pkg] ?? []).filter((v) => v.install && v.source).sort((a, b) => rank(a) - rank(b));
    let match = null;
    for (const v of candidates) {
      process.stdout.write(`${dll}: ${pkg} ${v.version} … `);
      const archive = path.join(tmp, path.basename(v.install.path));
      const data = await get(`${mirror}/${v.install.path}`);
      if (sha("sha512", data) !== v.install.sha512) throw new Error(`${v.install.path}: SHA-512 differs from setup.ini`);
      fs.writeFileSync(archive, data);
      const r = spawnSync(TAR, ["-xOf", archive, `usr/bin/${dll}`], { maxBuffer: 64 << 20 });
      const same = r.status === 0 && sha("sha256", unrebased(r.stdout)) === wantCode;
      console.log(same ? "same DLL" : "different");
      if (same) {
        match = v;
        break;
      }
    }
    if (!match) {
      throw new Error(
        `${dll}: no ${pkg} version on ${mirror} has this exact DLL. The mirror may have dropped it: ` +
          "find the source package in the Cygwin Time Machine (http://www.crouchingtiger.com/cygwin-time-machine/).",
      );
    }
    const s = sources.get(match.source.path) ?? { file: path.basename(match.source.path), ...match.source, packages: [], dlls: [] };
    s.packages.push(`${pkg} ${match.version}`);
    s.dlls.push({ name: dll, sha256: want });
    sources.set(match.source.path, s);
  }

  fs.mkdirSync(OUT, { recursive: true });
  for (const s of sources.values()) {
    const dest = path.join(OUT, s.file);
    if (fs.existsSync(dest) && sha("sha512", fs.readFileSync(dest)) === s.sha512) {
      console.log(`${s.file}: already there`);
      continue;
    }
    process.stdout.write(`${s.file} … `);
    const data = await get(`${mirror}/${s.path}`);
    if (sha("sha512", data) !== s.sha512) throw new Error(`${s.path}: SHA-512 differs from setup.ini`);
    fs.writeFileSync(dest, data);
    console.log(`${(data.length / 1048576).toFixed(1)} MB`);
  }
  const list = [...sources.values()].map(({ file, sha512, packages, dlls }) => ({ file, sha512, packages, dlls }));
  fs.writeFileSync(path.join(BUNDLE, "cygwin-sources.json"), JSON.stringify(list, null, 2) + "\n");
  console.log(`\nAttach these to the GitHub Release (not the installer):\n  ${list.map((s) => path.join(OUT, s.file)).join("\n  ")}`);
  console.log("Then run a build (npm run tauri build) so sitl\\NOTICE.txt names them.");
} finally {
  fs.rmSync(tmp, { recursive: true, force: true });
}
