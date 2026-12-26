// Builds MCS for the browser: the web planner, the web demo and the page MCS itself serves (SETTINGS >
// GCS Relay, "Web browser"), one program with three pages (packaging/web/index.html), each a folder
// of files:
//
//   node scripts/build-web.mjs [planner] [demo] [remote] [--dev] [--names] [--no-build] [--zip]
//
// None named: the planner and the demo, which any web server can serve. `remote` is only for MCS to
// serve: also compressed (brotli), in <target folder>/web/remote-br/, for MCS_WEB_PAGE (build.rs).
//
// They go to <target folder>/web/<name>/; `--zip`: the planner and the demo also as <target folder>/package/web/
// mcs-web-<planner | demo>-<version>.zip. `--dev`: quick to build, slow and large. Needs the Rust
// target wasm32-unknown-unknown and `wasm-bindgen` in the version of Cargo.lock (WASM_BINDGEN: its path):
//
//   cargo install --locked "wasm-bindgen-cli@$(node scripts/wasm-bindgen-version.mjs)"
//
// `--names`: also the same program with its functions' names, <target folder>/web/named/mcs_bg.wasm, for
// `mcs-size` (crates/dev/mcs-size). The pages stay as shipped, without them.
//
// To see one: MCS_SERVE_DIR=target/web/planner MCS_SERVE_ADDR=127.0.0.1:8080 cargo run -p mcs-serve
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { wasmBindgenVersion } from "./wasm-bindgen-version.mjs";

const ROOT = path.resolve(import.meta.dirname, "..");
const APPS = {
  planner: { title: "MCS web planner", description: "Plan ArduPilot and PX4 missions in the browser" },
  demo: { title: "MCS web demo", description: "The MCS ground station in the browser, with a simulated plane" },
  remote: { title: "MCS", description: "The vehicle of MCS on a PC" },
};

const args = process.argv.slice(2);
const has = (flag) => args.includes(flag);
const named = args.filter((a) => !a.startsWith("--"));
for (const a of named) if (!APPS[a]) fail(`${a}: not one of ${Object.keys(APPS).join(", ")}`);
const apps = named.length ? named : ["planner", "demo"];

function fail(message) {
  console.error(`build-web: ${message}`);
  process.exit(1);
}
const run = (cmd, a, opts = {}) => execFileSync(cmd, a, { cwd: ROOT, stdio: "inherit", ...opts });
const output = (cmd, a) => execFileSync(cmd, a, { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 28 });

const meta = JSON.parse(output("cargo", ["metadata", "--format-version", "1", "--no-deps", "--locked"]));
const version = meta.packages.find((p) => p.name === "mcs").version;
const wanted = wasmBindgenVersion(path.join(ROOT, "Cargo.lock"));
const bindgen = process.env.WASM_BINDGEN ?? "wasm-bindgen";
let found = "";
try {
  found = output(bindgen, ["--version"]).trim().split(" ").pop();
} catch {
  // not installed
}
if (found !== wanted) fail(`needs wasm-bindgen ${wanted}${found && `, not ${found}`}: cargo install --locked wasm-bindgen-cli@${wanted}`);

if (!has("--no-build")) {
  let commit = process.env.MCS_COMMIT;
  try {
    commit ??= output("git", ["rev-parse", "HEAD"]).trim();
  } catch {
    // not a git checkout: "commit unknown"
  }
  run("cargo", ["build", "-p", "mcs", "--bin", "mcs", "--locked", "--target", "wasm32-unknown-unknown", ...(has("--dev") ? [] : ["--profile", "dist"])], {
    // MCS_WEB_PAGE is for the program that serves the page: the page itself holds none.
    // With debug info the program is 1 GB, and wasm-bindgen takes 16 GB of memory for it.
    env: { ...process.env, MCS_WEB_PAGE: "", ...(commit && { MCS_COMMIT: commit }), ...(has("--dev") && { CARGO_PROFILE_DEV_DEBUG: "0" }), ...(has("--names") && { CARGO_PROFILE_DIST_STRIP: "debuginfo" }) },
  });
}
const built = path.join(meta.target_directory, "wasm32-unknown-unknown", has("--dev") ? "debug" : "dist", "mcs.wasm");
if (!fs.existsSync(built)) fail(`${built} isn't built`);

const WEB = path.join(meta.target_directory, "web");
const bound = path.join(WEB, "bound");
fs.rmSync(bound, { recursive: true, force: true });
const bind = (dir, ...more) => run(bindgen, [built, "--target", "web", "--no-typescript", "--out-dir", dir, "--out-name", "mcs", ...(has("--dev") ? [] : ["--remove-producers-section"]), ...more]);
if (has("--names")) bind(path.join(WEB, "named"), "--no-demangle");
bind(bound, ...(has("--names") ? ["--remove-name-section"] : []));

// Named by their content: a browser never puts a new script with an old program from its cache.
const wasmBytes = fs.readFileSync(path.join(bound, "mcs_bg.wasm"));
const hash = (b) => crypto.createHash("sha256").update(b).digest("hex").slice(0, 12);
const wasm = `mcs-${hash(wasmBytes)}.wasm`;
const js = fs.readFileSync(path.join(bound, "mcs.js"), "utf8").replaceAll("mcs_bg.wasm", wasm);
const script = `mcs-${hash(js)}.js`;

for (const app of apps) {
  const out = path.join(WEB, app);
  fs.rmSync(out, { recursive: true, force: true });
  fs.mkdirSync(out, { recursive: true });
  const fill = { app, ...APPS[app], script, wasm, bytes: String(wasmBytes.length) };
  const page = fs.readFileSync(path.join(ROOT, "packaging/web/index.html"), "utf8");
  fs.writeFileSync(path.join(out, "index.html"), page.replace(/\{\{(\w+)\}\}/g, (_, k) => fill[k] ?? fail(`index.html: {{${k}}}?`)));
  fs.writeFileSync(path.join(out, script), js);
  fs.writeFileSync(path.join(out, wasm), wasmBytes);
  fs.copyFileSync(path.join(ROOT, "packaging/icons/128x128.png"), path.join(out, "icon.png"));
  for (const f of ["LICENSE", "THIRD-PARTY-NOTICES.txt"]) fs.copyFileSync(path.join(ROOT, f), path.join(out, f));
  if (app === "remote") {
    const br = `${out}-br`;
    fs.rmSync(br, { recursive: true, force: true });
    fs.mkdirSync(br);
    const { BROTLI_PARAM_QUALITY: QUALITY, BROTLI_PARAM_LGWIN: WINDOW } = zlib.constants;
    // 11 takes most of a minute, and makes it a third smaller than gzip does.
    const params = { [QUALITY]: has("--dev") ? 1 : 11, [WINDOW]: 24 };
    for (const f of fs.readdirSync(out)) fs.writeFileSync(path.join(br, `${f}.br`), zlib.brotliCompressSync(fs.readFileSync(path.join(out, f)), { params }));
  } else if (has("--zip")) {
    const to = path.join(meta.target_directory, "package/web", `mcs-web-${app}-${version}.zip`);
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.rmSync(to, { force: true });
    if (process.platform === "win32") run(path.join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe"), ["-a", "-cf", to, "-C", out, "."]);
    else run("zip", ["-qr", to, "."], { cwd: out });
    console.log(to);
  }
  console.log(out);
}
console.log(`${wasm}: ${(wasmBytes.length / 1e6).toFixed(1)} MB`);
