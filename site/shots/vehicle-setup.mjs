// Pictures for "Vehicle setup" (site/docs/guide/vehicle-setup.md), with the simulated copter:
//   node site/shots/app.mjs start <slot> <dir> copter
//   node site/shots/run.mjs --reset <slot> site/shots/vehicle-setup.mjs
//
// The OSD's settings only appear after a restart. The first run on a new scratch folder turns the
// OSD on and stops; start the app and simulator again (the simulator keeps it), then run it again.
export default async ({ mcs, page, pic, expect }) => {
  const vehicle = mcs.screenContent("vehicle");
  const main = vehicle.locator(".setup-main");
  const open = async (name) => {
    await vehicle.locator(".setup-nav").getByRole("button", { name }).first().click();
    await expect(main.getByRole("heading", { level: 2, name })).toBeVisible();
    await expect(main.getByText("Reading parameters")).toHaveCount(0, { timeout: 60_000 });
  };
  /** Pick `value` for a parameter and wait until the vehicle has it. */
  const choose = async (param, value) => {
    await main.getByLabel(param, { exact: true }).first().selectOption(value);
    await expect(main.locator(".pending")).toHaveCount(0);
  };
  const type = async (param, value) => {
    const box = main.getByLabel(param, { exact: true }).first();
    await box.fill(value);
    await box.press("Enter");
    await expect(main.locator(".pending")).toHaveCount(0);
  };

  await mcs.screen("vehicle");
  await open("OSD");
  const osd = main.getByLabel("OSD_TYPE", { exact: true });
  if (!(await osd.count())) await main.getByRole("button", { name: "Refresh Params" }).click();
  await expect(osd).toBeEnabled({ timeout: 60_000 });
  if ((await osd.inputValue()) === "0") {
    await choose("OSD_TYPE", "5"); // MSP DisplayPort: only its settings are used here
    throw new Error("the OSD is on now: start the app and simulator again (app.mjs start), then this script");
  }
  await main.locator('.osd-item[data-item="ALTITUDE"]').click();
  await page.setViewportSize({ width: 1440, height: 940 }); // the whole editor, with its caption
  await pic(main.locator(".setup-section").filter({ has: page.locator(".osd-editor") }), "vehicle-setup/osd");
  await page.setViewportSize({ width: 1440, height: 810 });

  await open("Servo Output");
  await expect(main.locator(".servo-table")).toBeVisible();
  const table = await main.boundingBox();
  await pic(page, "vehicle-setup/servo-output", { clip: { x: table.x, y: table.y, width: 1130, height: 330 } });

  await open("Battery Monitor");
  await type("BATT_CRT_VOLT", "10.2");
  await choose("BATT_FS_LOW_ACT", "2");
  await choose("BATT_FS_CRT_ACT", "1");
  await main.getByLabel("Measured voltage").fill("12.45");
  await pic(main.locator(".batt-card").first(), "vehicle-setup/battery");

  await open("Failsafes");
  await choose("FS_GCS_ENABLE", "1");
  await main.locator(".setup-scroll").evaluate((e) => e.scrollTo(0, 0));
  const flow = main.locator(".fs-flow-section");
  await expect(flow.locator('[data-lane="gcs"]')).not.toHaveClass(/off/);
  await pic(flow, "vehicle-setup/failsafes");
  await main.getByLabel("Seconds since the link was lost").fill("6");
  await pic(flow, "vehicle-setup/failsafes-rehearsal");

  await open("Motor Test");
  await main.getByRole("spinbutton", { name: "Duration" }).fill("15");
  await main.getByRole("button", { name: "Spin A (Motor 3)" }).click();
  await main.getByRole("button", { name: "Spin A? Props off?" }).click();
  await expect(main.locator(".motor-status")).toContainText("Spinning A");
  const box = await main.boundingBox();
  await pic(page, "vehicle-setup/motor-test", { clip: { ...box, height: 660 } });
  await main.getByRole("button", { name: "Stop" }).click();
  await expect(main.locator(".motor-status")).toBeEmpty();
};
