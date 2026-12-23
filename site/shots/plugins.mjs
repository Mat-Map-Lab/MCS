// Pictures for "Plugins": the Breadcrumbs example (Node) with a flying plane. Needs the plane
// simulator (app.mjs start N … plane) and Node on PATH (installed for all users: MCS shows the
// program's path). The plugin runs from a copy in a folder
// with no user name in it, as MCS shows the folder.
import fs from "node:fs";
import path from "node:path";

const EXAMPLE = path.resolve(import.meta.dirname, "../../examples/plugins/node/breadcrumbs");
const PLUGIN = "C:\\Users\\Public\\mcs-docs\\plugins\\breadcrumbs";

export default async ({ mcs, page, pic, expect }) => {
  const invoke = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
  const conn = mcs.connection();
  const system = mcs.screenContent("system");
  await expect(conn.locator(".conn-vehicle")).not.toHaveValue("", { timeout: 30_000 });

  // Add plugin folder… opens Windows' folder window: this is what it does with the folder picked.
  await invoke("plugin_remove", { dir: PLUGIN }).catch(() => {});
  fs.cpSync(EXAMPLE, PLUGIN, { recursive: true });
  await invoke("plugin_add", { dir: PLUGIN });

  await mcs.settingsPage("Plugins");
  await system.getByRole("button", { name: "Refresh", exact: true }).click();
  for (const name of ["Vehicle telemetry", "Draw on the maps", "Send vehicle commands"]) {
    const box = system.locator(".plugins-permission").filter({ hasText: name }).first().getByRole("checkbox");
    await box.click();
    await expect(box).toBeChecked();
  }
  await pic(system.locator(".plugins-params").filter({ has: page.getByRole("heading", { name: "Permissions" }) }), "plugins/permissions");

  // In the air (mode 13 is TAKEOFF: climb, then circle), so there is a track.
  const quick = async (label) => Number(await mcs.quickValue(label).innerText());
  await mcs.screen("data");
  if (!((await quick("Altitude")) > 20)) {
    await expect(async () => {
      await invoke("set_mode", { sysid: 1, mode: 13 });
      await invoke("arm", { sysid: 1, arm: true, force: false });
      await expect.poll(() => quick("Altitude"), { timeout: 15_000 }).toBeGreaterThan(10);
    }).toPass({ timeout: 120_000 });
  }

  await mcs.settingsPage("Plugins");
  await system.getByRole("button", { name: "Start", exact: true }).click();
  await system.getByRole("button", { name: "Run now" }).click();
  await expect(system.locator(".plugins-log")).toContainText("Page ready");
  await expect(system.getByText(/m from base$/)).toBeVisible();
  await page.mouse.move(5, 805);
  await pic(page, "plugins/settings");

  // The track and the Base marker it draws on the map, after about one circle. (Its page isn't
  // pictured: a release's CSP stops the Plugin panel, src/plugins/pageBridge.ts.)
  await mcs.screen("data");
  await page.waitForTimeout(60_000);
  await mcs.mapsDrawn("data");
  await page.mouse.move(700, 805);
  await pic(mcs.group("Flight Map"), "plugins/map");

  // The page's button sends RTL through its service; the same command, as a page sends it: MCS asks.
  const command = invoke("plugin_page_command", { id: "breadcrumbs-node", command: { id: "rtl", kind: "rtl", params: {}, sysid: null, mission: null } });
  command.catch(() => {});
  const no = page.getByRole("button", { name: "Don't send" });
  await expect(no).toBeVisible();
  await pic(page.locator(".logic-ask"), "plugins/ask");
  await no.click();
  await command;
};
