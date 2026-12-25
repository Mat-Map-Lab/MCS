// Pictures for "3D view" (site/docs/guide/view-3d.md): a route past downtown Chicago in 3D, its
// antenna line of sight, and the plane flying it. app.mjs start <slot> <dir> plane;
// start it again before taking these again, as the plane ends in the air.
const FIELD = { lat: 41.8584, lon: -87.6083 };
const at = (north, east) => ({
  lat: (FIELD.lat + north / 111320).toFixed(6),
  lon: (FIELD.lon + east / (111320 * Math.cos((FIELD.lat * Math.PI) / 180))).toFixed(6),
});
/** Out along the lake front, inland behind the tall buildings, and back. */
const ROUTE = [
  { cmd: "TAKEOFF", alt: 60 },
  { to: at(700, 200), alt: 120 },
  { to: at(2600, 300), alt: 150 },
  { to: at(2600, -2000), alt: 150 },
  { to: at(900, -2000), alt: 150 },
  { to: at(300, 500), alt: 100 },
  { cmd: "LAND", to: at(-50, 0), alt: 0 },
];

export default async ({ mcs, page, pic, expect }) => {
  const plan = mcs.screenContent("plan");
  const table = page.locator(".wp-table-panel:visible").first();
  const map = plan.locator(".map-canvas:visible").first();
  const button = (name) => table.getByRole("button", { name, exact: true });
  const tool = (name) => plan.getByRole("button", { name, exact: true }).first().click();
  const mode = async (name) => {
    await table.getByRole("tab", { name }).click();
    await page.waitForTimeout(300); // Clear is this list's now
  };
  const point = async (fx, fy) => {
    const b = await map.boundingBox();
    return [b.x + b.width * fx, b.y + b.height * fy];
  };
  const click = async (fx, fy, opts) => page.mouse.click(...(await point(fx, fy)), opts);
  const away = () => page.mouse.move(5, 300);
  await mcs.screen("plan");
  await page.setViewportSize({ width: 1440, height: 1000 });
  await expect(table.getByRole("button", { name: /Read/ })).toBeEnabled({ timeout: 90_000 });
  await page.waitForTimeout(6000);
  for (const name of ["Rally", "Fence", "Command"]) {
    await mode(name);
    if (await button("Clear").isEnabled()) {
      await button("Clear").click();
      await table.getByRole("button", { name: /^Confirm/ }).click();
      await expect(button("Clear")).toBeDisabled();
    }
  }
  await expect(button("Use vehicle home")).toBeEnabled({ timeout: 90_000 });
  await button("Use vehicle home").click();
  // A route past downtown in 3D.
  for (const [i, it] of ROUTE.entries()) {
    await click(0.4 + i * 0.05, 0.2);
    const row = table.locator("tbody tr").nth(i + 1);
    await expect(row).toBeVisible();
    await row.locator('td[data-col="command"] select').selectOption({ label: it.cmd ?? "WAYPOINT" });
    const cells = { ...(it.to ?? {}), alt: it.alt };
    for (const [col, value] of Object.entries(cells)) {
      const input = row.locator(`td[data-col="${col}"] input`);
      await input.fill(String(value));
      await input.press("Enter");
    }
  }
  await tool("Waypoint");
  // Written, so the vehicle's old mission isn't drawn beside it.
  await table.getByRole("button", { name: /Write$/ }).click();
  await expect(table.locator(".pill")).toHaveCount(0, { timeout: 30_000 });
  await tool("3D");
  await expect(plan.getByRole("button", { name: "Orbit", exact: true })).toBeVisible();
  const layers = page.locator(".map-layers-panel");
  await tool("Layers");
  await layers.getByLabel("Ground").selectOption({ label: "Map" });
  await layers.getByLabel("Exaggeration").selectOption({ label: "1×" });
  await tool("Layers");
  await tool("Fit");
  await page.waitForTimeout(15_000); // the ground's tiles: nothing in the page tells when they're in
  await pic(page, "view-3d/overview");

  // A waypoint's altitude changed with a drag, caught before the button is let go.
  const marker = plan
    .locator(".wp-marker:visible")
    .filter({ hasText: /^\s*3\s*$/ })
    .first();
  const m = await marker.boundingBox();
  await page.keyboard.down("Shift");
  await page.mouse.move(m.x + m.width / 2, m.y + m.height / 2);
  await page.mouse.down();
  await page.mouse.move(m.x + m.width / 2, m.y + m.height / 2 - 25, { steps: 8 });
  await page.waitForTimeout(500);
  await pic(page, "view-3d/altitude", { clip: { x: m.x - 330, y: m.y - 130, width: 560, height: 340 } });
  await page.mouse.up();
  await page.keyboard.up("Shift");
  await mode("Command");
  const alt = table.locator("tbody tr").nth(3).locator('td[data-col="alt"] input');
  await alt.fill("150");
  await alt.press("Enter");

  const turn = async (dx, dy) => {
    const [x, y] = await point(0.6, 0.6);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 8 });
    await page.mouse.up();
  };
  await turn(110, 0);
  await page.waitForTimeout(8000);
  await mode("GCS");
  await tool("Layers");
  await layers.getByLabel("Antenna LOS").check();
  await tool("Layers");
  await away();
  await expect(table.getByText("Obstructed").first()).toBeVisible({ timeout: 60_000 });
  await page.waitForTimeout(3000);
  await pic(page, "view-3d/antenna-los");
  await tool("Layers");
  await layers.getByLabel("Antenna LOS").uncheck();
  await tool("Layers");
  await tool("3D");

  // The plane flying it, from behind.
  await mcs.screen("data");
  await mcs.tab("Actions").click();
  const actions = mcs.group("Actions");
  await actions.getByRole("button", { name: "Auto", exact: true }).click();
  await actions.getByRole("button", { name: "Arm", exact: true }).click();
  await actions.getByRole("button", { name: /^Confirm Arm/ }).click();
  await expect(actions.getByRole("button", { name: /Disarm/ })).toBeVisible({ timeout: 30_000 });
  const flight = mcs.screenContent("data");
  await flight.getByRole("button", { name: "3D", exact: true }).click();
  await flight.getByRole("button", { name: "Chase", exact: true }).click();
  await expect(actions.getByText(/current: 3 - /i)).toBeVisible({ timeout: 90_000 });
  await page.waitForTimeout(12_000);
  await pic(flight.locator(".map-canvas:visible").first(), "view-3d/chase");
  await flight.getByRole("button", { name: "Orbit", exact: true }).click();
  await flight.getByRole("button", { name: "3D", exact: true }).click();
};
