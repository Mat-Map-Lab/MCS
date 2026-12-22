// End-to-end tests (e2e/README.md): one project per build they run against.
//   npm run e2e                                  every web project (build them first)
//   npm run e2e -- --project web-demo --grep @smoke
// The web projects serve a production build on 127.0.0.1 in Playwright's headless Chromium;
// MCS_E2E_DEMO_DIR / MCS_E2E_PLANNER_DIR point them at another build (a release's unpacked zip).
// The app projects run only when asked for by name: app-dev attaches to an MCS started with the
// drive-mcs launcher (its debug port, 9334 or MCS_E2E_CDP_PORT); app-release starts the release
// that MCS_E2E_APP_EXE names (mcs.exe or a portable zip; global-setup.ts) on port 9335.
import { defineConfig } from "@playwright/test";
import path from "node:path";
import type { McsOptions } from "./driver/fixtures.ts";

const ROOT = path.resolve(import.meta.dirname, "..");
const DEMO_PORT = 4311;
const PLANNER_PORT = 4312;
const demoDir = process.env.MCS_E2E_DEMO_DIR ?? path.join(ROOT, "dist-demo");
const plannerDir = process.env.MCS_E2E_PLANNER_DIR ?? path.join(ROOT, "dist-web");
// Asked for the app by name. Workers load this file again without the command line: they read the
// answer from the environment, which they inherit.
if (process.argv.some((a) => /^(--project=)?app-/.test(a))) process.env.MCS_E2E_APP = "1";
const onlyApp = process.env.MCS_E2E_APP === "1";

export default defineConfig<McsOptions>({
  testDir: "tests",
  outputDir: path.join(ROOT, "test-results"),
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: 0,
  reporter: process.env.CI ? [["github"], ["list"], ["html", { open: "never", outputFolder: path.join(ROOT, "playwright-report") }]] : "list",
  // Loose: a slow PC or runner still passes; the condition waits end as soon as the app is there.
  timeout: 60_000,
  expect: { timeout: 15_000 },
  use: {
    viewport: { width: 1600, height: 900 },
    // Kept for a failed test (npx playwright show-trace <zip>), and uploaded by CI.
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
    // The UI's language comes from SETTINGS, but "Same as Windows" must not depend on the runner.
    locale: "en-US",
    timezoneId: "UTC",
  },
  projects: [
    { name: "web-demo", use: { baseURL: `http://127.0.0.1:${DEMO_PORT}/`, target: "web-demo" } },
    { name: "web-planner", use: { baseURL: `http://127.0.0.1:${PLANNER_PORT}/`, target: "web-planner" } },
    // Only by name (they need a running MCS). One window: one test at a time.
    ...(onlyApp
      ? [
          // screenshot off: the fixture attaches MCS's window on a failure (fixtures.ts).
          { name: "app-dev", workers: 1, use: { target: "app" as const, screenshot: "off" as const, cdpPort: Number(process.env.MCS_E2E_CDP_PORT ?? 9334) } },
          { name: "app-release", workers: 1, use: { target: "app" as const, screenshot: "off" as const, cdpPort: 9335 } }, // RELEASE_PORT
        ]
      : []),
  ],
  // The release under test, when MCS_E2E_APP_EXE names one.
  globalSetup: "./global-setup.ts",
  // The web builds, served (not when only the app is tested).
  webServer: onlyApp
    ? []
    : [
        { command: `node e2e/serve.mjs "${demoDir}" ${DEMO_PORT}`, cwd: ROOT, url: `http://127.0.0.1:${DEMO_PORT}/`, reuseExistingServer: !process.env.CI },
        {
          command: `node e2e/serve.mjs "${plannerDir}" ${PLANNER_PORT}`,
          cwd: ROOT,
          url: `http://127.0.0.1:${PLANNER_PORT}/`,
          reuseExistingServer: !process.env.CI,
        },
      ],
});
