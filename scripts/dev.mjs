// Rebuild and reopen MCS whenever its source changes: node scripts/dev.mjs [its options].
// A build that fails leaves the last good window open.
import { spawn } from "node:child_process";
import { copyFileSync, mkdirSync, watch } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const exe = process.platform === "win32" ? "mcs.exe" : "mcs";
const dir = join(root, "target", "dev-watch");
let app = null;
let building = false;
let again = false;
let timer;

const say = (s) => console.log(`[${new Date().toLocaleTimeString("en-US")}] ${s}`);
const cargo = () =>
  new Promise((done) => {
    const p = spawn("cargo", ["build", "--quiet", "--bin", "mcs"], { cwd: root, stdio: "inherit" });
    p.on("error", (e) => (say(`cargo did not start: ${e.message}`), done(false)));
    p.on("exit", (code) => done(code === 0));
  });

/** Runs a copy: Windows can't replace the file of a running program, and the next build must. */
async function reopen() {
  const old = app;
  if (old && old.exitCode === null && old.signalCode === null) {
    const closed = new Promise((r) => old.once("exit", r));
    old.kill();
    await closed;
  }
  mkdirSync(dir, { recursive: true });
  copyFileSync(join(root, "target", "debug", exe), join(dir, exe));
  app = spawn(join(dir, exe), process.argv.slice(2), { cwd: root, stdio: "inherit" });
  app.on("error", (e) => say(`not opened: ${e.message}`));
}

async function build() {
  if (building) return void (again = true);
  building = true;
  do {
    again = false;
    say("building");
    const ok = await cargo();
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

for (const p of ["src", "crates", "Cargo.toml"]) {
  watch(join(root, p), { recursive: p !== "Cargo.toml" }, () => {
    clearTimeout(timer);
    timer = setTimeout(build, 700); // several files are often saved together
  });
}
process.on("SIGINT", () => (app?.kill(), process.exit()));
process.on("SIGTERM", () => (app?.kill(), process.exit()));
build();
