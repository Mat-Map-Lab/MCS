// The build itself: what it says it is, and (the app) that a run keeps to its own folders.
import { readFileSync } from "node:fs";
import path from "node:path";
import { test, expect } from "../driver/fixtures.ts";

/** The version under test: MCS_E2E_VERSION (a build stamped with another), else package.json's. */
const VERSION = process.env.MCS_E2E_VERSION ?? JSON.parse(readFileSync(path.resolve(import.meta.dirname, "../../package.json"), "utf8")).version;

test.describe("@smoke", () => {
  test("the title shows the version and commit the build was made from", async ({ mcs }) => {
    const literal = VERSION.replace(/[.+]/g, "\\$&");
    await expect(mcs.page).toHaveTitle(new RegExp(`^MCS - Mission Control System V${literal} \\([0-9a-f]{7}\\+?\\)`));
  });

  test("a release run keeps its data in its own folder", async ({ mcs, target }) => {
    const dataDir = process.env.MCS_E2E_DATA_DIR;
    test.skip(target !== "app" || !dataDir, "the app started by the tests (app-release) only");
    await mcs.settingsPage("General");
    // The default data folder (tile cache, terrain) is the run's, not the user's (MCS_DATA_DIR).
    await expect(mcs.screenContent("system").locator(".system-path-text").first()).toHaveText(dataDir!);
  });
});
