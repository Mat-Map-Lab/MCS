// Build MCS's command-line tools into src-tauri/bin-bundle/, which tauri.conf.json
// `bundle.resources` installs as <install folder>/bin (one folder to add to PATH): mcs-convert (the
// plan-file converter, src-tauri/crates/mcs-convert) and mcs-flash (the firmware flasher,
// src-tauri/crates/mcs-flash). Runs before every `npm run tauri build` (beforeBuildCommand), with
// the target and profile of that build: the Tauri CLI sets TAURI_ENV_TARGET_TRIPLE and
// TAURI_ENV_DEBUG for it. Run by hand it builds a release for this PC.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const TOOLS = ["mcs-convert", "mcs-flash"];
const TAURI = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "src-tauri");
const OUT = path.join(TAURI, "bin-bundle");
const target = process.env.TAURI_ENV_TARGET_TRIPLE;
const debug = process.env.TAURI_ENV_DEBUG === "true";
const windows = target ? target.includes("windows") : process.platform === "win32";

// This PC's own target builds without --target, so it shares the app's build folder (and cache).
const host = /^host: (\S+)/m.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))?.[1];
const cross = target && target !== host ? target : undefined;
fs.mkdirSync(OUT, { recursive: true });
for (const tool of TOOLS) {
  // One build per tool: built together, Cargo would give every tool the features any of them
  // turns on (mcs-convert, through mcs-vehicle, turns on mcs-firmware's `net`; mcs-flash never
  // goes online).
  const args = ["build", "--locked", "-p", tool, ...(debug ? [] : ["--release"])];
  if (cross) args.push("--target", cross);
  console.log(`tools: cargo ${args.join(" ")}`);
  execFileSync("cargo", args, { cwd: TAURI, stdio: "inherit" });
  const exe = windows ? `${tool}.exe` : tool;
  const built = path.join(TAURI, "target", ...(cross ? [cross] : []), debug ? "debug" : "release", exe);
  fs.copyFileSync(built, path.join(OUT, exe));
  console.log(`tools: ${path.relative(process.cwd(), path.join(OUT, exe))}`);
}
