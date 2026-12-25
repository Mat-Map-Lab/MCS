// Run the MCS built in target/ on files of its own, never the user's, and offline:
//
//   node .agents/skills/drive-mcs/run.mjs <folder> [--vehicle "<example> <args>"] [--release] [--online] -- <mcs options>
//
// <folder> gets MCS's settings, layout, plan, logs and tiles; use it again to start where the last
// run ended. --vehicle: a fake vehicle beside it (a program of examples/ or crates/mcs-vehicle's),
// stopped with it. With `--screenshot file.png` MCS closes by itself; without, when its window does.
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "../../..");
const argv = process.argv.slice(2);
const split = argv.indexOf("--");
const own = split < 0 ? argv : argv.slice(0, split);
const mcs = split < 0 ? [] : argv.slice(split + 1);
const take = (name) => {
  const i = own.indexOf(name);
  return i < 0 ? null : own.splice(i, 2)[1];
};
const has = (name) => own.includes(name) && !!own.splice(own.indexOf(name), 1);
const vehicle = take("--vehicle")?.split(" ").filter(Boolean);
const built = path.join(root, "target", has("--release") ? "release" : "debug");
const online = has("--online");
if (own.length !== 1 || own[0].startsWith("--")) {
  console.error("usage: run.mjs <folder> [--vehicle \"<example> <args>\"] [--release] [--online] -- <mcs options>");
  process.exit(2);
}
const dir = path.resolve(own[0]);
for (const d of ["data", "logs", "services", "docs", "plugins", "sitl"]) fs.mkdirSync(path.join(dir, d), { recursive: true });
fs.writeFileSync(path.join(dir, "network.json"), online ? "{}" : '{"state":"off"}');
const at = (f) => path.join(dir, f);
const env = {
  ...process.env,
  MCS_QUIET: "1",
  MCS_NETWORK_FILE: at("network.json"),
  MCS_NATIVE_LAYOUT: at("layout.json"),
  MCS_NATIVE_SETTINGS: at("settings.json"),
  MCS_NATIVE_LOG: at("mcs.log"),
  MCS_LOGIC_FILE: at("logic.json"),
  MCS_PLAN_FILE: at("plan.mission"),
  MCS_PASSTHROUGH_FILE: at("passthrough.json"),
  MCS_DATA_DIR: at("data"),
  MCS_TLOG_DIR: at("logs"),
  MCS_SERVICES_DIR: at("services"),
  MCS_PARAM_DOCS_DIR: at("docs"),
  MCS_PLUGIN_HOME: at("plugins"),
  MCS_SITL_DIR: at("sitl"),
};
const exe = (...p) => {
  const file = path.join(built, ...p) + (process.platform === "win32" ? ".exe" : "");
  if (fs.existsSync(file)) return file;
  console.error(`not built: ${path.relative(root, file)} (cargo build, cargo build --example NAME)`);
  process.exit(1);
};
// sim_vehicle sends to 14550, Mission Planner's port, unless told otherwise.
if (vehicle?.[0] === "sim_vehicle" && !process.env.MCS_SIM_TARGET) {
  console.error("sim_vehicle needs MCS_SIM_TARGET=127.0.0.1:<port>, not 14550");
  process.exit(2);
}
const app = exe("mcs");
const out = fs.openSync(at("vehicle.txt"), "w");
const fake = vehicle && spawn(exe("examples", vehicle[0]), vehicle.slice(1), { env, stdio: ["ignore", out, out] });
const p = spawn(app, mcs, { env, stdio: "inherit" });
const stop = () => (fake?.kill(), p.kill());
process.on("SIGINT", stop);
process.on("SIGTERM", stop);
// A picture is taken within seconds: a run that isn't over by then hangs.
const late = mcs.includes("--screenshot") && setTimeout(() => (console.error("still open after 90 s: stopped"), stop()), 90_000);
p.on("exit", (code) => {
  clearTimeout(late);
  fake?.kill();
  console.log(`MCS ended (${code}); its files are in ${dir}`);
  process.exitCode = code ?? 1;
});
