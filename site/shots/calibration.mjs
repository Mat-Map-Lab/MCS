// Pictures for "Calibration" (site/docs/guide/calibration.md), with the simulated copter:
//   node site/shots/app.mjs start <slot> <dir> copter
//   node site/shots/run.mjs --reset <slot> site/shots/calibration.mjs
//
// The simulated vehicle can't be turned over, so no picture shows a finished accelerometer or
// compass calibration. Its transmitter can be moved (SITL takes stick positions on UDP).
// It ends with an accelerometer calibration waiting: start the app and simulator again afterwards.
import dgram from "node:dgram";

export default async ({ mcs, page, pic, expect }) => {
  const vehicle = mcs.screenContent("vehicle");
  const main = vehicle.locator(".setup-main");
  const section = (title) => main.locator(".setup-section").filter({ has: page.getByRole("heading", { name: title }) });
  const open = async (name) => {
    await vehicle.locator(".setup-nav").getByRole("button", { name }).first().click();
    await expect(main.getByRole("heading", { level: 2, name })).toBeVisible();
    await expect(main.getByText("Reading parameters")).toHaveCount(0, { timeout: 60_000 });
  };

  await mcs.screen("vehicle");
  await open("Preflight check");
  await expect(main.getByText("All pre-arm checks pass.")).toBeVisible({ timeout: 120_000 });
  // The position estimate settles a while after the other checks pass.
  await expect(main).toContainText(/✔\s*Horizontal position \(absolute\)/, { timeout: 120_000 });
  await pic(vehicle.locator(".setup-screen"), "calibration/preflight");

  await open("Compass");
  await pic(section(/^Compasses/), "calibration/compass-list");
  await main.getByRole("button", { name: "Start", exact: true }).click();
  await expect(main.locator(".magcal").first()).toContainText("Collecting");
  await expect(main.locator(".magcal-sections i.on").first()).toBeVisible();
  await pic(section("Onboard calibration"), "calibration/compass-running");
  await main.getByRole("button", { name: "Cancel", exact: true }).click();

  await open("Radio Calibration");
  // The simulator's transmitter: 8 channels, µs, on UDP 5501 + 10 × its instance (the slot).
  const radio = dgram.createSocket("udp4");
  const port = 5501 + 10 * (mcs.cdpPort - 9340);
  const REST = [1500, 1500, 1000, 1500, 1800, 1000, 1000, 1800];
  const sticks = async (ch) => {
    const packet = Buffer.alloc(16);
    ch.forEach((v, i) => packet.writeUInt16LE(v, i * 2));
    for (let i = 0; i < 10; i++) {
      await new Promise((done) => radio.send(packet, port, "127.0.0.1", done));
      await page.waitForTimeout(100);
    }
  };
  await main.getByRole("button", { name: "Calibrate Radio" }).click();
  await sticks([1105, 1102, 1000, 1101, 1100, 1100, 1100, 1100]);
  await sticks([1903, 1899, 1905, 1901, 1900, 1900, 1100, 1100]);
  await sticks([1502, 1499, 1000, 1501, 1800, 1100, 1100, 1100]);
  await main.getByRole("button", { name: "Next: center the sticks" }).click();
  await pic(main, "calibration/radio");
  await main.getByRole("button", { name: "Cancel", exact: true }).click();
  await sticks(REST);
  radio.close();

  await open("Accelerometer");
  await main.getByRole("button", { name: "Calibrate Accel" }).click();
  await expect(main.getByText("1 / 6: Level")).toBeVisible({ timeout: 60_000 });
  await expect(main.getByText("In position and still")).toBeVisible();
  await pic(section(/6 positions/), "calibration/accel");
};
