// Builds the web planner's Rust side (crates/mcs-web) as WebAssembly and copies it to
// src/web/wasm/mcs_web.wasm, where src/web/wasm.ts loads it from. Run by `npm run build:web` /
// `npm run dev:web`; needs the wasm32 target (`rustup target add wasm32-unknown-unknown`).
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const RUST = path.join(ROOT, "src-tauri");
const TARGET = "wasm32-unknown-unknown";

try {
  execFileSync("cargo", ["build", "-q", "-p", "mcs-web", "--release", "--target", TARGET], { cwd: RUST, stdio: "inherit" });
} catch {
  console.error(`build-wasm: cargo failed (see above). Missing target? rustup target add ${TARGET}`);
  process.exit(1);
}
const targetDir = process.env.CARGO_TARGET_DIR ? path.resolve(RUST, process.env.CARGO_TARGET_DIR) : path.join(RUST, "target");
const built = path.join(targetDir, TARGET, "release", "mcs_web.wasm");
const out = path.join(ROOT, "src", "web", "wasm");
fs.mkdirSync(out, { recursive: true });
fs.copyFileSync(built, path.join(out, "mcs_web.wasm"));
console.log(`build-wasm: src/web/wasm/mcs_web.wasm (${Math.round(fs.statSync(built).size / 1024)} KB)`);
