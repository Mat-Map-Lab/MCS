// "Simulator". Needs a copy started with no simulator (app.mjs start <slot> <dir> none): this
// script presses Start itself, which always uses TCP 5760. It stops the simulator at the end.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

/** Calls one of MCS's own commands, as its UI does. */
export const invoke = (page, cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);

/** Presses `button`, which asks for a file, and picks `file`: Windows's file window is never opened. */
export async function pickFile(page, button, file) {
  const url = (u) => decodeURIComponent(u.pathname) === "/plugin:dialog|open";
  const headers = { "Access-Control-Allow-Origin": "*", "Access-Control-Expose-Headers": "*", "Tauri-Response": "ok" };
  await page.route(url, (r) =>
    r.request().method() === "OPTIONS"
      ? r.fulfill({ status: 200, headers: { ...headers, "Access-Control-Allow-Headers": "*" } })
      : r.fulfill({ status: 200, headers, contentType: "application/json", body: JSON.stringify(file) }),
  );
  const asked = page.waitForResponse((r) => url(new URL(r.url())) && r.request().method() === "POST");
  await button.click();
  await asked;
  await page.unroute(url);
}

/** Off Meigs Field to the north, two circles over the lake, back and landed from the south:
 *  about five minutes in a simulated plane. Command, param 1 to 4, latitude, longitude, altitude. */
const MISSION = [
  [16, 0, 0, 0, 0, 41.8584, -87.6083, 181], // home
  [22, 12, 0, 0, 0, 41.8625, -87.6083, 60],
  [16, 0, 0, 0, 0, 41.868, -87.606, 100],
  [16, 0, 0, 0, 0, 41.87, -87.595, 100],
  [18, 2, 0, 80, 0, 41.86, -87.593, 100],
  [16, 0, 0, 0, 0, 41.848, -87.594, 110],
  [16, 0, 0, 0, 0, 41.842, -87.605, 70],
  [16, 0, 0, 0, 0, 41.846, -87.6083, 50],
  [21, 0, 0, 0, 0, 41.8575, -87.6083, 0],
];

/** Writes the mission, arms and starts it, from the Mission and Actions panels on screen `id`. */
export async function takeOff({ mcs, page, expect }, id) {
  const screen = mcs.screenContent(id);
  const file = path.join(os.tmpdir(), "meigs.waypoints");
  const lines = MISSION.map((m, i) => [i, i ? 0 : 1, i ? 3 : 0, ...m, 1].join("\t"));
  fs.writeFileSync(file, `QGC WPL 110\n${lines.join("\n")}\n`);
  await mcs.tab("Mission").click();
  await pickFile(page, screen.getByRole("button", { name: /^Load/ }).first(), file);
  const write = screen.getByRole("button", { name: /Write$/ }).first();
  // Refused while the autopilot is still starting: again until it is taken.
  await expect(async () => {
    await write.click();
    await expect(write).toBeEnabled({ timeout: 10_000 });
    await mcs.tab("Actions").click();
    await expect(screen.getByRole("button", { name: "Execute", exact: true })).toBeEnabled({ timeout: 2000 });
  }).toPass({ timeout: 90_000, intervals: [3000] });
  // The plan becomes the vehicle's, home included.
  await mcs.tab("Mission").click();
  await screen.getByRole("button", { name: /Read$/ }).first().click();
  await expect(write).toBeEnabled({ timeout: 20_000 });
  await mcs.tab("Actions").click();
  await expect
    .poll(
      async () => {
        // Refused until the GPS and the EKF are ready.
        await invoke(page, "arm", { sysid: 1, arm: true, force: false }).catch(() => {});
        return screen.locator(".act-pill").first().innerText();
      },
      { timeout: 120_000, intervals: [3000] },
    )
    .toBe("ARMED");
  await screen.getByRole("button", { name: "Auto", exact: true }).click();
  const sure = screen.getByRole("button", { name: /^Confirm/ });
  if (await sure.isVisible()) await sure.click();
}

/** The mission item under way is `n` (as the Actions panel's heading says). */
export const onItem = ({ mcs, expect }, id, n, timeout = 180_000) =>
  expect(
    mcs
      .screenContent(id)
      .getByText(new RegExp(`current: ${n} `, "i"))
      .first(),
  ).toBeVisible({ timeout });

export default async (ctx) => {
  const { mcs, page, pic, expect } = ctx;
  await mcs.screen("sim");
  await mcs.mapsDrawn("sim");
  const sim = mcs.group("Simulator");
  const vehicles = sim.locator(".sim-vehicles");
  await expect(vehicles).toBeVisible();
  // One left by a run cut short.
  const stop = sim.getByRole("button", { name: "Stop", exact: true });
  if (await stop.isEnabled()) await stop.click();
  await expect(sim.getByRole("button", { name: "Start", exact: true })).toBeVisible();

  // Every option at once: a taller window.
  await page.setViewportSize({ width: 1440, height: 1240 });
  await pic(sim, "simulator/options");
  await page.setViewportSize({ width: 1440, height: 810 });
  await mcs.mapsDrawn("sim");

  const map = mcs.group("Flight Map");
  const box = await map.boundingBox();
  await page.mouse.click(box.x + 330, box.y + 300, { button: "right" });
  await expect(mcs.openMenu().getByText("Set simulator start here")).toBeVisible();
  await pic(mcs.openMenu(), "simulator/start-here");
  await mcs.closeMenu();

  await sim.getByRole("button", { name: "Start", exact: true }).click();
  await expect(sim.getByRole("button", { name: "Restart", exact: true })).toBeVisible({ timeout: 90_000 });
  await takeOff(ctx, "sim");
  await mcs.screenContent("sim").getByText("Clear track", { exact: true }).click(); // an earlier run's
  await onItem(ctx, "sim", 2);
  await page.waitForTimeout(20_000); // climbing past the shore
  await mcs.mapsDrawn("sim");
  await pic(page, "simulator/overview");
  await stop.click();
  await expect(sim.getByRole("button", { name: "Start", exact: true })).toBeVisible();
};
