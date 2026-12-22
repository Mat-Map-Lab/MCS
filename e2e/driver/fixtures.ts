// The fixtures every test and drive script gets (e2e/README.md):
//   mcs       MCS's main window with the page object (driver/mcs.ts), started clean;
//   problems  what went wrong in the page during the test (uncaught errors, console errors, the
//             CSP refusing something, a panel's error boundary): the test fails if any is left.
// A test asks for `mcs` and doesn't know which build it runs against (the project's `target`).
import { test as base, expect, type Page } from "@playwright/test";
import { Mcs } from "./mcs";

export interface McsOptions {
  /** The build under test: a web build served on 127.0.0.1, or the app attached over CDP. */
  target: "web-demo" | "web-planner" | "app";
  /** The app's WebView2 debug port (app targets). */
  cdpPort: number;
}

interface Fixtures {
  mcs: Mcs;
  problems: string[];
}

/** A grey 1 x 1 PNG: the tile every map source gets in a web build under test. */
const TILE = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg==", "base64");

/** A map tile's URL: …/z/x/y(.png), or z / x / y in the query. */
const isTile = (url: URL) => /\/\d{1,2}\/\d+\/\d+(@2x)?(\.\w+)?$/.test(url.pathname) || ["x", "y", "z"].every((k) => url.searchParams.has(k));

/**
 * Nothing leaves 127.0.0.1: map tiles get a fake tile (so maps load, the same on every run and
 * offline), anything else outside is refused and noted on the test (the web builds fetch tiles
 * and terrain from the internet; the app's requests go through its own gate, mcs-net).
 */
async function stayLocal(page: Page, blocked: Set<string>) {
  await page.context().route(/^https?:\/\//, (route) => {
    const url = new URL(route.request().url());
    if (url.hostname === "127.0.0.1" || url.hostname === "localhost") return route.continue();
    if (isTile(url)) return route.fulfill({ status: 200, contentType: "image/png", body: TILE });
    blocked.add(url.origin);
    return route.abort("blockedbyclient");
  });
}

function watch(page: Page, problems: string[]) {
  page.on("pageerror", (e) => problems.push(`Uncaught: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() !== "error") return;
    const text = m.text();
    // A request refused by stayLocal (noted on the test instead).
    if (/net::ERR_BLOCKED_BY_CLIENT/.test(text)) return;
    // Chromium's note that a resize took more than one frame; nothing failed (App.tsx doesn't log it either).
    if (/ResizeObserver loop/.test(text)) return;
    problems.push(`Console error: ${text}`);
  });
}

/** The main window of the app at `port` (not a pop-out or the map's worker). */
async function appPage(page: Page, port: number): Promise<Page> {
  const browser = await page.context().browser()!.browserType().connectOverCDP(`http://127.0.0.1:${port}`);
  const main = browser
    .contexts()
    .flatMap((c) => c.pages())
    .find((p) => !/popout\.html/.test(p.url()));
  if (!main) throw new Error(`No MCS window on port ${port}: start one with node .agents/skills/drive-mcs/launch.mjs <scratch folder>`);
  return main;
}

export const test = base.extend<Fixtures & McsOptions>({
  target: ["web-demo", { option: true }],
  cdpPort: [9334, { option: true }],

  problems: async ({}, use) => use([]),

  // For the app, `page` (a headless browser) only lends its browser type for the CDP connection.
  mcs: async ({ page, target, cdpPort, problems, viewport }, use, testInfo) => {
    const blocked = new Set<string>();
    let p = page;
    if (target === "app") {
      p = await appPage(page, cdpPort);
      if (viewport) await p.setViewportSize(viewport);
      watch(p, problems);
      // A throwaway profile (the launcher's): start from MCS's defaults.
      await p.evaluate(() => localStorage.clear());
      await p.reload();
    } else {
      await stayLocal(p, blocked);
      watch(p, problems);
      await p.goto("./");
    }
    const mcs = new Mcs(p);
    // The app shell is up; if it never comes, say what the page reported meanwhile.
    try {
      await expect(p.locator("header .menu-strip")).toBeVisible();
    } catch (e) {
      throw new Error(`MCS didn't start. ${problems.join(" | ") || "No error in the page."}`, { cause: e });
    }
    await use(mcs);
    if (blocked.size) testInfo.annotations.push({ type: "outside requests refused", description: [...blocked].join(", ") });
    for (const text of await mcs.errorBoundaries().allInnerTexts()) problems.push(`Panel error boundary: ${text.replace(/\s+/g, " ").trim()}`);
    expect(problems, "problems in the page during the test").toEqual([]);
  },
});

export { expect };
