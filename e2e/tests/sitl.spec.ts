// The bundled ArduPilot simulators (a release: its sitl\ folder; nightly). SITL listens on
// 0.0.0.0:5760, so on a PC Windows Firewall asks once for each new copy: run these on CI, or by
// hand with a release you have allowed.
import { execFileSync } from "node:child_process";
import { test, expect } from "../driver/fixtures.ts";

const running = (exe: string) => execFileSync("tasklist", ["/FI", `IMAGENAME eq ${exe}`], { encoding: "utf8" }).includes(exe);

test.describe("@sitl", () => {
  test.skip(({ target }) => target !== "app", "the bundled simulators: the desktop app only");
  // A first start copies the simulator out of the bundle and waits for its parameters.
  test.setTimeout(300_000);

  for (const [label, exe] of [
    ["Plane", "ArduPlane.exe"],
    ["Copter", "ArduCopter.exe"],
  ]) {
    test(`SIMULATE starts the bundled ${label}, MCS connects, and Stop ends it`, async ({ mcs }) => {
      await mcs.screen("sim");
      const sim = mcs.screenContent("sim");
      await sim.locator(".sim-vehicles button", { hasText: new RegExp(`^\\s*${label}\\s*$`) }).click();
      const stop = sim.getByRole("button", { name: "Stop", exact: true });
      await sim.getByRole("button", { name: "Start", exact: true }).click();
      try {
        await expect(mcs.connection()).toHaveAttribute("data-state", "connected", { timeout: 240_000 });
        await mcs.screen("data");
        await expect(mcs.page.locator(".hud-host").first()).not.toHaveAttribute("data-stale", { timeout: 60_000 });
        await mcs.screen("sim");
        await stop.click();
        await expect.poll(() => running(exe), { message: `${exe} has ended`, timeout: 30_000 }).toBe(false);
      } finally {
        // Failed half way: stop it anyway, so the next test starts from Start, not Restart.
        if (running(exe)) {
          await mcs.screen("sim");
          await stop.click({ timeout: 10_000 }).catch(() => {});
        }
      }
    });
  }
});
