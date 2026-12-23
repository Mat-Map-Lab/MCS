// The Actions tab. A fresh simulated plane on the ground (app.mjs start <slot> <dir> plane): the
// script writes a short mission, takes off and flies it, then sends the plane somewhere else.
import { ready, setMode, takeOff, top } from "./flight.mjs";

export default async (ctx) => {
  const { mcs, page, pic, expect } = ctx;
  await ready(ctx);

  // Arm asks: the first click only.
  await mcs.tab("Actions").click();
  const grid = page.locator(".act-grid:visible");
  await expect(grid.getByRole("button", { name: "Arm", exact: true })).toBeVisible();
  await expect(page.locator(".act-arm:visible")).toBeVisible();
  await grid.getByRole("button", { name: "Arm", exact: true }).click();
  await page.mouse.move(700, 700);
  await pic(page, "actions/confirm-arm", { ...(await top(grid, 78)), settleMs: 0 });

  // A mission over the lake, east of the field.
  await mcs.screen("plan");
  await mcs.mapsDrawn("plan");
  const plan = mcs.screenContent("plan");
  const clear = plan.getByRole("button", { name: "Clear", exact: true });
  if (await clear.isEnabled()) await mcs.confirmTwice("Clear");
  const planMap = plan.locator(".map-canvas:visible");
  for (const [x, y] of [
    [800, 60],
    [1000, 120],
    [1000, 280],
    [800, 330],
  ])
    await planMap.click({ position: { x, y } });
  await expect(plan.getByText("4 items")).toBeVisible();
  await plan.getByRole("button", { name: /Write$/ }).click();
  await mcs.screen("data");
  await mcs.tab("Actions").click();
  await expect(page.locator(".act-wpPick:visible select")).toBeEnabled({ timeout: 20_000 });

  await takeOff(ctx);
  await setMode(ctx, "Auto");
  await page.waitForTimeout(15_000); // on its way to the first waypoint
  await mcs.mapsDrawn("data");
  await page.mouse.move(700, 640);
  // Taller, so the tab's rows have their full height.
  await page.setViewportSize({ width: 1440, height: 1000 });
  await pic(mcs.group("Actions"), "actions/tab");
  await page.setViewportSize({ width: 1440, height: 810 });

  // Right-click on the map: Fly To Here, and its altitude window.
  const map = mcs.screenContent("data").locator(".map-canvas:visible");
  const follow = page.getByRole("button", { name: "Follow" }).locator("visible=true");
  await follow.click(); // the map stands still
  await mcs.mapsDrawn("data");
  await map.click({ button: "right", position: { x: 420, y: 560 } });
  await expect(mcs.openMenu()).toBeVisible();
  await pic(mcs.openMenu(), "actions/map-menu");
  await mcs.openMenu().getByRole("menuitem", { name: "Fly To Here Alt…" }).click();
  const ask = page.getByRole("dialog", { name: "Fly To Here Alt" });
  await ask.getByLabel("Altitude", { exact: true }).fill("80");
  await pic(ask, "actions/fly-to-alt");
  await ask.getByRole("button", { name: "Fly", exact: true }).click();
  await mcs.tab("Actions").click();
  await expect(page.locator(".act-grid:visible span.act-heading", { hasText: /flight mode/i })).toContainText("Guided", { timeout: 10_000 });
  await page.waitForTimeout(25_000);
  await page.mouse.move(700, 640);
  await pic(page, "actions/guided");

  // How each risky button asks.
  await mcs.settingsPage("Confirmations");
  await pic(page, "actions/confirmations");
};
