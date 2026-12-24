// Pictures for flying into a loiter on its circle: "Missions" (site/docs/guide/missions.md: a
// loiter with Entry tangent, and a LOITER_TO_ALT with a waypoint placed on its circle by hand) and
// "Surveys" (site/docs/guide/surveys.md: a racetrack along a bent line, and the same line as a
// figure 8). Meigs Field.
// app.mjs start <slot> <dir> plane.
const FIELD = { lat: 41.8584, lon: -87.6083 };
const M = 111320;
const KX = M * Math.cos((FIELD.lat * Math.PI) / 180);
/** A place `north` and `east` m from the field. */
const at = (north, east) => ({ lat: (FIELD.lat + north / M).toFixed(7), lon: (FIELD.lon + east / KX).toFixed(7) });

/** Where a leg from `p` touches a clockwise circle round `c` of radius `r` (m north / east): the
 *  waypoint to place by hand before a LOITER_TO_ALT. */
function edge([pn, pe], [cn, ce], r) {
  const [dx, dy] = [ce - pe, cn - pn];
  const a = Math.atan2(dy, dx) - Math.asin(-r / Math.hypot(dx, dy));
  return at(cn + r * Math.cos(a), ce - r * Math.sin(a));
}

const LTA_FROM = [-500, 1700];
const LTA = [-500, 500];
/** Command, place, then column: value. The LOITER_TURNS gets Entry tangent after. */
const ITEMS = [
  { cmd: "TAKEOFF", alt: 60 },
  { cmd: "WAYPOINT", to: at(900, -400), alt: 100 },
  { cmd: "LOITER_TURNS", to: at(700, 700), alt: 100, turns: 1, radius: 150, exitTangent: 1 },
  { cmd: "WAYPOINT", to: at(...LTA_FROM), alt: 100 },
  // Placed by hand on the circle's edge, at the loiter's altitude.
  { cmd: "WAYPOINT", to: edge(LTA_FROM, LTA, 150), alt: 100 },
  { cmd: "LOITER_TO_ALT", to: at(...LTA), alt: 250, radius: 150 },
];

export default async ({ mcs, page, pic, expect }) => {
  const plan = mcs.screenContent("plan");
  const table = page.locator(".wp-table-panel:visible").first();
  const map = plan.locator(".map-canvas:visible").first();
  const button = (name) => table.getByRole("button", { name, exact: true });
  const mode = async (name) => {
    await table.getByRole("tab", { name }).click();
    await page.waitForTimeout(300); // Clear is this list's now
  };
  const row = (n) => table.locator("tbody tr").nth(n); // 0 = home
  const type = async (n, col, value) => {
    const cell = row(n).locator(`td[data-col="${col}"]`);
    if (await cell.locator("select").count()) return cell.locator("select").selectOption(String(value));
    const input = cell.locator("input");
    await input.fill(String(value));
    await input.press("Enter");
  };
  const click = async (fx, fy) => {
    const b = await map.boundingBox();
    await page.mouse.click(b.x + b.width * fx, b.y + b.height * fy);
  };
  const fit = async () => {
    await plan.getByRole("button", { name: "Fit", exact: true }).click();
    await page.mouse.move(5, 300);
    await page.waitForTimeout(700); // the zoom's animation
    await mcs.mapsDrawn("plan");
  };
  /** A setting of the survey, by its label. */
  const setting = async (label, value) => {
    const box = table.locator(".survey-form > label", { hasText: label }).first().locator("xpath=following-sibling::*[1]");
    const input = (await box.evaluate((e) => e.tagName)) === "INPUT" ? box : box.locator("input").first();
    await input.fill(String(value));
    await input.press("Enter");
  };
  const clearAll = async () => {
    for (const name of ["Rally", "Fence", "Command"]) {
      await mode(name);
      if (await button("Clear").isEnabled()) {
        await button("Clear").click();
        await table.getByRole("button", { name: /^Confirm/ }).click();
        await expect(button("Clear")).toBeDisabled();
      }
    }
  };

  await mcs.screen("plan");
  await page.setViewportSize({ width: 1440, height: 1000 });
  // The plan is kept between runs, and an empty one takes the vehicle's lists shortly after it
  // connects: once those are in, start from an empty one.
  await expect(table.getByRole("button", { name: /Read/ })).toBeEnabled({ timeout: 90_000 });
  await page.waitForTimeout(6000);
  await clearAll();
  await expect(button("Use vehicle home")).toBeEnabled({ timeout: 90_000 });
  await button("Use vehicle home").click();
  await expect(table.locator("tbody tr")).toHaveCount(1);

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
  await plan.getByRole("button", { name: "Waypoint", exact: true }).click(); // the tool put down

  // Entry tangent on the LOITER_TURNS: its waypoint goes in before it, the row numbered 3–4.
  // The table shows the change at its next redraw (it is throttled): click, then wait for it.
  await row(3).locator('td[data-col="entryTangent"] input').click();
  await expect(row(3).locator('td[data-col="entryTangent"] input')).toBeChecked();
  await expect(row(3).locator('td[data-col="idx"]')).toContainText("3–4");
  await row(3).locator('td[data-col="idx"]').click();
  await fit();
  await pic(page, "missions/entry-tangent");

  // The LOITER_TO_ALT and the waypoint placed on its edge by hand (no Entry tangent box).
  await expect(row(6).locator('td[data-col="entryTangent"] input')).toHaveCount(0);
  await row(5).locator('td[data-col="idx"]').click();
  await page.mouse.move(5, 300);
  await mcs.mapsDrawn("plan");
  await pic(page, "missions/loiter-to-alt-entry");

  // A racetrack along a bent line, flown into on a tangent from home.
  await clearAll();
  await plan.getByRole("button", { name: "Survey line", exact: true }).first().click();
  await click(0.3, 0.3);
  await click(0.55, 0.45);
  await click(0.8, 0.3);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  await table.getByRole("radio", { name: "Racetrack", exact: true }).click();
  await setting("Turn radius", 150);
  await setting("Laps", 3);
  await table.getByRole("checkbox", { name: "Entry tangent" }).click();
  await expect(table.getByRole("checkbox", { name: "Entry tangent" })).toBeChecked();
  await plan.getByRole("button", { name: "Survey line", exact: true }).first().click(); // the tool put down
  // The view it was drawn in shows it whole (Fit would zoom in past its first end).
  await page.mouse.move(5, 300);
  await mcs.mapsDrawn("plan");
  await pic(page, "surveys/racetrack");

  // The same line as a figure 8: between its ends, the second loiter turning the other way.
  await table.getByRole("radio", { name: "Figure 8", exact: true }).click();
  await page.mouse.move(5, 300);
  await mcs.mapsDrawn("plan");
  await pic(page, "surveys/figure-8");
};
