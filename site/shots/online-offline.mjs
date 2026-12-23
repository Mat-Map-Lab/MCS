// Pictures for "Online, offline and map data". Nothing is saved to a service: the mirror and the
// tile server are only typed in.
export default async ({ mcs, page, pic, expect }) => {
  const system = mcs.screenContent("system");
  await mcs.screen("data");
  await mcs.mapsDrawn("data");

  await page.locator(".net-button").click();
  const menu = page.locator(".net-menu");
  await expect(menu).toBeVisible();
  await page.mouse.move(700, 600);
  await pic(menu, "online-offline/menu");
  await page.keyboard.press("Escape");
  await page.mouse.click(700, 600);

  await mcs.settingsPage("Online services");
  const groups = system.locator(".net-groups");
  await expect(groups).toBeVisible();
  await expect(system.locator(".param-docs-row").first()).toBeVisible({ timeout: 30_000 });
  await pic(page, "online-offline/services");

  const terrain = system.getByRole("region", { name: "ArduPilot terrain (SRTM)" });
  await terrain.getByRole("button", { name: "Mirror…" }).click();
  await terrain.getByRole("textbox").fill("https://mirror.example.org/terrain");
  await pic(terrain, "online-offline/mirror");

  const servers = system.getByRole("region", { name: "Your tile servers" });
  await servers.getByRole("button", { name: "Add a tile server…" }).click();
  await servers.getByLabel("Name", { exact: true }).fill("Field imagery");
  await servers.getByLabel("Address", { exact: true }).fill("https://tiles.example.org/{z}/{x}/{y}.png");
  await servers.getByLabel("Attribution", { exact: true }).fill("© Example Imagery");
  await servers.getByText("What the address may hold").click();
  await pic(servers, "online-offline/tile-server");

  const section = (title) => system.locator("section.system-section").filter({ has: page.getByRole("heading", { name: title, exact: true }) });
  await pic(section("Parameter dictionaries"), "online-offline/dictionaries");

  await mcs.settingsPage("General");
  const data = section("Map and terrain data");
  await expect(data.getByText(/^✓ Map tiles/)).toBeVisible();
  // Taller than the window: from its title to the terrain sources.
  await data.evaluate((e) => e.scrollIntoView({ block: "start" }));
  const top = await data.boundingBox();
  const last = await data.locator(".system-choice").filter({ hasText: "Terrain Tiles (AWS)" }).boundingBox();
  await pic(page, "online-offline/data-folder", { clip: { x: top.x, y: top.y, width: top.width, height: last.y + last.height - top.y + 8 } });
};
