// Pictures for "Buttons and logic functions" (site/docs/guide/logic.md): the page's own example,
// flown. Needs the simulated plane on the ground: start the app again (app.mjs) before each run.
export default async ({ mcs, page, pic, expect }) => {
  const content = mcs.screenContent("system");

  // Functions and buttons are kept apart from the settings --reset clears: an earlier run's go here.
  for (const name of ["Logic Functions", "Buttons & Switches"]) {
    await mcs.settingsPage(name);
    const items = content.locator(".logic-list-item");
    for (let n = await items.count(); n > 0; n--) {
      const head = content.locator(".logic-rule-head");
      await head.getByRole("button", { name: "Delete", exact: true }).click();
      await head.getByRole("button", { name: "Delete it?", exact: true }).click();
      await expect(items).toHaveCount(n - 1);
    }
  }

  // The example logic function.
  await mcs.settingsPage("Logic Functions");
  await content.getByRole("button", { name: /^＋ New$/ }).click();
  await content.locator(".logic-name").fill("Above 40 m");
  const addCondition = content.locator(".logic-conditions > select.logic-input").last();
  await addCondition.selectOption({ label: "Armed" });
  await addCondition.selectOption({ label: "Altitude" });
  const altitude = content.locator(".logic-conditions .logic-row").nth(1);
  await altitude.locator("select").nth(1).selectOption("gt");
  await altitude.locator(".logic-values input").fill("40");
  await altitude.locator(".logic-values input").press("Enter");
  const addAction = content.locator(".logic-actions select.logic-add");
  await addAction.selectOption({ label: "Show text on the HUD" });
  await content.locator('.logic-actions .logic-row input[type="text"]').first().fill("ABOVE 40 M");
  await addAction.selectOption({ label: "Play a sound" });
  await expect(content.locator(".logic-summary")).toContainText("40 m");
  await pic(page, "logic/function");

  // The vehicle command added to it.
  await addAction.selectOption({ label: "Change flight mode" });
  const mode = content.locator(".logic-actions .logic-row.vehicle");
  await mode.locator(".logic-param select").selectOption("loiter");
  await expect(mode.getByText("asks first")).toBeVisible();

  // A button of one's own.
  await mcs.settingsPage("Buttons & Switches");
  await content.locator(".logic-list-buttons").getByRole("button", { name: "Button" }).click();
  await content.locator(".logic-name").fill("Loiter here");
  await content.locator("select.logic-add").selectOption({ label: "Change flight mode" });
  await content.locator(".logic-actions .logic-param select").selectOption("loiter");
  await pic(page, "logic/button");

  // Onto the Actions tab from the bank.
  await mcs.settingsPage("Actions tab");
  const bank = content.locator(".act-bank");
  const own = bank.getByText("Loiter here", { exact: true });
  await own.scrollIntoViewIfNeeded();
  await own.dblclick();
  await expect(content.locator(".act-detail .detail-title")).toHaveText("Loiter here");
  await content.locator(".act-presets").evaluate((el) => el.scrollIntoView({ block: "start" }));
  await pic(page, "logic/actions-tab");

  await mcs.settingsPage("Confirmations");
  await pic(page, "logic/confirmations");

  // Take off, and the function goes active on the way up.
  await mcs.screen("data");
  await mcs.tab("Actions").click();
  const actions = mcs.group("Actions");
  await actions
    .locator("select")
    .filter({ has: page.locator("option", { hasText: /^Takeoff$/i }) })
    .first()
    .selectOption({ label: "Takeoff" });
  await actions.getByRole("button", { name: "Set Mode" }).click();
  await mcs.confirmTwice("Arm");
  await expect(actions.getByRole("button", { name: "Disarm", exact: true })).toBeVisible();
  const ask = page.locator(".logic-ask");
  await expect(ask).toBeVisible({ timeout: 90_000 });
  await mcs.mapsDrawn("data");
  await pic(page, "logic/ask");
  await ask.getByRole("button", { name: "Send", exact: true }).click();
  await expect(ask).toHaveCount(0);
  await expect(actions.getByText(/CURRENT: LOITER/i)).toBeVisible();

  // The button and the function's light, in flight.
  await (await mcs.windowMenu("Actions")).getByRole("menuitem", { name: "Logic Controls" }).click();
  await expect(page.locator(".logic-panel-light.on:visible")).toHaveText(/Above 40 m/);
  await pic(page.locator(".logic-panel:visible"), "logic/controls-panel");
};
