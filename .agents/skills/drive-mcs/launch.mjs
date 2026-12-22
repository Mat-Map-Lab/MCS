// Start MCS for driving (`tauri dev` with a throwaway profile and the debug port), wait until the
// main window has rendered, then exit and leave the app running. The work is done by the e2e
// driver (e2e/driver/launch.ts); this is its command line.
//
//   node .agents/skills/drive-mcs/launch.mjs <scratch dir>          start; exit 0 when ready
//   node .agents/skills/drive-mcs/launch.mjs --stop <scratch dir>   stop what it started
//   … --background <scratch dir>: the window opens 1600 × 900 behind every other window and never
//   takes the focus (MCS_BACKGROUND=1), so the person at the PC keeps working undisturbed
//   … --exe <path to mcs.exe> <scratch dir>: a release build instead of `tauri dev`
//
// Other env vars (MCS_AUTOCONNECT, MCS_START_SCREEN…) pass through to the app. MCS_CDP_PORT,
// MCS_LAUNCH_APP_S and MCS_LAUNCH_STALL_S change the port and the deadlines.
import { LaunchError, launchApp, stopApp } from "../../../e2e/driver/launch.ts";

const background = process.argv.includes("--background");
const args = process.argv.slice(2).filter((a) => a !== "--background");
const exeAt = args.indexOf("--exe");
const exe = exeAt < 0 ? undefined : args.splice(exeAt, 2)[1];
const stopOnly = args[0] === "--stop";
const dir = stopOnly ? args[1] : args[0];
if (!dir) {
  console.error("usage: node launch.mjs [--stop] [--background] [--exe <mcs.exe>] <scratch dir>");
  process.exit(2);
}

if (stopOnly) {
  console.log(stopApp(dir) ? "stopped" : "nothing to stop (no mcs.pid in that folder)");
  process.exit(0);
}

const num = (v) => (v === undefined ? undefined : Number(v));
try {
  const app = await launchApp({
    dir,
    exe,
    background,
    port: num(process.env.MCS_CDP_PORT),
    appS: num(process.env.MCS_LAUNCH_APP_S),
    stallS: num(process.env.MCS_LAUNCH_STALL_S),
    progress: (line) => console.log(line),
  });
  const after = app.appS === null ? "" : ` (${app.appS.toFixed(1)} s after mcs.exe started)`;
  console.log(`READY in ${app.readyS.toFixed(1)} s${after}. CDP port ${app.port}, log ${app.logFile}`);
  console.log(`Stop: node .agents/skills/drive-mcs/launch.mjs --stop "${app.dir}"`);
  process.exit(0);
} catch (e) {
  console.error(`FAILED: ${e instanceof LaunchError ? e.message : (e?.stack ?? e)}`);
  process.exit(1);
}
