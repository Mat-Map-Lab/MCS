// Build mcs-convert (the plan-file converter, src-tauri/crates/mcs-convert) into
// src-tauri/convert-bundle/, which tauri.conf.json `bundle.resources` installs as
// <install folder>/convert. Runs before every `npm run tauri build` (beforeBuildCommand), with
// the target and profile of that build: the Tauri CLI sets TAURI_ENV_TARGET_TRIPLE and
// TAURI_ENV_DEBUG for it. Run by hand it builds a release for this PC.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const TAURI = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "src-tauri");
const OUT = path.join(TAURI, "convert-bundle");
const target = process.env.TAURI_ENV_TARGET_TRIPLE;
const debug = process.env.TAURI_ENV_DEBUG === "true";
const windows = target ? target.includes("windows") : process.platform === "win32";
const exe = windows ? "mcs-convert.exe" : "mcs-convert";

// This PC's own target builds without --target, so it shares the app's build folder (and cache).
const host = /^host: (\S+)/m.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))?.[1];
const cross = target && target !== host ? target : undefined;
const args = ["build", "--locked", "-p", "mcs-convert", ...(debug ? [] : ["--release"])];
if (cross) args.push("--target", cross);
console.log(`mcs-convert: cargo ${args.join(" ")}`);
execFileSync("cargo", args, { cwd: TAURI, stdio: "inherit" });

const built = path.join(TAURI, "target", ...(cross ? [cross] : []), debug ? "debug" : "release", exe);
fs.mkdirSync(OUT, { recursive: true });
fs.copyFileSync(built, path.join(OUT, exe));
console.log(`mcs-convert: ${path.relative(process.cwd(), path.join(OUT, exe))}`);
