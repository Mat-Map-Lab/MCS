// Rebuild and reopen MCS whenever its source changes: node scripts/dev.mjs [--web] [its options]
// (on Windows also: .\dev [--web] [its options]).
// A build that fails leaves the last good window open. Closing MCS ends this too; after a crash it waits
// for the next change.
//
// `--web`: with the page MCS serves to browsers (SETTINGS > GCS Relay, "Web browser"), built anew each
// time too, which takes longer. What that needs is installed the first time: Rust's wasm32 target, and
// wasm-bindgen in target/tools (WASM_BINDGEN: the path of yours).
import { execFileSync, spawn } from "node:child_process";
import { copyFileSync, mkdirSync, watch } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { wasmBindgenVersion } from "./wasm-bindgen-version.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const exe = process.platform === "win32" ? "mcs.exe" : "mcs";
const dir = join(root, "target", "dev-watch");
const options = process.argv.slice(2).filter((a) => a !== "--web");
const web = process.argv.includes("--web");
const env = { ...process.env, ...(web && { MCS_WEB_PAGE: "target/web/remote-br" }) };
let app = null;
let step = null; // the build command now running
let building = false;
let again = false;
let timer;

const say = (s) => console.log(`[${new Date().toLocaleTimeString("en-US")}] ${s}`);
const run = (cmd, args) =>
  new Promise((done) => {
    const p = spawn(cmd, args, { cwd: root, stdio: "inherit", env });
    step = p;
    p.on("error", (e) => (say(`${cmd} did not start: ${e.message}`), done(false)));
    p.on("exit", (code) => done(code === 0));
  });
const page = () => run(process.execPath, ["scripts/build-web.mjs", "remote", "--dev"]);
const cargo = () => run("cargo", ["build", "--bin", "mcs"]);

/** What building the page needs. */
async function webTools() {
  const output = (cmd, args) => {
    try {
      return execFileSync(cmd, args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
    } catch {
      return "";
    }
  };
  const target = "wasm32-unknown-unknown";
  if (!output("rustup", ["target", "list", "--installed"]).includes(target) && !(await run("rustup", ["target", "add", target]))) return false;
  const version = wasmBindgenVersion(join(root, "Cargo.lock"));
  const tools = join(root, "target", "tools");
  const own = join(tools, "bin", process.platform === "win32" ? "wasm-bindgen.exe" : "wasm-bindgen");
  const found = [env.WASM_BINDGEN, own, "wasm-bindgen"].find((b) => b && output(b, ["--version"]).trim().endsWith(` ${version}`));
  if (!found) {
    say(`installing wasm-bindgen ${version} in target/tools, once`);
    if (!(await run("cargo", ["install", "--locked", "--root", tools, `wasm-bindgen-cli@${version}`]))) return false;
  }
  env.WASM_BINDGEN = found ?? own;
  return true;
}

/** Runs a copy: Windows can't replace the file of a running program, and the next build must. */
async function reopen() {
  const old = app;
  app = null; // so its exit isn't taken for the user closing it
  if (old && old.exitCode === null && old.signalCode === null) {
    const closed = new Promise((r) => old.once("exit", r));
    old.kill();
    await closed;
  }
  mkdirSync(dir, { recursive: true });
  copyFileSync(join(root, "target", "debug", exe), join(dir, exe));
  const opened = spawn(join(dir, exe), options, { cwd: root, stdio: "inherit" });
  app = opened;
  opened.on("error", (e) => say(`not opened: ${e.message}`));
  opened.on("exit", (code, signal) => {
    if (app !== opened) return; // closed by reopen()
    if (code === 0) {
      say("MCS was closed: done");
      step?.kill();
      process.exit();
    }
    say(`MCS stopped (${signal ?? `exit code ${code}`}): waiting for the next change`);
  });
}

async function build() {
  if (building) return void (again = true);
  building = true;
  do {
    again = false;
    say("building");
    const ok = (!web || (await page())) && !again && (await cargo());
    if (again) continue; // changed meanwhile: that build is already old
    try {
      if (ok) await reopen();
      say(ok ? "opened" : "build failed: the last window stays");
    } catch (e) {
      say(`not opened: ${e.message}`);
    }
  } while (again);
  building = false;
}

if (web && !(await webTools())) process.exit(1);
for (const p of ["src", "crates", "Cargo.toml", ...(web ? ["packaging/web"] : [])]) {
  watch(join(root, p), { recursive: p !== "Cargo.toml" }, () => {
    clearTimeout(timer);
    timer = setTimeout(build, 700); // several files are often saved together
  });
}
process.on("SIGINT", () => (app?.kill(), process.exit()));
process.on("SIGTERM", () => (app?.kill(), process.exit()));
build();
