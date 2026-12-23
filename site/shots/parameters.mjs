// "Parameters". Needs a copy started with a simulated plane (app.mjs start <slot> <dir> plane).
// Nothing is written to it.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pickFile } from "./simulator.mjs";

export default async ({ mcs, page, pic, expect }) => {
  await mcs.screen("vehicle");
  const screen = mcs.screenContent("vehicle");
  const open = (name) => screen.getByRole("button", { name, exact: true }).click();
  await open("Full Parameter Tree");
  // Read, with their descriptions.
  if (await screen.getByText(/No parameters read yet/).isVisible()) await open("⟳ Refresh Params");
  await expect(screen.getByText(/\d parameters · vehicle 1 via/)).toBeVisible({ timeout: 90_000 });
  await expect(screen.getByText(/Parameter dictionary: ArduPilot/)).toBeVisible({ timeout: 60_000 });

  const search = screen.getByPlaceholder("Search name or description…");
  const row = (name) => screen.locator(".param-row", { has: page.getByText(name, { exact: true }) });
  const edit = async (name, value) => {
    await row(name).locator("input.param-value").fill(value);
    await page.keyboard.press("Enter");
    await expect(row(name)).toHaveClass(/pending|changed/);
  };

  // Two changes waiting, one selected.
  await search.fill("RTL");
  await edit("RTL_ALTITUDE", "120");
  await edit("RTL_RADIUS", "100");
  await row("RTL_ALTITUDE").locator(".col-name").click();
  await pic(page, "parameters/overview");
  await open("Discard");

  // A parameter made of on / off bits.
  await search.fill("LOG_BITMASK");
  await row("LOG_BITMASK").locator(".col-name").click();
  await pic(screen.locator(".param-detail"), "parameters/bitmask");
  await search.fill("");

  // Compared with a file.
  const file = path.join(os.tmpdir(), "my-plane.param");
  fs.writeFileSync(file, "AIRSPEED_CRUISE,20\nRTL_ALTITUDE,120\nWP_RADIUS,60\nWP_LOITER_RAD,100\nBATT_CAPACITY,5200\n");
  await pickFile(page, screen.getByRole("button", { name: "Compare Params", exact: true }), file);
  const dialog = page.locator(".compare-modal");
  await expect(dialog.locator(".compare-row").nth(1)).toBeVisible();
  await pic(dialog, "parameters/compare");
  await dialog.getByRole("button", { name: "Cancel" }).click();

  // A group: filled from the right-click menu, named on its page.
  await open("Param Groups");
  await screen.getByRole("tab").first().dblclick();
  await page.keyboard.type("Return home");
  await page.keyboard.press("Enter");
  await open("Full Parameter Tree");
  await search.fill("RTL");
  for (const [i, name] of ["RTL_ALTITUDE", "RTL_RADIUS", "RTL_AUTOLAND"].entries()) {
    await row(name).locator(".col-name").click({ button: "right" });
    if (i === 1) await pic(mcs.openMenu(), "parameters/add-to-group");
    await mcs.openMenu().getByText("Add to Return home").click();
  }
  await search.fill("");
  await open("Param Groups");
  await row("RTL_AUTOLAND").locator(".col-name").click();
  await pic(screen, "parameters/groups");
};
