// The bundled ArduPilot simulators (a release: its sitl\ folder; nightly). SITL listens on
// 0.0.0.0:5760, so on a PC Windows Firewall asks once for each new copy: run these on CI, or by
// hand with a release you have allowed.
import { execFileSync } from "node:child_process";
import type { Locator } from "@playwright/test";
import { test as base, expect } from "../driver/fixtures.ts";

const SIMULATORS = ["ArduPlane.exe", "ArduCopter.exe", "ArduRover.exe"];
const running = (exe: string) => execFileSync("tasklist", ["/FI", `IMAGENAME eq ${exe}`], { encoding: "utf8" }).includes(exe);
const anyRunning = () => SIMULATORS.some(running);

/** The SIMULATE screen. Its teardown (its own timeout, before `mcs`'s, even when the test timed
 *  out) stops a simulator the test left running, so the next test starts from Start, not Restart. */
const test = base.extend<{ sim: Locator }>({
  sim: async ({ mcs }, use) => {
    await mcs.screen("sim");
    const sim = mcs.screenContent("sim");
    await use(sim);
    if (!anyRunning()) return;
    await mcs.screen("sim");
    await sim.getByRole("button", { name: "Stop", exact: true }).click({ timeout: 10_000 });
    await expect.poll(anyRunning, { message: "the simulator has ended", timeout: 30_000 }).toBe(false);
  },
});

test.describe("@sitl", () => {
  test.skip(({ target }) => target !== "app", "the bundled simulators: the desktop app only");
  // A first start copies the simulator out of the bundle and waits for its parameters.
  test.setTimeout(300_000);

  for (const [label, exe] of [
    ["Plane", "ArduPlane.exe"],
    ["Copter", "ArduCopter.exe"],
  ]) {
    test(`SIMULATE starts the bundled ${label}, MCS connects, and Stop ends it`, async ({ mcs, sim }) => {
      await sim.locator(".sim-vehicles button", { hasText: new RegExp(`^\\s*${label}\\s*$`) }).click();
      await sim.getByRole("button", { name: "Start", exact: true }).click();
      await expect(mcs.connection()).toHaveAttribute("data-state", "connected", { timeout: 200_000 });
      await mcs.screen("data");
      await expect(mcs.page.locator(".hud-host").first()).not.toHaveAttribute("data-stale", { timeout: 60_000 });
      await mcs.screen("sim");
      await sim.getByRole("button", { name: "Stop", exact: true }).click();
      await expect.poll(() => running(exe), { message: `${exe} has ended`, timeout: 30_000 }).toBe(false);
    });
  }
});
