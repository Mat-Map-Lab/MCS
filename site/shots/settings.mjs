// Pictures for "Settings and profiles" (site/docs/guide/settings.md).
export default async ({ mcs, page, pic, expect }) => {
  const content = mcs.screenContent("system");
  await mcs.settingsPage("General");
  await pic(page, "settings/overview");

  const section = (title) => content.locator("section.system-section").filter({ has: page.getByRole("heading", { name: title, exact: true }) });
  const alerts = section("Spoken alerts");
  await alerts.getByRole("checkbox", { name: "Read out vehicle alerts" }).check();
  await alerts.scrollIntoViewIfNeeded();
  await pic(alerts, "settings/spoken-alerts");
  await alerts.getByRole("checkbox", { name: "Read out vehicle alerts" }).uncheck();

  // The light theme, on the screen it is made for.
  const theme = section("Theme");
  const pick = theme.locator(".theme-row select").first();
  await pick.selectOption({ label: "High Contrast (Sunlight)" });
  await mcs.screen("data");
  await mcs.mapsDrawn("data");
  // The simulator reports this PC's name after a load, on the HUD for 8 s.
  await page.waitForTimeout(15_000);
  await pic(page, "settings/sunlight");
  await mcs.settingsPage("General");
  await pick.selectOption({ label: "MCS Default" });

  await mcs.settingsPage("ADS-B traffic");
  await pic(content.locator(".adsb-editor"), "settings/adsb");

  await mcs.settingsPage("Profiles");
  await content.getByRole("button", { name: "Export current setup…" }).click();
  await pic(page.getByRole("dialog", { name: "Export current setup" }), "settings/profile-parts");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();

  // The Joystick panel, on an empty screen of its own. No game controller plugged in, so none is named.
  await page.getByTitle("Add a screen", { exact: true }).click();
  await mcs.openMenu().getByRole("menuitem", { name: "Empty", exact: true }).click();
  await mcs.closeMenu();
  await page.getByRole("button", { name: /Add panel/ }).click();
  await mcs.openMenu().getByRole("menuitem", { name: "Joystick" }).click();
  const panel = page.locator(".js-panel:visible");
  await expect(panel.getByText("RC_OVERRIDE_TIME")).toBeVisible();
  await expect(panel.locator(".js-range.muted").nth(3)).toBeVisible();
  await pic(page, "settings/joystick", { clip: { x: 0, y: 62, width: 1440, height: 560 } });
};
