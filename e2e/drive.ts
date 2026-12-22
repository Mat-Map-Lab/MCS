// Run a drive script against a running MCS, with the same driver the tests use:
//
//   node e2e/drive.ts <script.mjs> [args…]        MCS on port 9334 (MCS_CDP_PORT), started with
//                                                 .agents/skills/drive-mcs/launch.mjs
//   … --reset   start from MCS's defaults (clears the throwaway profile's settings first)
//   … --trace <file.zip>   record every step (npx playwright show-trace <file.zip>)
//
// A script exports one function, given the page object and helpers:
//
//   export default async ({ mcs, shot, args }) => {
//     await mcs.screen("data");
//     await shot(mcs.page, `${args[0]}/data.png`);
//   };
//
// Everything waits on conditions (locators, expect, the readiness markers), never a fixed sleep.
import path from "node:path";
import { pathToFileURL } from "node:url";
import { expect } from "@playwright/test";
import { attach } from "./driver/attach.ts";
import { Mcs } from "./driver/mcs.ts";
import { shot } from "./driver/shot.ts";

const argv = process.argv.slice(2);
const flag = (name: string) => {
  const i = argv.indexOf(name);
  return i < 0 ? false : (argv.splice(i, 1), true);
};
const option = (name: string) => {
  const i = argv.indexOf(name);
  return i < 0 ? undefined : argv.splice(i, 2)[1];
};
const reset = flag("--reset");
const trace = option("--trace");
const [script, ...args] = argv;
if (!script) {
  console.error("usage: node e2e/drive.ts [--reset] [--trace <file.zip>] <script.mjs> [args…]");
  process.exit(2);
}

const port = Number(process.env.MCS_CDP_PORT ?? 9334);
const { browser, page } = await attach(port);
const mcs = new Mcs(page, { cdpPort: port });
// One size on every PC (the window may be maximized on a 2560 px screen).
await page.setViewportSize({ width: 1600, height: 900 });
if (trace) await page.context().tracing.start({ screenshots: true, snapshots: true });
let failed = false;
try {
  if (reset) await mcs.reset();
  const run = (await import(pathToFileURL(path.resolve(script)).href)).default;
  if (typeof run !== "function") throw new Error(`${script} has no default export function`);
  await run({ mcs, page, shot, expect, args });
} catch (e) {
  failed = true;
  console.error(e instanceof Error ? (e.stack ?? e.message) : e);
} finally {
  if (trace) {
    await page.context().tracing.stop({ path: trace });
    console.log(`trace: npx playwright show-trace "${trace}"`);
  }
  // Disconnects only: MCS keeps running.
  await mcs.dispose();
  await browser.close();
}
process.exit(failed ? 1 : 0);
