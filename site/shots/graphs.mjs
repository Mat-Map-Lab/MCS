// "Graphs and link quality": live graphs of the simulated plane flying its mission.
import { clipOf, flying, simParams } from "./maps.mjs";

export default async (t) => {
  const { mcs, page, pic, expect } = t;
  await flying(t);
  const data = mcs.screenContent("data");
  const add = async (name, beside) => {
    await (await mcs.windowMenu(beside)).locator(".module-row", { has: page.getByText(name, { exact: true }) }).click();
    await expect(mcs.tab(name).first()).toBeVisible();
  };
  const shown = async (name, title) => pic(page, name, await clipOf(mcs, title));

  // The add-panel menu.
  const menu = await mcs.windowMenu("Flight Map");
  await pic(menu, "graphs/add-panel");
  await mcs.closeMenu();

  // Moved beside the map, where there is room (one Gyro / Accel per screen).
  await add("Data Graph", "Flight Map");
  await data.getByLabel("Show a set").last().selectOption({ label: "Airspeed, target and throttle" });
  await data.getByLabel("Time shown").last().selectOption({ label: "60 s" });
  await page.waitForTimeout(62_000);
  await shown("graphs/data-graph", "Flight Map");
  await data.getByLabel("Show a set").last().selectOption({ label: "Roll and demanded roll" });
  await data.getByRole("button", { name: "Values", exact: false }).last().click();
  await data.getByLabel("Find a source").fill("roll");
  await page.waitForTimeout(45_000);
  await shown("graphs/values", "Flight Map");
  await data.getByRole("button", { name: "Done", exact: true }).click();

  await add("Gyro / Accel", "Flight Map");
  await page.waitForTimeout(32_000);
  await shown("graphs/gyro-accel", "Gyro / Accel");

  await add("Vibration (m/s²)", "Flight Map");
  // Some vibration for the picture, then none again.
  const shake = (n) => simParams(mcs.cdpPort - 9340, { SIM_ACC1_RND: n, SIM_VIB_FREQ_X: 2 * n, SIM_VIB_FREQ_Y: 1.5 * n, SIM_VIB_FREQ_Z: 3 * n });
  await shake(20);
  await page.waitForTimeout(8000);
  const box = await data.locator(".detail-panel:visible").boundingBox();
  await pic(page, "graphs/vibration", { clip: { ...box, height: 130 } });
  await shake(0);

  await add("Link Stats", "Flight Map");
  await page.waitForTimeout(65_000);
  await shown("graphs/link-stats", "Link Stats");

  await mcs.screen("plan");
  const graph = mcs.screenContent("plan").locator(".graph-panel");
  await graph.locator("select").selectOption({ label: "Altitude and terrain" });
  await expect(graph.getByText("Looking up terrain…")).toHaveCount(0, { timeout: 30_000 });
  await pic(graph, "graphs/mission-graph");
};
