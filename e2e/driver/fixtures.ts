// The fixtures every test and drive script gets (e2e/README.md):
//   mcs       MCS's main window with the page object (driver/mcs.ts), started clean;
//   problems  what went wrong in the page during the test (uncaught errors, console errors, the
//             CSP refusing something, a panel's error boundary): the test fails if any is left;
//   tiles     map tiles from 127.0.0.1, counted: in a web build every tile request (stayLocal), in
//             the app a tile server added on SETTINGS > Online services and shown on the maps;
//   vehicle   a fake vehicle on 127.0.0.1 that records what it receives (app only, fakes.ts);
//   ntrip     a fake NTRIP caster on 127.0.0.1 (app only).
// A test asks for `mcs` and doesn't know which build it runs against (the project's `target`).
import { test as base, expect, type Page } from "@playwright/test";
import { attach } from "./attach.ts";
import { type FakeVehicle, type NtripCaster, startNtripCaster, startTileServer, startVehicle } from "./fakes.ts";
import { Mcs } from "./mcs.ts";

export interface McsOptions {
  /** The build under test: a web build served on 127.0.0.1, or the app attached over CDP. */
  target: "web-demo" | "web-planner" | "app";
  /** The app's WebView2 debug port (app targets). */
  cdpPort: number;
}

interface Fixtures {
  webTiles: { count: number };
  mcs: Mcs;
  problems: string[];
  tiles: { requests(): number };
  vehicle: FakeVehicle;
  ntrip: NtripCaster;
}

/** Ports of the fakes: one MCS window per worker (the app projects run one test at a time). */
const VEHICLE_PORT = 14561;
const NTRIP_PORT = 2111;

/** A grey 1 x 1 PNG: the tile every map source gets in a web build under test. */
const TILE = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg==", "base64");

/** A map tile's URL: …/z/x/y(.png), or z / x / y in the query. */
const isTile = (url: URL) => /\/\d{1,2}\/\d+\/\d+(@2x)?(\.\w+)?$/.test(url.pathname) || ["x", "y", "z"].every((k) => url.searchParams.has(k));

/**
 * Nothing leaves 127.0.0.1: map tiles get a fake tile (so maps load, the same on every run and
 * offline), anything else outside is refused and noted on the test (the web builds fetch tiles
 * and terrain from the internet; the app's requests go through its own gate, mcs-net).
 */
async function stayLocal(page: Page, blocked: Set<string>, tiles: { count: number }) {
  await page.context().route(/^https?:\/\//, (route) => {
    const url = new URL(route.request().url());
    if (url.hostname === "127.0.0.1" || url.hostname === "localhost") return route.continue();
    if (isTile(url)) {
      tiles.count++;
      return route.fulfill({ status: 200, contentType: "image/png", body: TILE });
    }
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
    // The app's own tile protocol says 404 for "no tile here": offline (the portable zip starts so),
    // no imagery, terrain not downloaded yet (tile_response in src-tauri/src/lib.rs).
    const { url } = m.location();
    if (/status of 404/.test(text) && /^(http:\/\/mcstile\.localhost|mcstile:\/\/localhost)\//.test(url)) return;
    problems.push(`Console error: ${text}${url ? ` (${url})` : ""}`);
  });
}

export const test = base.extend<Fixtures & McsOptions>({
  target: ["web-demo", { option: true }],
  cdpPort: [9334, { option: true }],

  problems: async ({}, use) => use([]),
  webTiles: async ({}, use) => use({ count: 0 }),

  // For the app, the test's own `page` (a headless browser) goes unused.
  mcs: async ({ page, target, cdpPort, problems, viewport, webTiles }, use, testInfo) => {
    const blocked = new Set<string>();
    let p = page;
    let disconnect = async () => {};
    if (target === "app") {
      const app = await attach(cdpPort);
      disconnect = () => app.browser.close();
      p = app.page;
      if (viewport) await p.setViewportSize(viewport);
      watch(p, problems);
      // A throwaway profile (the launcher's): start from MCS's defaults.
      await new Mcs(p).reset();
    } else {
      await stayLocal(p, blocked, webTiles);
      watch(p, problems);
      await p.goto("./");
    }
    const mcs = new Mcs(p, { cdpPort: target === "app" ? cdpPort : undefined });
    // The app shell is up; if it never comes, say what the page reported meanwhile.
    try {
      await expect(p.locator("header .menu-strip")).toBeVisible();
    } catch (e) {
      throw new Error(`MCS didn't start. ${problems.join(" | ") || "No error in the page."}`, { cause: e });
    }
    await use(mcs);
    // Playwright's own failure screenshot comes after this teardown, from a page of its own (blank
    // in the app): take MCS's window here.
    if (target === "app" && testInfo.status !== testInfo.expectedStatus)
      await testInfo.attach("MCS at the failure", { body: await p.screenshot(), contentType: "image/png" }).catch(() => {});
    // The app outlives the test: leave it disconnected for the next one.
    if (target === "app" && (await mcs.connection().getAttribute("data-state")) !== "disconnected") await mcs.disconnect();
    if (blocked.size) testInfo.annotations.push({ type: "outside requests refused", description: [...blocked].join(", ") });
    for (const text of await mcs.errorBoundaries().allInnerTexts()) problems.push(`Panel error boundary: ${text.replace(/\s+/g, " ").trim()}`);
    await mcs.dispose();
    await disconnect();
    expect(problems, "problems in the page during the test").toEqual([]);
  },

  tiles: async ({ mcs, target, webTiles }, use) => {
    if (target !== "app") return use({ requests: () => webTiles.count });
    // Offline, MCS asks no tile server, not even one on this PC. Mirrors only: the user's own tile
    // servers and nothing outside.
    const offline = await mcs.isOffline();
    if (offline) await mcs.setNetwork("Mirrors only");
    const server = await startTileServer();
    // A name of its own (the port): MCS keeps tiles on disk by server, and a reset keeps them.
    const name = `E2E tiles ${new URL(server.template.replace(/\{\w\}/g, "0")).port}`;
    await mcs.addTileServer(name, server.template);
    await mcs.setMapSource("data", name);
    await use(server);
    if (offline) await mcs.setNetwork("Offline");
    await server.close();
  },

  vehicle: async ({ target }, use, testInfo) => {
    if (target !== "app") throw new Error("the fake vehicle is for the app (skip the test on web builds)");
    const v = await startVehicle({ port: VEHICLE_PORT, dir: testInfo.outputPath("vehicle") });
    await use(v);
    await v.stop();
    await testInfo.attach("received by the vehicle", { body: v.received().join("\n"), contentType: "text/plain" });
  },

  ntrip: async ({ target }, use) => {
    if (target !== "app") throw new Error("the fake NTRIP caster is for the app (skip the test on web builds)");
    const caster = await startNtripCaster(NTRIP_PORT);
    await use(caster);
    await caster.close();
  },
});

export { expect };
