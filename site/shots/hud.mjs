// Pictures for "HUD" (site/docs/guide/hud.md). The editor shows its sample data.
export default async ({ mcs, page, pic, expect }) => {
  // FLIGHT once first: the editor previews at the size of the HUD there.
  await mcs.screen("data");
  // The simulator reports this PC's name after a load, on the HUD for 8 s.
  await page.waitForTimeout(15_000);
  await mcs.settingsPage("AHRS / HUD");
  const editor = page.locator(".hud-editor");
  await expect(editor.locator(".hud-edit-box").first()).toBeVisible();
  await pic(page, "hud/overview");

  // An element being dragged, with the guides it snaps to.
  const mode = await editor.locator('.hud-edit-box[title="Flight mode"]').boundingBox();
  const frame = await editor.locator(".hud-editor-frame").boundingBox();
  await page.mouse.move(mode.x + mode.width / 2, mode.y + mode.height / 2);
  await page.mouse.down();
  try {
    await page.mouse.move(frame.x + frame.width / 2 + 2, frame.y + frame.height * 0.75, { steps: 12 });
    await expect(editor.locator(".hud-guide").first()).toBeVisible();
    await pic(editor.locator(".hud-editor-stage"), "hud/snap");
  } finally {
    await page.mouse.up();
  }
  await editor.getByRole("button", { name: "Reset HUD" }).click();

  // An item of one's own: text with a live value.
  await editor.getByRole("button", { name: "Add user item" }).click();
  const item = editor.locator(".user-item");
  await item.locator(".user-item-source").click();
  await item.getByPlaceholder("Find a source…").fill("home");
  await item.locator(".user-source", { hasText: /^Dist to Home$/ }).click();
  await item.getByPlaceholder("Dist to Home").or(item.locator('input[type="text"]')).first().fill("HOME");
  // Clear of the sample's texts.
  const at = editor.locator(".hud-element-detail .position-row input");
  await at.nth(0).fill("22");
  await at.nth(0).press("Enter");
  await at.nth(1).fill("74");
  await at.nth(1).press("Enter");
  await pic(page, "hud/user-item", { clip: { x: 476, y: 96, width: 964, height: 680 } });
  await editor.locator(".hud-element-detail").getByRole("button", { name: "Delete item" }).click();
  await editor.locator(".hud-element-detail").getByRole("button", { name: "Delete it?" }).click();

  // The settings under the element lists.
  const part = (title) => editor.locator("details.horizon-section").filter({ has: page.locator("summary", { hasText: title }) });
  const bands = part("Speed tape").locator(".tape-part").filter({ hasText: "Airspeed colors" });
  await bands.scrollIntoViewIfNeeded();
  await pic(bands, "hud/speed-colors");
  await part("Angle of attack gauge").scrollIntoViewIfNeeded();
  await pic(part("Angle of attack gauge"), "hud/aoa");
  await part("Horizon (AHI)").scrollIntoViewIfNeeded();
  await pic(part("Horizon (AHI)"), "hud/horizon");
};
