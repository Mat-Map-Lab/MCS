// "Logs and playback". Needs a copy started with a simulated plane (app.mjs start <slot> <dir>
// plane): it flies a short mission, downloads the onboard log and disconnects. To take the pictures
// again without the flight: SHOTS_LOG=<the .bin it saved>.
import { onItem, pickFile, takeOff } from "./simulator.mjs";

export default async (ctx) => {
  const { mcs, page, pic, expect } = ctx;
  const review = mcs.screenContent("logReview");
  let log = process.env.SHOTS_LOG;
  if (!log) {
    await mcs.screen("sim");
    await takeOff(ctx, "sim");
    await onItem(ctx, "sim", 8, 400_000);
    // Disarms by itself after landing.
    await expect(mcs.screenContent("sim").locator(".act-pill").first()).toHaveText("DISARMED", { timeout: 180_000 });

    await mcs.screen("logReview");
    await mcs.group("Log Graph").getByRole("button", { name: "Download via MAVLink…" }).click();
    const dialog = page.getByRole("dialog", { name: "Download logs from the vehicle" });
    await dialog.getByRole("checkbox").first().check();
    await dialog.getByRole("button", { name: "Download", exact: true }).click();
    const open = dialog.getByRole("button", { name: "Review", exact: true });
    await expect(open).toBeVisible({ timeout: 300_000 });
    log = (await open.getAttribute("title")).replace("Open on REVIEW: ", "");
    console.log(`SHOTS_LOG=${log}`);
    await expect(page.getByText(/^Downloaded /)).toHaveCount(0, { timeout: 30_000 });
    await pic(dialog, "logs/download");
    await dialog.getByRole("button", { name: "Close", exact: true }).click();
  }
  if ((await mcs.connection().getAttribute("data-state")) !== "disconnected") await mcs.disconnect();

  await mcs.screen("logReview");
  await pickFile(page, mcs.group("Log Graph").getByRole("button", { name: "Open log…" }), log);
  await expect(review.locator(".log-legend, .log-graph-bar").first()).toBeVisible({ timeout: 60_000 });
  const playback = mcs.group("Log Playback");
  await expect(playback.getByRole("button", { name: /Play$/ })).toBeVisible({ timeout: 60_000 });

  // The log's own messages name the PC that ran the simulator: list only the mission's.
  const messages = mcs.group("Log Messages");
  await messages.getByLabel("Filter messages").fill("mission");
  const link = messages.getByRole("button", { name: /^Link .*tlog$/ });
  await expect(link).toBeVisible({ timeout: 30_000 });
  await link.click();
  await expect(messages.getByRole("button", { name: "Unlink" })).toBeVisible({ timeout: 60_000 });

  const graph = mcs.group("Log Graph");
  const search = graph.getByLabel("Search fields");
  if (!(await search.isVisible())) await graph.getByRole("button", { name: "Fields", exact: true }).click();
  const plot = async (message, field, button) => {
    await search.fill(`${message}.${field}`);
    await graph.locator(`.log-field[title^="${message}.${field}"]`).first().click({ button });
  };
  await plot("POS", "RelHomeAlt", "left");
  await plot("GPS[0]", "Spd", "right");
  await search.fill("altitude");
  await expect(graph.locator(".log-legend-item")).toHaveCount(2);

  // Two bookmarks, from the graph's right-click menu.
  const canvas = graph.locator("canvas");
  const box = await canvas.boundingBox();
  const x = (part) => box.x + box.width * part;
  const y = box.y + box.height / 2;
  for (const part of [0.45, 0.7]) {
    await page.mouse.click(x(part), y, { button: "right" });
    await mcs.openMenu().getByText("Add bookmark here").click();
  }
  await page.mouse.click(x(0.45), y);
  await page.mouse.move(700, 25);
  await mcs.mapsDrawn("logReview");
  await pic(page, "logs/overview");
  // Nearer, round the two circles.
  const loiter = await review.locator(".maplibregl-marker").filter({ hasText: /^4$/ }).first().boundingBox();
  await page.mouse.move(loiter.x - 4, loiter.y - 8);
  for (let i = 0; i < 4; i++) {
    await page.mouse.wheel(0, -200);
    await page.waitForTimeout(300);
  }
  await page.mouse.move(700, 25);
  await mcs.mapsDrawn("logReview");
  await pic(mcs.group("Log Map"), "logs/map");

  // A stretch of the graph, with a line fitted.
  await search.fill("altitude");
  await page.mouse.move(x(0.63), y);
  await page.mouse.down();
  await page.mouse.move(x(0.71), y, { steps: 8 });
  await page.mouse.up();
  await graph.getByRole("button", { name: "Fit line" }).click();
  await expect(graph.getByText("Slope (/s)")).toBeVisible();
  await page.mouse.move(700, 25);
  await pic(graph, "logs/fit");

  await playback.getByRole("button", { name: /Play$/ }).click();
  await expect(playback.getByRole("button", { name: /Pause$/ })).toBeVisible();
  await pic(playback, "logs/playback");
  await playback.getByRole("button", { name: /Pause$/ }).click();
};
