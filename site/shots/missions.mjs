// Pictures for "Missions" (site/docs/guide/missions.md): a plane's mission from takeoff to landing at
// Meigs Field, built in the editor, then written to the simulator and read back (the box on the map is
// "Maps"' picture: maps/plan-status). app.mjs start <slot> <dir> plane.
const FIELD = { lat: 41.8584, lon: -87.6083 };
const at = (north, east) => ({
  lat: (FIELD.lat + north / 111320).toFixed(6),
  lon: (FIELD.lon + east / (111320 * Math.cos((FIELD.lat * Math.PI) / 180))).toFixed(6),
});
/** Command, place (m north and east of the field), then column: value. */
const ITEMS = [
  { cmd: "TAKEOFF", alt: 60, takeoffPitch: 12 },
  { cmd: "WAYPOINT", to: at(700, 150), alt: 100 },
  { cmd: "WAYPOINT", to: at(500, 900), alt: 120 },
  { cmd: "LOITER_TURNS", to: at(-500, 1000), alt: 120, turns: 2, radius: 120, exitTangent: 1 },
  { cmd: "DO_JUMP", jumpTo: 2, repeat: 1 },
  { cmd: "WAYPOINT", to: at(-1400, 500), alt: 80 },
  { cmd: "WAYPOINT", to: at(-1150, 0), alt: 60 },
  { cmd: "LAND", to: at(-50, 0), alt: 0 },
];

export default async ({ mcs, page, pic, expect }) => {
  const table = page.locator(".wp-table-panel:visible").first();
  const map = mcs.screenContent("plan").locator(".map-canvas:visible").first();
  const button = (name) => table.getByRole("button", { name, exact: true });
  const mode = (name) => table.getByRole("tab", { name }).click();
  const row = (n) => table.locator("tbody tr").nth(n); // 0 = home
  const type = async (n, col, value) => {
    const cell = row(n).locator(`td[data-col="${col}"]`);
    if (await cell.locator("select").count()) return cell.locator("select").selectOption(String(value));
    const input = cell.locator("input");
    await input.fill(String(value));
    await input.press("Enter");
  };
  /** Click the map at fractions of its size. */
  const click = async (fx, fy, opts) => {
    const b = await map.boundingBox();
    await page.mouse.click(b.x + b.width * fx, b.y + b.height * fy, opts);
  };

  await mcs.screen("plan");
  await page.setViewportSize({ width: 1440, height: 810 });
  // The plan is kept between runs, and an empty one takes the vehicle's lists shortly after it
  // connects: once those are in, start from an empty one.
  await expect(table.getByRole("button", { name: /Read/ })).toBeEnabled({ timeout: 90_000 });
  await page.waitForTimeout(6000);
  for (const name of ["Rally", "Fence", "Command"]) {
    await mode(name);
    await page.waitForTimeout(300); // Clear is this list's now
    if (await button("Clear").isEnabled()) {
      await button("Clear").click();
      await table.getByRole("button", { name: /^Confirm/ }).click();
      await expect(button("Clear")).toBeDisabled();
    }
  }
  await expect(button("Use vehicle home")).toBeEnabled({ timeout: 90_000 });
  await button("Use vehicle home").click();

  await expect(table.locator("tbody tr")).toHaveCount(1);

  // The mission: a click on the map for each item, then its command and values in the table.
  for (const [i, it] of ITEMS.entries()) {
    await click(0.6 + i * 0.03, 0.2);
    await expect(row(i + 1)).toBeVisible();
    await row(i + 1)
      .locator('td[data-col="command"] select')
      .selectOption({ label: it.cmd });
    if (it.to) {
      await type(i + 1, "lat", it.to.lat);
      await type(i + 1, "lon", it.to.lon);
    }
    for (const [col, value] of Object.entries(it)) if (col !== "cmd" && col !== "to") await type(i + 1, col, value);
  }
  const plan = mcs.screenContent("plan");
  await plan.getByRole("button", { name: "Waypoint", exact: true }).click(); // the tool put down
  const fit = async () => {
    await plan.getByRole("button", { name: "Fit", exact: true }).click();
    await page.mouse.move(5, 300);
    await page.waitForTimeout(700); // the zoom's animation
    await mcs.mapsDrawn("plan");
  };
  /** A leg or marker `n` on the map. */
  const marker = (n) => plan.locator(".maplibregl-marker:visible").filter({ hasText: new RegExp(`^\\s*${n}\\s*$`) });
  const drag = async (x, y, x2, y2) => {
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move((x + x2) / 2, (y + y2) / 2, { steps: 4 });
    await page.mouse.move(x2, y2, { steps: 4 });
    await page.mouse.up();
  };

  await page.setViewportSize({ width: 1440, height: 1000 });
  await fit();
  await row(3).locator('td[data-col="idx"]').click();
  await pic(page, "missions/overview");

  // The table's two halves, in a panel wide enough for each.
  await page.setViewportSize({ width: 1900, height: 1040 });
  await page.waitForTimeout(700);
  const b = await table.boundingBox();
  await drag(b.x + b.width, b.y + 200, 1480, b.y + 200);
  await page.waitForTimeout(500);
  const scroll = table.locator(".wp-table-scroll");
  /** The table from column `from` to column `to` (or the panel's end), header to last row. */
  const columns = async (name, from, to) => {
    await scroll.evaluate((el, left) => (el.scrollLeft = left ? 0 : el.scrollWidth), from === "idx");
    await scroll.evaluate((el) => (el.scrollTop = 0));
    await page.waitForTimeout(300);
    const head = (c) => table.locator(`th[data-col="${c}"]`).boundingBox();
    const [l, r, t] = [await head(from), to ? await head(to) : null, await scroll.boundingBox()];
    const end = r ? r.x + r.width : t.x + t.width - 12;
    const last = await table.locator("tbody tr").last().boundingBox();
    const bottom = Math.min(last.y + last.height, t.y + t.height - 14);
    await pic(page, name, { clip: { x: l.x, y: t.y, width: end - l.x, height: bottom - t.y } });
  };
  await columns("missions/columns", "idx", "abortAlt");
  await row(3).locator('td[data-col="alt"] .lock-btn').click();
  await row(4).locator('td[data-col="bearing"] .lock-btn').click();
  await page.mouse.move(5, 300);
  await columns("missions/legs", "lat");
  await table.getByRole("button", { name: /Undo/ }).click();
  await table.getByRole("button", { name: /Undo/ }).click();

  // Several rows edited together.
  await row(2).locator('td[data-col="alt"] input').click();
  await row(3)
    .locator('td[data-col="alt"] input')
    .click({ modifiers: ["Control"] });
  await row(6)
    .locator('td[data-col="alt"] input')
    .click({ modifiers: ["Control"] });
  await row(3).locator('td[data-col="alt"] input').click();
  await page.keyboard.type("110");
  await page.mouse.move(5, 300);
  await columns("missions/multi-edit", "lat", "frame");
  await page.keyboard.press("Escape");

  // A value no column shows: the +1 badge.
  const raw = table.getByRole("checkbox", { name: /Raw/ });
  await raw.check();
  await type(3, "P4", 45);
  await raw.uncheck();
  await expect(row(3).locator(".hidden-badge")).toHaveText("+1");
  await row(5).locator('td[data-col="idx"]').click();
  await page.mouse.move(5, 300);
  await columns("missions/badge", "idx", "repeat");
  await table.getByRole("button", { name: /Undo/ }).click();

  // The panels as they were.
  const w = await table.boundingBox();
  await drag(w.x + w.width, w.y + 200, 950, w.y + 200);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.waitForTimeout(700);
  // A leg's menu.
  await fit();
  const [m2, m3] = [await marker(2).boundingBox(), await marker(3).boundingBox()];
  await page.mouse.click((m2.x + m3.x + m2.width) / 2, (m2.y + m3.y + m2.height) / 2, { button: "right" });
  await expect(mcs.openMenu()).toContainText("Lock distance");
  const mb = await mcs.openMenu().boundingBox();
  await pic(page, "missions/leg-menu", { clip: { x: mb.x - 180, y: mb.y - 60, width: mb.width + 230, height: mb.height + 80 } });
  await mcs.closeMenu();

  // The ground check: waypoint 3 moved over downtown, too low.
  await page.mouse.move(5, 300);
  await type(3, "lat", at(1900, -1500).lat);
  await type(3, "lon", at(1900, -1500).lon);
  await type(3, "alt", 30);
  await fit();
  const graph = mcs.group("Mission Graph");
  await graph.locator("select").first().selectOption({ label: "Altitude and terrain" });
  await expect(graph.locator(".graph-ground-mark").first()).toBeVisible({ timeout: 60_000 });
  await expect(graph.locator(".graph-status")).toHaveText("", { timeout: 60_000 });
  await row(3).locator('td[data-col="alt"]').scrollIntoViewIfNeeded();
  await pic(page, "missions/terrain-check", { clip: { x: 0, y: 62, width: 1440, height: 938 } });
  await table.getByRole("button", { name: /Undo/ }).click();
  await table.getByRole("button", { name: /Undo/ }).click();
  await table.getByRole("button", { name: /Undo/ }).click();
  await graph.locator("select").first().selectOption({ label: "Height above terrain" });

  // Written to the vehicle, so nothing is left unsaved.
  await table.getByRole("button", { name: /Write$/ }).click();
  await expect(table.locator(".pill")).toHaveCount(0, { timeout: 30_000 });

  // Read back: the same mission. First with home where the vehicle's is, then with the plan's moved
  // (its altitude last: a home moved takes the ground's height there).
  const read = table.getByRole("button", { name: /Read/ });
  const toast = page.locator(".toast");
  await read.click();
  await expect(toast).toHaveText("The mission on the vehicle is identical: no changes. Home matches.", { timeout: 30_000 });
  await toast.click(); // closes it
  const home = await row(0).locator('td[data-col="alt"] input').inputValue();
  await type(0, "lat", at(-220, 0).lat);
  await page.waitForTimeout(3000);
  await type(0, "alt", Math.round(Number(home) - 15));
  const layers = plan.getByRole("button", { name: "Layers", exact: true });
  await layers.click();
  await page.locator(".map-layers-panel").getByRole("region", { name: "On vehicle" }).getByRole("checkbox", { name: "Mission" }).check();
  await layers.click();
  await expect(plan.locator(".legend-note.warn")).toContainText("higher");
  await expect(plan.locator(".map-lists-legend")).toContainText("Plan matches vehicle");
  await page.mouse.move(5, 300);
  const box = await plan.locator(".map-lists-legend").boundingBox();
  await pic(page, "maps/plan-status", { clip: { x: box.x - 8, y: box.y - 12, width: box.width + 120, height: box.height + 24 } });
  await read.click();
  await expect(toast).toContainText("15 m higher", { timeout: 30_000 });
  const tb = await toast.boundingBox();
  await pic(page, "missions/read-check", { clip: { x: tb.x - 20, y: tb.y - 14, width: tb.width + 40, height: tb.height + 28 } });
  await button("Use vehicle home").click();
  await expect(plan.locator(".legend-note").last()).toHaveText("Home matches");
};
