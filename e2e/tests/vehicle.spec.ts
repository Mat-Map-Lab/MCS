// A vehicle on the link (the app, with the fake vehicle on 127.0.0.1): connecting, telemetry,
// a link going quiet, risky buttons, modes and messages. What MCS sent is checked on what the
// vehicle received, not on what the UI says it did.
import { test, expect } from "../driver/fixtures.ts";
import type { Mcs } from "../driver/mcs.ts";

const stale = (mcs: Mcs) => [mcs.page.locator(".hud-host").first(), mcs.page.locator(".quick-panel").first()];

test.describe("@full vehicle", () => {
  test.skip(({ target }) => target !== "app", "a fake vehicle: the desktop app only");

  test("connects over UDP; the readouts follow the vehicle", async ({ mcs, vehicle }) => {
    await mcs.screen("data");
    for (const el of stale(mcs)) await expect(el).toHaveAttribute("data-stale");
    await mcs.connectUdp(vehicle.port);
    for (const el of stale(mcs)) await expect(el).not.toHaveAttribute("data-stale");
    // Disarmed on the ground: 0 m; armed, it climbs to about 100 m and circles.
    await expect(mcs.quickValue("Altitude")).toHaveText(/^0(\.0)?$/);
    await mcs.tab("Actions").click();
    await mcs.confirmTwice("Arm");
    await mcs.tab("Quick").click();
    await expect.poll(async () => Number(await mcs.quickValue("Ground Speed").innerText()), { message: "flying at about 26 m/s" }).toBeGreaterThan(20);
  });

  test("a vehicle that goes quiet marks the readouts stale; they recover when it is back", async ({ mcs, vehicle }) => {
    await mcs.screen("data");
    await mcs.connectUdp(vehicle.port);
    await vehicle.stop();
    for (const el of stale(mcs)) await expect(el).toHaveAttribute("data-stale");
    await vehicle.start();
    for (const el of stale(mcs)) await expect(el).not.toHaveAttribute("data-stale");
  });

  test("Arm asks first: the first click sends nothing, the second arms", async ({ mcs, vehicle }) => {
    await mcs.screen("data");
    await mcs.connectUdp(vehicle.port);
    await mcs.tab("Actions").click();
    await mcs.page.getByRole("button", { name: "Arm", exact: true }).click();
    // It asks (its label changes) and has sent nothing.
    const confirm = mcs.page.getByRole("button", { name: "Confirm Arm?", exact: true });
    await expect(confirm).toBeVisible();
    await mcs.page.waitForTimeout(500);
    expect(vehicle.receivedMatching(/MAV_CMD_COMPONENT_ARM_DISARM/)).toEqual([]);
    await confirm.click();
    await expect.poll(() => vehicle.receivedMatching(/MAV_CMD_COMPONENT_ARM_DISARM/).length).toBe(1);
    expect(vehicle.receivedMatching(/MAV_CMD_COMPONENT_ARM_DISARM/)[0]).toMatch(/param1: 1\.0\b/);
    await expect(mcs.page.locator(".act-pill", { hasText: "ARMED" }).first()).toBeVisible();
  });

  test("a mode button sends the mode; the vehicle's heartbeat shows it", async ({ mcs, vehicle }) => {
    await mcs.screen("data");
    await mcs.connectUdp(vehicle.port);
    await mcs.tab("Actions").click();
    const loiter = mcs.page.getByRole("button", { name: "Loiter", exact: true });
    await loiter.click();
    // ArduPlane's LOITER is custom mode 12.
    await expect.poll(() => vehicle.receivedMatching(/MAV_CMD_DO_SET_MODE/).length).toBeGreaterThan(0);
    expect(vehicle.receivedMatching(/MAV_CMD_DO_SET_MODE/)[0]).toMatch(/param2: 12\.0\b/);
    await expect(loiter).toHaveClass(/\bactive\b/);
  });

  test("the vehicle's messages appear on the Messages tab", async ({ mcs, vehicle }) => {
    await mcs.screen("data");
    await mcs.connectUdp(vehicle.port);
    await mcs.tab("Messages").click();
    await expect(mcs.screenContent("data").getByText("MCS sim vehicle ready").first()).toBeVisible();
  });
});

test.describe("@full maps", () => {
  test.skip(({ target }) => target !== "app", "a tile server added in SETTINGS: the desktop app only");

  test("a tile server on SETTINGS > Online services draws the maps, with its attribution", async ({ mcs, tiles }) => {
    await mcs.mapsDrawn("data");
    expect(tiles.requests()).toBeGreaterThan(0);
    await expect(
      mcs
        .screenContent("data")
        .getByText(/© E2E tiles \d+/)
        .first(),
    ).toBeVisible();
  });
});

test.describe("@full rtk", () => {
  test.skip(({ target }) => target !== "app", "an NTRIP caster and a vehicle: the desktop app only");

  test("corrections from an NTRIP caster are counted and reach the vehicle", async ({ mcs, vehicle, ntrip }) => {
    await mcs.screen("data");
    await mcs.connectUdp(vehicle.port);
    await mcs.settingsPage("RTK / GPS Inject");
    const page = mcs.screenContent("system");
    await page.getByRole("button", { name: "NTRIP caster" }).click();
    const paste = page.getByLabel("Caster address to paste");
    await paste.fill(ntrip.url);
    await paste.press("Enter");
    await expect(page.getByLabel("Caster", { exact: true })).toHaveValue("127.0.0.1");
    await page.getByRole("button", { name: "Connect", exact: true }).click();
    await expect(page.getByRole("region", { name: "Corrections received" })).toContainText(/[1-9][\d,]* sent to the vehicle/);
    await expect.poll(() => vehicle.receivedMatching(/^GPS_RTCM_DATA/).length).toBeGreaterThan(0);
    await page.getByRole("button", { name: "Disconnect", exact: true }).click();
    await expect(page.getByRole("button", { name: "Connect", exact: true })).toBeVisible();
  });
});
