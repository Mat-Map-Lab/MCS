// FLIGHT screen. A fresh simulated plane on the ground (app.mjs start <slot> <dir> plane): it takes
// off in the middle of this script. connect, clean and takeOff also serve the other flying scripts.
import os from "node:os";

/** Connected (app.mjs did it), the top bar saying how: TCP, as if it had been typed there. Then a
 *  position, ready to arm. (Never DISCONNECT: the simulator ends with its connection.) */
export async function connect({ mcs, page, expect }) {
  const conn = mcs.connection();
  if ((await conn.locator(".conn-port").inputValue()) !== "TCP") {
    await page.evaluate(
      ([prefix, port]) => {
        localStorage.setItem(`${prefix}conn.port`, '"TCP"');
        localStorage.setItem(`${prefix}conn.tcpPort`, String(port));
      },
      ["mcs.", 5760 + 10 * (mcs.cdpPort - 9340)],
    );
    await page.reload();
    await expect(conn.locator(".conn-port")).toHaveValue("TCP");
  }
  await expect(conn.locator(".conn-vehicle")).not.toHaveValue("", { timeout: 30_000 });
  await mcs.screen("data");
  await mcs.tab("Status").click();
  const status = (label) =>
    page
      .locator(".status-row:visible")
      .filter({ has: page.getByText(label, { exact: true }) })
      .locator(".status-value");
  await expect(status("GPS Fix")).toHaveText(/3D|RTK/, { timeout: 120_000 });
  // The parameters are read: the loiter radius is one of them.
  await mcs.tab("Actions").click();
  await expect(page.locator(".act-loiter:visible input")).toBeEnabled({ timeout: 120_000 });
  await clean({ mcs, page, expect });
}

/** Connected, and every pre-arm check passes (the simulator's gyros take a while to agree). */
export async function ready(ctx) {
  const { mcs, page, expect } = ctx;
  await connect(ctx);
  await mcs.screen("vehicle");
  await expect(page.getByText("All pre-arm checks pass.").locator("visible=true")).toBeVisible({ timeout: 120_000 });
  await mcs.screen("data");
  await clean(ctx);
}

/** The simulator gives this PC's name as its board id, shown on the HUD for 8 s and in Messages
 *  after connecting: off the screen before any picture. */
export async function clean({ mcs, page, expect }) {
  await mcs.tab("Messages").click();
  const name = new RegExp(os.hostname().slice(1), "i");
  await expect(page.locator(".messages-list:visible"))
    .toContainText(name, { timeout: 5000 })
    .catch(() => {});
  await page.waitForTimeout(9000);
  await page.locator(".messages-panel:visible").getByRole("button", { name: "Clear" }).click();
}

/** The number a Quick box shows. */
export const quick = async (mcs, label) => Number(await mcs.quickValue(label).innerText());

/** Take off in Takeoff mode and wait until it circles at its altitude. */
export async function takeOff({ mcs, page, expect }) {
  await mcs.tab("Actions").click();
  const actions = page.locator(".act-grid:visible");
  await actions.locator(".act-modeSelect select").selectOption({ label: "Takeoff" });
  await actions.getByRole("button", { name: "Set Mode" }).click();
  await expect(actions.locator("span.act-heading", { hasText: /flight mode/i })).toContainText("Takeoff");
  await mcs.confirmTwice("Arm");
  await expect(actions.locator(".act-armedState")).toHaveText("ARMED");
  await mcs.tab("Quick").click();
  await expect.poll(() => quick(mcs, "Altitude"), { timeout: 120_000 }).toBeGreaterThan(45);
}

/** Set a mode from its Actions button. */
export async function setMode({ mcs, page, expect }, mode) {
  await mcs.tab("Actions").click();
  await page.locator(".act-grid:visible").getByRole("button", { name: mode, exact: true }).click();
  await expect(page.locator(".act-grid:visible span.act-heading", { hasText: /flight mode/i })).toContainText(mode);
}

/** Click a HUD element, at its place in the default layout. */
async function clickHud(page, x, y) {
  const hud = page.locator(".hud-host:visible");
  const box = await hud.boundingBox();
  await hud.click({ position: { x: box.width * x, y: box.height * y } });
}

/** The top `height` px of an element: a panel without the empty space under what it shows. */
export async function top(el, height) {
  const { x, y, width } = await el.boundingBox();
  return { clip: { x, y, width, height } };
}

export default async (ctx) => {
  const { mcs, page, pic, expect } = ctx;
  await ready(ctx);

  // On the ground, with the safety switch on: a reason not to arm.
  await mcs.tab("Actions").click();
  const safe = page.locator(".act-safety:visible button");
  await safe.click();
  await safe.hover();
  await page.mouse.down();
  await expect(safe).toContainText("Servos Safed", { timeout: 10_000 });
  await page.mouse.up();
  await clickHud(page, 0.5, 0.905);
  await expect(page.locator(".prearm-list")).toBeVisible({ timeout: 40_000 });
  await page.mouse.move(700, 700);
  await expect(page.locator(".prearm-list")).toContainText("Hardware safety switch");
  // With the HUD above it, whose Not Ready to Arm opened it.
  await pic(page, "flight/prearm", await top(mcs.group("HUD"), 480));
  await mcs.tab("Actions").click();
  await safe.click();
  await safe.click();
  await expect(safe).toContainText("Servos Active", { timeout: 10_000 });

  await takeOff(ctx);
  await setMode(ctx, "Loiter");
  await page.waitForTimeout(12_000); // a stretch of track to see
  await mcs.tab("Messages").click();
  await pic(mcs.group("Messages"), "flight/messages");
  await mcs.tab("Quick").click();
  await mcs.mapsDrawn("data");
  await page.mouse.move(700, 700);
  await pic(page, "flight/overview");
  await pic(page.locator(".hud-host:visible"), "flight/hud");
  await clickHud(page, 0.44, 0.962);
  await page.mouse.move(700, 700);
  await pic(page, "flight/ekf", await top(page.locator(".detail-panel:visible"), 230));
  await clickHud(page, 0.56, 0.962);
  await page.mouse.move(700, 700);
  await pic(page, "flight/vibration", await top(page.locator(".detail-panel:visible"), 145));
  await mcs.tab("Quick").click();
  await page.getByTitle("Choose readouts").locator("visible=true").click();
  await pic(mcs.group("Quick"), "flight/quick-edit");
  await page.getByTitle("Choose readouts").locator("visible=true").click();
  await mcs.tab("Status").click();
  await pic(mcs.group("Status"), "flight/status");
};
