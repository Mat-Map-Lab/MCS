// Pictures for "Surveys" (site/docs/guide/surveys.md): one survey and its settings, then every
// pattern, over the lake beside Meigs Field. app.mjs start <slot> <dir> plane.
const PATTERNS = ["Lines", "Crosshatch", "Zigzag", "Concentric", "Spiral", "Sector", "Expanding square"];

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
  /** Fill a box of the survey's settings, by its label. */
  const type = async (label, value) => {
    const box = table.locator(".survey-form > label", { hasText: label }).first().locator("xpath=following-sibling::*[1]");
    const input = (await box.evaluate((e) => e.tagName)) === "INPUT" ? box : box.locator("input").first();
    await input.fill(String(value));
    await input.press("Enter");
  };
  /** A rectangle's corners clicked: left, top, width, height, as fractions of the map. */
  const outline = async (l, t, w, h) => {
    for (const [x, y] of [
      [l, t],
      [l + w, t],
      [l + w, t + h],
      [l, t + h],
    ])
      await click(x, y);
    await page.keyboard.press("Enter");
    await page.waitForTimeout(400);
  };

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
  await tool("Fit");
  const level = plan.locator(".map-zoom-level:visible").first();
  await expect(level).toHaveText("18.0");
  await page.waitForTimeout(700); // the zoom's animation
  for (const z of ["17.0", "16.0", "15.0"]) {
    await plan.getByRole("button", { name: "Zoom out" }).first().click();
    await expect(level).toHaveText(z);
  }
  const [x, y] = await point(0.6, 0.5);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - 250, y, { steps: 5 });
  await page.mouse.move(x - 500, y, { steps: 5 });
  await page.waitForTimeout(300);
  await page.mouse.up();
  await mcs.mapsDrawn("plan");

  // One area, with its settings.
  await tool("Survey polygon");
  await outline(0.33, 0.15, 0.36, 0.6);
  await tool("Survey polygon");
  await type("Name", "Harbor");
  await type("Spacing", 60);
  await type("Camera every", 40);
  await table.locator(".survey-form").evaluate((form) => {
    for (let e = form; e; e = e.parentElement) e.scrollTop = 0;
  });
  await away();
  await mcs.mapsDrawn("plan");
  await pic(page, "surveys/overview");
  await page.setViewportSize({ width: 1440, height: 1500 });
  await page.waitForTimeout(700);
  const [form, sum] = [await table.locator(".survey-editor").boundingBox(), await table.locator(".survey-summary").boundingBox()];
  await pic(page, "surveys/settings", { clip: { ...form, height: sum.y + sum.height - form.y } });
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.waitForTimeout(700);
  await mode("Command");
  const [t, last] = [await table.boundingBox(), await table.locator("tbody tr").last().boundingBox()];
  await pic(page, "surveys/survey-row", { clip: { x: t.x, y: t.y, width: t.width, height: last.y + last.height + 4 - t.y } });
  await button("Clear").click();
  await table.getByRole("button", { name: /^Confirm/ }).click();

  // Every pattern, one survey each, in two rows.
  await tool("Survey polygon");
  for (const [i, name] of PATTERNS.entries()) {
    await outline(0.26 + (i % 4) * 0.175, i < 4 ? 0.06 : 0.5, 0.15, 0.36);
    await table.getByRole("radio", { name, exact: true }).click();
    if (name !== "Sector") await type("Spacing", 70);
  }
  await tool("Survey line");
  await click(0.8, 0.52);
  await click(0.92, 0.84);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  await type("Width", 200);
  await table.getByRole("radio", { name: "Loops", exact: true }).click();
  await type("Spacing", 120);
  await tool("Survey line");
  await away();
  await mcs.mapsDrawn("plan");
  await pic(map, "surveys/patterns");
};
