// Getting started. A simulated plane (app.mjs start <slot> <dir> plane). Disconnects at the end,
// which ends the simulator: start both again before the next script.
import { ready } from "./flight.mjs";

export default async (ctx) => {
  const { mcs, page, pic, expect } = ctx;
  await ready(ctx);
  await mcs.tab("Quick").click();
  await mcs.mapsDrawn("data");
  await pic(page, "getting-started/connected");

  // Before a simulator runs from here: the whole Simulator panel.
  await mcs.screen("sim");
  await pic(mcs.group("Simulator"), "getting-started/simulator");

  await mcs.screen("data");
  await mcs.disconnect();
  await mcs.connection().locator(".conn-portnum").fill("5760");
  await mcs.connection().locator(".conn-portnum").blur();
  await expect(mcs.connection().locator(".conn-vehicle")).toContainText("No vehicle");
  await page.mouse.move(700, 700);
  await pic(mcs.connection(), "getting-started/connect");
};
