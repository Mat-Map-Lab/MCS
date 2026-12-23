// The screens and the top bar, for "A tour of MCS". A simulated plane, ready to fly (app.mjs start
// <slot> <dir> plane).
import { ready } from "./flight.mjs";

export default async (ctx) => {
  const { mcs, page, pic, expect } = ctx;
  await ready(ctx);
  await mcs.tab("Quick").click();
  for (const [id, name] of [
    ["data", "flight"],
    ["plan", "mission"],
    ["vehicle", "vehicle"],
    ["logReview", "review"],
    ["sim", "simulate"],
    ["system", "settings"],
  ]) {
    await mcs.screen(id);
    if (["data", "plan", "sim"].includes(id)) await mcs.mapsDrawn(id);
    await pic(page, `overview/${name}`);
  }

  // The top bar's right end, and the network state's menu.
  await mcs.screen("data");
  await mcs.mapsDrawn("data");
  await pic(page.locator("header.topbar"), "overview/top-bar");
  await page.locator(".net-button").click();
  await expect(page.locator(".net-menu")).toBeVisible();
  await page.mouse.move(700, 700);
  await pic(page.locator(".net-menu"), "overview/network");
  await page.locator(".net-button").click();
};
