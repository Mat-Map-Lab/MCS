// Build MCS's command-line tools into packaging/bin-bundle/, which the installer puts in
// <install folder>/bin (one folder to add to PATH): mcs-convert (the plan-file converter,
// crates/mcs-convert), mcs-flash (the firmware flasher, crates/mcs-flash) and mcs-mcp (mission planning
// for AI assistants, crates/mcs-mcp).
//   node scripts/build-tools.mjs [--target <triple>] [--debug]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const TOOLS = ["mcs-convert", "mcs-flash", "mcs-mcp"];
const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const OUT = path.join(ROOT, "packaging", "bin-bundle");
const target = process.argv.includes("--target") ? process.argv[process.argv.indexOf("--target") + 1] : undefined;
const debug = process.argv.includes("--debug");
const windows = target ? target.includes("windows") : process.platform === "win32";

// This PC's own target builds without --target, so it shares the app's build folder (and cache).
const host = /^host: (\S+)/m.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))?.[1];
const cross = target && target !== host ? target : undefined;
fs.mkdirSync(OUT, { recursive: true });
for (const tool of TOOLS) {
  // One build per tool: built together, Cargo would give every tool the features any of them
  // turns on (mcs-convert, through mcs-vehicle, turns on mcs-firmware's `net`; mcs-flash never
  // goes online).
  const args = ["build", "--locked", "-p", tool, ...(debug ? [] : ["--profile", "dist"])];
  if (cross) args.push("--target", cross);
  console.log(`tools: cargo ${args.join(" ")}`);
  execFileSync("cargo", args, { cwd: ROOT, stdio: "inherit" });
  const exe = windows ? `${tool}.exe` : tool;
  const built = path.join(ROOT, "target", ...(cross ? [cross] : []), debug ? "debug" : "dist", exe);
  fs.copyFileSync(built, path.join(OUT, exe));
  console.log(`tools: ${path.relative(process.cwd(), path.join(OUT, exe))}`);
}
