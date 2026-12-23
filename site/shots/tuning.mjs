// Pictures for "Tuning" (site/docs/guide/tuning.md), with the simulated copter flying east and west,
// so its roll loop has work to do:
//   node site/shots/app.mjs start <slot> <dir> copter
//   node site/shots/run.mjs --reset <slot> site/shots/tuning.mjs
export default async ({ mcs, page, pic, expect }) => {
  const vehicle = mcs.screenContent("vehicle");
  const main = vehicle.locator(".setup-main");
  const call = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, { sysid: 1, ...args }]);
  const open = async (name) => {
    await vehicle.locator(".setup-nav").getByRole("button", { name }).first().click();
    await expect(main.getByRole("heading", { level: 2, name })).toBeVisible();
  };

  await mcs.screen("vehicle");
  await open("Preflight check");
  await expect(main.getByText("All pre-arm checks pass.")).toBeVisible({ timeout: 120_000 });
  // Guided flight needs a position, which comes a while after the other checks pass.
  await expect(main).toContainText(/✔\s*Horizontal position \(absolute\)/, { timeout: 120_000 });

  // The vehicle asks before every change while armed: tick the loop first.
  await open("Tuning");
  const stream = main.getByRole("group", { name: "PID loops streamed" }).getByRole("checkbox", { name: "Roll rate" });
  await stream.check();
  await expect(main.locator(".pid-stream.pending")).toHaveCount(0);

  const GUIDED = 4;
  const RELATIVE_ALT = 3;
  const TAKEOFF = 22;
  await call("set_mode", { mode: GUIDED });
  await page.waitForTimeout(2000);
  await call("arm", { arm: true, force: false });
  await page.waitForTimeout(2000);
  await call("send_command", { command: TAKEOFF, params: [0, 0, 0, 0, 0, 0, 20] });
  await page.waitForTimeout(12_000); // the climb
  /** East, back west, then hold: a bank each way inside the last 10 s. */
  const weave = async () => {
    for (const lon of [-87.6073, -87.6093, -87.6083]) {
      await call("fly_to", { lat: 41.8584, lon, alt: 20, frame: RELATIVE_ALT });
      await page.waitForTimeout(3500);
    }
  };
  try {
    await main
      .getByRole("navigation", { name: "Tuning sections" })
      .getByRole("button", { name: /^Rate controllers/ })
      .click();
    await weave();
    await main.getByRole("button", { name: "Pause" }).click();
    await pic(vehicle.locator(".setup-screen"), "tuning/page");

    // Both panels on FLIGHT, side by side.
    await mcs.screen("data");
    for (const [host, panel] of [
      ["Quick", "PID Graph"],
      ["Flight Map", "PID Tuning"],
    ]) {
      const menu = await mcs.windowMenu(host);
      await menu.getByRole("menuitem", { name: new RegExp(`^${panel}`) }).click();
      await expect(mcs.tab(panel)).toBeVisible();
    }
    await mcs.group("PID Tuning").getByLabel("Tuning section").selectOption("ATC_rate");
    await weave();
    await mcs.group("PID Graph").getByRole("button", { name: "Pause" }).click();
    await pic(mcs.screenContent("data"), "tuning/panels");
  } finally {
    await call("rtl", {});
  }
};
