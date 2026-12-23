// Pictures for "Fence and rally points" (site/docs/guide/fence-rally.md): one of each fence shape and
// two rally points around Meigs Field. app.mjs start <slot> <dir> plane.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pickFile } from "./simulator.mjs";

/** A flying field with a hole in it, as Google Earth saves one. */
const KML = `<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2"><Document><Placemark><name>Flying area</name><Polygon>
<outerBoundaryIs><LinearRing><coordinates>-87.612,41.868 -87.590,41.868 -87.590,41.846 -87.612,41.846 -87.612,41.868</coordinates></LinearRing></outerBoundaryIs>
<innerBoundaryIs><LinearRing><coordinates>-87.600,41.861 -87.596,41.861 -87.596,41.857 -87.600,41.857 -87.600,41.861</coordinates></LinearRing></innerBoundaryIs>
</Polygon></Placemark></Document></kml>`;

/** Corners, as fractions of the map: the lake beside the field, and a patch inside it to stay out of. */
const INSIDE = [
  [0.46, 0.1],
  [0.8, 0.08],
  [0.88, 0.6],
  [0.78, 0.93],
  [0.45, 0.93],
];
const OUTSIDE = [
  [0.65, 0.22],
  [0.74, 0.2],
  [0.75, 0.38],
  [0.66, 0.4],
];

/** The part of `panel` down to the end of `row`. */
const above = async (panel, row) => {
  const [p, r] = [await panel.boundingBox(), await row.boundingBox()];
  return { x: p.x, y: p.y, width: p.width, height: r.y + r.height + 4 - p.y };
};

export default async ({ mcs, page, pic, expect }) => {
  const plan = mcs.screenContent("plan");
  const table = page.locator(".wp-table-panel:visible").first();
  const map = plan.locator(".map-canvas:visible").first();
  const button = (name) => table.getByRole("button", { name, exact: true });
  const tool = (name) => plan.getByRole("button", { name, exact: true }).first().click();
  const mode = (name) => table.getByRole("tab", { name }).click();
  const point = async (fx, fy) => {
    const b = await map.boundingBox();
    return [b.x + b.width * fx, b.y + b.height * fy];
  };
  const click = async (fx, fy, opts) => page.mouse.click(...(await point(fx, fy)), opts);
  const away = () => page.mouse.move(5, 300);

  await mcs.screen("plan");
  await page.setViewportSize({ width: 1440, height: 1000 });
  // An empty plan takes the vehicle's lists shortly after it connects: once those are in, start
  // from an empty one.
  await expect(table.getByRole("button", { name: /Read/ })).toBeEnabled({ timeout: 90_000 });
  await page.waitForTimeout(6000);
  for (const name of ["Command", "Rally", "Fence"]) {
    await mode(name);
    await page.waitForTimeout(300); // Clear is this list's now
    if (await button("Clear").isEnabled()) {
      await button("Clear").click();
      await table.getByRole("button", { name: /^Confirm/ }).click();
      await expect(button("Clear")).toBeDisabled();
    }
  }
  await mode("Overlay");
  await page.waitForTimeout(300);
  for (let n = await page.getByTitle("Remove this overlay from the maps").count(); n > 0; n--) {
    await page.getByTitle("Remove this overlay from the maps").first().click();
    await page.getByRole("button", { name: "Remove?" }).click();
  }
  await mode("Command");
  await expect(button("Use vehicle home")).toBeEnabled({ timeout: 90_000 });
  await button("Use vehicle home").click();

  // The field in the middle of the map, zoomed out for the shapes (3.6 m a pixel).
  await tool("Fit");
  await expect(plan.locator(".map-zoom-level:visible").first()).toHaveText("18.0");
  await page.waitForTimeout(700); // the zoom's animation
  for (const level of ["17.0", "16.0", "15.0", "14.0"]) {
    await plan.getByRole("button", { name: "Zoom out" }).first().click();
    await expect(plan.locator(".map-zoom-level:visible").first()).toHaveText(level);
  }
  await away();
  await mcs.mapsDrawn("plan");

  const polygon = async (name, corners) => {
    await tool(name);
    for (const [x, y] of corners) await click(x, y);
    await page.keyboard.press("Enter");
  };
  await polygon("Inclusion", INSIDE);
  await polygon("Exclusion", OUTSIDE);
  await tool("Excl. circle");
  const radius = page.getByLabel(/Circle radius/).first();
  await radius.fill("200");
  await radius.press("Enter");
  await click(0.745, 0.72);
  await tool("Return");
  await click(0.512, 0.44);
  await expect(table.locator("tbody tr")).toHaveCount(11);
  await tool("Return");

  await tool("Rally point");
  await click(0.505, 0.27);
  await click(0.52, 0.72);
  await tool("Rally point");
  await expect(table.locator("tbody tr")).toHaveCount(2);
  await pic(page, "fence-rally/rally-table", { clip: await above(table, table.locator("tbody tr").last()) });

  // One list's selection only, so its chips don't cover the map's scale.
  await plan.locator(".selection-chip", { hasText: "Rally" }).first().getByRole("button").last().click();
  await expect(plan.locator(".selection-chip")).toHaveCount(0);
  await mode("Fence");
  await away();
  await mcs.mapsDrawn("plan");
  await pic(page, "fence-rally/overview");

  await click(...INSIDE[0], { button: "right" });
  await expect(mcs.openMenu()).toContainText("Delete this corner");
  const m = await mcs.openMenu().boundingBox();
  await pic(page, "fence-rally/corner-menu", { clip: { x: m.x - 90, y: m.y - 50, width: m.width + 330, height: m.height + 70 } });
  await mcs.closeMenu();

  // A KML file, and what to make of it.
  const file = path.join(os.tmpdir(), "flying-area.kml");
  fs.writeFileSync(file, KML);
  await pickFile(page, button("Load KML"), file);
  const ask = page.locator(".kml-dialog");
  await expect(ask).toBeVisible();
  await pic(ask, "fence-rally/load-kml");
  await ask.getByRole("button", { name: "Cancel" }).click();
  fs.rmSync(file);

  // The parameters that turn it on.
  await mcs.screen("vehicle");
  const vehicle = mcs.screenContent("vehicle");
  const main = vehicle.locator(".setup-main");
  await vehicle.locator(".setup-nav").getByRole("button", { name: "Failsafes" }).first().click();
  await expect(main.getByRole("heading", { level: 2, name: "Failsafes" })).toBeVisible();
  await expect(main.getByText("Reading parameters")).toHaveCount(0, { timeout: 60_000 });
  const fence = main.locator(".setup-section, section").filter({ hasText: "The vehicle crosses the fence" }).last();
  await fence.scrollIntoViewIfNeeded();
  await pic(fence, "fence-rally/geofence-settings");
};
