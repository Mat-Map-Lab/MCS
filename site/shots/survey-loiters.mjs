// Pictures for "Surveys" (site/docs/guide/surveys.md): the patterns that a plane flies with loiters.
// Racetrack and Figure 8 from above and in 3D; Loops, Concentric, Spiral and Lines in 3D with Loiter
// turns off and on. In 3D, Expected path shows how the plane flies them. Over the lake beside Meigs
// Field. app.mjs start <slot> <dir> plane.
const SIZE = { width: 1600, height: 1400 };
/** The middle of the patterns, as fractions of the map. */
const MID = [0.6, 0.5];
/** 3D: how far to drag the view down (px), and wheel clicks closer. */
const TILT = 120;
const CLOSER = 2;

export default async ({ mcs, page, pic, expect }) => {
  const plan = mcs.screenContent("plan");
  const table = page.locator(".wp-table-panel:visible").first();
  const map = plan.locator(".map-canvas:visible").first();
  const button = (name) => table.getByRole("button", { name, exact: true });
  const tool = (name) => plan.getByRole("button", { name, exact: true }).first().click();
  const layers = page.locator(".map-layers-panel");
  const level = plan.locator(".map-zoom-level:visible").first();
  /** A place on the map: pixels right and down of the patterns' middle. */
  const point = async (dx = 0, dy = 0) => {
    const b = await map.boundingBox();
    return [b.x + b.width * MID[0] + dx, b.y + b.height * MID[1] + dy];
  };
  const away = () => page.mouse.move(5, 300);
  const setting = async (label, value) => {
    const box = table.locator(".survey-form > label", { hasText: label }).first().locator("xpath=following-sibling::*[1]");
    const input = (await box.evaluate((e) => e.tagName)) === "INPUT" ? box : box.locator("input").first();
    await input.fill(String(value));
    await input.press("Enter");
  };
  const clear = async (name = "Command") => {
    await table.getByRole("tab", { name }).click();
    await page.waitForTimeout(300); // Clear is this list's now
    if (!(await button("Clear").isEnabled())) return;
    await button("Clear").click();
    await table.getByRole("button", { name: /^Confirm/ }).click();
    await expect(button("Clear")).toBeDisabled();
  };
  /** Draw a survey with a tool at places around the middle, and pick its pattern. */
  const survey = async (kind, places, pattern, settings) => {
    await tool(kind);
    for (const p of places) await page.mouse.click(...(await point(...p)));
    if (kind !== "Survey circle") await page.keyboard.press("Enter");
    await page.waitForTimeout(400);
    await tool(kind); // the tool put down
    await table.getByRole("radio", { name: pattern, exact: true }).click();
    for (const [label, value] of Object.entries(settings)) await setting(label, value);
  };
  /** The map around the middle. */
  const around = async (width, height, dx = 0, dy = 0) => {
    const [x, y] = await point(dx, dy);
    return { clip: { x: x - width / 2, y: y - height / 2, width, height } };
  };
  const above = async (name) => {
    await away();
    await mcs.mapsDrawn("plan");
    await pic(page, `surveys/${name}`, await around(860, 460));
  };
  let expected = false;
  const open3d = async () => {
    await tool("3D");
    await expect(plan.getByRole("button", { name: "Orbit", exact: true })).toBeVisible();
    if (!expected) {
      await tool("Layers");
      await layers.getByLabel("Ground").selectOption({ label: "Map" });
      const box = layers.getByLabel("Expected path");
      await expect(box).toBeEnabled({ timeout: 60_000 }); // once the parameters are in
      await box.check();
      await tool("Layers");
      expected = true;
    }
    await tool("Fit");
    await page.waitForTimeout(1200); // the camera's move
    // From higher up, then closer.
    const [x, y] = await point();
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x, y + TILT, { steps: 8 });
    await page.mouse.up();
    await page.waitForTimeout(500);
    for (let i = 0; i < CLOSER; i++) {
      await page.mouse.wheel(0, -120);
      await page.waitForTimeout(250);
    }
    await away();
    await page.waitForTimeout(5000); // the ground's tiles: nothing in the page tells when they're in
  };
  const in3d = async (name, height) => {
    await away();
    await page.waitForTimeout(1200); // the expected path, worked out again
    await pic(page, `surveys/${name}`, await around(820, height, 10));
  };
  const close3d = async () => {
    await tool("3D");
    await expect(level).toBeVisible();
  };

  await mcs.screen("plan");
  await page.setViewportSize(SIZE);
  await expect(table.getByRole("button", { name: /Read/ })).toBeEnabled({ timeout: 90_000 });
  await page.waitForTimeout(6000);
  for (const name of ["Rally", "Fence", "Command"]) await clear(name);
  await expect(button("Use vehicle home")).toBeEnabled({ timeout: 90_000 });
  await button("Use vehicle home").click();
  await tool("Fit");
  await expect(level).toHaveText("18.0");
  await page.waitForTimeout(700); // the zoom's animation
  for (const z of ["17.0", "16.0"]) {
    await plan.getByRole("button", { name: "Zoom out" }).first().click();
    await expect(level).toHaveText(z);
  }
  // Out over the lake.
  const [x, y] = await point();
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - 300, y, { steps: 5 });
  await page.mouse.move(x - 650, y, { steps: 5 });
  await page.waitForTimeout(300);
  await page.mouse.up();
  await mcs.mapsDrawn("plan");

  const bent = [
    [-270, -50],
    [0, 60],
    [270, -50],
  ];
  for (const [pattern, name] of [
    ["Racetrack", "racetrack"],
    ["Figure 8", "figure-8"],
  ]) {
    await survey("Survey line", bent, pattern, { "Turn radius": 150, Laps: 3 });
    await table.getByRole("checkbox", { name: "Entry tangent" }).click();
    await expect(table.getByRole("checkbox", { name: "Entry tangent" })).toBeChecked();
    await above(name);
    await open3d();
    await in3d(`${name}-3d`, 400);
    await close3d();
    await clear();
  }

  const square = [
    [-280, -160],
    [280, -160],
    [280, 160],
    [-280, 160],
  ];
  for (const [kind, places, pattern, settings] of [
    ["Survey line", bent, "Loops", { Width: 260, Spacing: 200 }],
    ["Survey circle", [[0, 0]], "Concentric", { Radius: 400, Spacing: 100 }],
    ["Survey circle", [[0, 0]], "Spiral", { Radius: 400, Spacing: 100 }],
    ["Survey polygon", square, "Lines", { Spacing: 100 }],
  ]) {
    await survey(kind, places, pattern, settings);
    const box = table.getByRole("checkbox", { name: "Loiter turns" });
    await expect(box).not.toBeChecked();
    await open3d();
    await in3d(`${pattern.toLowerCase()}-waypoints`, pattern === "Loops" ? 400 : 620);
    await box.click();
    await expect(box).toBeChecked();
    await in3d(`${pattern.toLowerCase()}-loiters`, pattern === "Loops" ? 400 : 620);
    await close3d();
    await clear();
  }
};
