// Pictures for "Screens, panels and windows" (site/docs/guide/layout.md).
export default async ({ mcs, page, pic, expect }) => {
  const box = async (locator) => (await locator.boundingBox()) ?? Promise.reject(new Error("not shown"));

  // A tab held over the map's right edge, and the screen once it is dropped there.
  await mcs.screen("data");
  await mcs.mapsDrawn("data");
  // The simulator reports this PC's name after a load, on the HUD for 8 s (and in Messages, not shown here).
  await page.waitForTimeout(15_000);
  const tab = await box(mcs.tab("Actions"));
  const map = await box(mcs.screenContent("data").locator(".map-canvas:visible").first());
  const from = { x: tab.x + tab.width / 2, y: tab.y + tab.height / 2 };
  const drop = { x: map.x + map.width - 30, y: map.y + map.height / 2 };
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  // Always let go: a drag left open keeps every later click from the app.
  try {
    await page.mouse.move(drop.x - 200, drop.y, { steps: 15 });
    await page.mouse.move(drop.x, drop.y, { steps: 10 });
    await expect(page.locator(".dv-drop-target-selection:visible").first()).toBeVisible();
    await pic(page, "layout/drag");
  } finally {
    await page.mouse.up();
  }
  await expect(mcs.group("Actions").locator(".dv-tab")).toHaveCount(1);
  await mcs.tab("Quick").click();
  await page.mouse.move(720, 30);
  await mcs.mapsDrawn("data");
  await pic(page, "layout/overview");

  // The ▾ menu and a tab's menu.
  const menu = await mcs.windowMenu("HUD");
  await pic(menu, "layout/add-panel");
  await mcs.closeMenu();
  const tabMenu = await mcs.tabMenu("Flight Map");
  await pic(tabMenu, "layout/tab-menu");
  await mcs.closeMenu();

  // A pop-out window.
  const win = await mcs.popOut("Quick");
  await win.setViewportSize({ width: 560, height: 400 });
  await pic(win, "layout/pop-out");
  await win.close();
  await expect(mcs.tab("Quick")).toBeVisible();

  // The layout lock on.
  await page.locator(".lock-button").click();
  await expect(page.locator(".lock-button")).toHaveText("🔒");
  await page.mouse.move(720, 400);
  await pic(page, "layout/locked", { clip: { x: 520, y: 0, width: 920, height: 130 } });
  await page.locator(".lock-button").click();

  // The + menu, for a screen of one's own.
  await page.getByTitle("Add a screen", { exact: true }).click();
  await pic(mcs.openMenu(), "layout/new-screen");
  await mcs.closeMenu();
};
