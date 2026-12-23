// "Files, CAN and firmware". Needs a copy started with a simulated plane (app.mjs start <slot>
// <dir> plane). It never loads firmware and never opens a serial port.
export default async ({ mcs, page, pic, expect }) => {
  await mcs.screen("vehicle");
  const screen = mcs.screenContent("vehicle");
  const open = (name) => screen.getByRole("button", { name, exact: true }).click();

  await open("MAVFTP");
  await expect(screen.locator("tbody tr", { hasText: "@SYS" })).toBeVisible({ timeout: 60_000 });
  await screen.locator("select").first().selectOption("@SYS");
  const file = screen.locator("tbody tr", { hasText: "uarts.txt" });
  await expect(file).toBeVisible({ timeout: 30_000 });
  await file.click();
  await pic(page, "vehicle-files/mavftp");
  await file.click({ button: "right" });
  await expect(mcs.openMenu().getByText("Copy path")).toBeVisible();
  await pic(mcs.openMenu(), "vehicle-files/mavftp-menu");
  await mcs.closeMenu();

  await open("Hardware ID");
  if (await screen.getByText(/Read the parameters to see/).isVisible()) await open("⟳ Refresh Params");
  await expect(screen.locator("td", { hasText: "Barometer 1" })).toBeVisible({ timeout: 90_000 });
  await pic(screen.locator(".setup-section").first(), "vehicle-files/hardware-id");

  await open("DroneCAN / UAVCAN");
  await expect(screen.getByText("Connect to see the nodes on the bus.")).toBeVisible();
  await page.setViewportSize({ width: 1440, height: 420 });
  await pic(screen, "vehicle-files/dronecan");

  await page.setViewportSize({ width: 1440, height: 1000 });
  await open("Install Firmware");
  const board = screen.getByLabel("Board", { exact: true });
  await expect(board.locator('option[value="CubeOrange"]')).toHaveCount(1, { timeout: 60_000 });
  await board.selectOption("CubeOrange");
  await expect(screen.getByText(/CubeOrange, version/)).toBeVisible();
  await pic(screen, "vehicle-files/firmware");
  await page.setViewportSize({ width: 1440, height: 810 });
};
