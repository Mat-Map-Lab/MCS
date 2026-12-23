// Take pictures for the guide from the full desktop app, so they can be taken again when the UI
// changes. Start the app first (app.mjs), then:
//
//   node site/shots/run.mjs [--reset] <slot> <script.mjs>…
//
// --reset: MCS's default settings first. A script exports one function; pic(what, "page/name")
// writes site/docs/guide/images/page/name.webp:
//
//   export default async ({ mcs, page, pic, expect }) => {
//     await mcs.screen("data");
//     await pic(page, "flight/overview");
//   };
//
// mcs is the end-to-end tests' page object (e2e/driver/mcs.ts). SHOTS_PNG=<folder> also keeps
// each picture there as PNG.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { chromium, expect } from "@playwright/test";
import { attach } from "../../e2e/driver/attach.ts";
import { Mcs } from "../../e2e/driver/mcs.ts";
import { shot } from "../../e2e/driver/shot.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const IMAGES = path.join(ROOT, "site/docs/guide/images");
const argv = process.argv.slice(2);
const reset = argv[0] === "--reset" && !!argv.shift();
const [slot, ...scripts] = argv;
if (!(Number(slot) >= 1) || !scripts.length) {
  console.error("usage: node site/shots/run.mjs [--reset] <slot> <script.mjs>…");
  process.exit(2);
}
const port = 9340 + Number(slot);
const { browser, page } = await attach(port);
const mcs = new Mcs(page, { cdpPort: port });
page.setDefaultTimeout(20_000);
await page.setViewportSize({ width: 1440, height: 810 });

// Encodes PNG to WebP (a map picture is several times smaller), in a browser of its own.
const encoderBrowser = await chromium.launch();
const encoder = await encoderBrowser.newPage();
const webp = async (png) => {
  const url = await encoder.evaluate(async (b64) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const c = document.createElement("canvas");
    [c.width, c.height] = [img.naturalWidth, img.naturalHeight];
    c.getContext("2d").drawImage(img, 0, 0);
    return c.toDataURL("image/webp", 0.88);
  }, png.toString("base64"));
  return Buffer.from(url.split(",")[1], "base64");
};

const tmp = process.env.SHOTS_PNG ?? fs.mkdtempSync(path.join(os.tmpdir(), "mcs-shots-"));
// Never in a picture: this PC's user and computer names. ArduPilot's simulator reports the computer
// name, its first letter changed, as its board id: a message in Messages, and on the HUD for a few
// seconds after connecting (the HUD is a canvas: look at the picture for that one).
const PRIVATE = [os.userInfo().username, os.hostname().slice(1)].filter((n) => n.length > 2).map((n) => n.toLowerCase());
const pic = async (what, name, opts) => {
  const seen = (await mcs.visibleTexts()).filter((text) => PRIVATE.some((n) => text.toLowerCase().includes(n)));
  if (seen.length) throw new Error(`${name}: the window shows this PC's user or computer name (Messages > Clear?): ${seen.join(" | ")}`);
  const png = path.join(tmp, `${name}.png`);
  await shot(what, png, { settleMs: 1000, ...opts });
  const out = path.join(IMAGES, `${name}.webp`);
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, await webp(fs.readFileSync(png)));
  console.log(`${path.relative(ROOT, out)}  ${Math.round(fs.statSync(out).size / 1024)} KB`);
};

let failed = false;
try {
  if (reset) await mcs.reset();
  for (const script of scripts) {
    const run = (await import(pathToFileURL(path.resolve(script)).href)).default;
    await run({ mcs, page, pic, expect });
  }
} catch (e) {
  failed = true;
  console.error(e instanceof Error ? (e.stack ?? e.message) : e);
  const at = path.join(tmp, "failed.png");
  await page
    .screenshot({ path: at })
    .then(() => console.error(`the window then: ${at}`))
    .catch(() => {});
} finally {
  await encoderBrowser.close();
  await mcs.dispose();
  await browser.close(); // disconnects only: MCS keeps running
}
process.exit(failed ? 1 : 0);
