// Screenshots that show a settled screen: CSS animations stopped, the caret hidden, fonts loaded,
// and taken again until two frames in a row are the same. Wait for the readiness markers first
// (mcs.ready, mcs.mapsDrawn): this only rules out a frame caught mid-change.
import fs from "node:fs";
import path from "node:path";
import type { Locator, Page } from "@playwright/test";

export interface ShotOptions {
  /** A part of the page, in CSS pixels (pages only). */
  clip?: { x: number; y: number; width: number; height: number };
  /** Longest wait for two equal frames, ms (default 3000). Live telemetry never stands still: then
   *  the last frame is kept and `settled` is false. */
  settleMs?: number;
}

const isLocator = (w: Page | Locator): w is Locator => typeof (w as Locator).page === "function";

/** Screenshot `what` (a window, or one element) to `file` (PNG). */
export async function shot(what: Page | Locator, file: string, opts: ShotOptions = {}): Promise<{ file: string; settled: boolean }> {
  const page = isLocator(what) ? what.page() : what;
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  const take = () =>
    isLocator(what)
      ? what.screenshot({ animations: "disabled", caret: "hide", scale: "css" })
      : what.screenshot({ animations: "disabled", caret: "hide", scale: "css", clip: opts.clip });
  const end = Date.now() + (opts.settleMs ?? 3000);
  let frame = await take();
  let settled = false;
  while (Date.now() < end) {
    await page.evaluate(() => new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r()))));
    const next = await take();
    settled = next.equals(frame);
    frame = next;
    if (settled) break;
  }
  fs.mkdirSync(path.dirname(path.resolve(file)), { recursive: true });
  fs.writeFileSync(file, frame);
  return { file, settled };
}
