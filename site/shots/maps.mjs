// "Maps and layers". Also exports what graphs.mjs needs: a simulated plane flying a mission.
import { connect } from "node:net";

/** One MAVLink 2 frame. `extra`: the message's CRC_EXTRA. */
function frame(seq, sysid, compid, id, extra, payload) {
  const head = Buffer.from([0xfd, payload.length, 0, 0, seq & 255, sysid, compid, id & 255, (id >> 8) & 255, id >> 16]);
  let crc = 0xffff;
  for (const b of [...head.subarray(1), ...payload, extra]) {
    let t = (b ^ crc) & 255;
    t = (t ^ (t << 4)) & 255;
    crc = ((crc >> 8) ^ (t << 8) ^ (t << 3) ^ (t >> 4)) & 0xffff;
  }
  return Buffer.concat([Buffer.from([...head]), payload, Buffer.from([crc & 255, crc >> 8])]);
}

/** The simulator's second serial port (SITL: 2 above the first): `send(id, extra, payload, compid)`. */
export async function simPort(slot) {
  const s = connect(5762 + 10 * slot, "127.0.0.1");
  await new Promise((ok, no) => (s.once("connect", ok), s.once("error", no)));
  s.on("data", () => {});
  s.on("error", () => {});
  let seq = 0;
  return {
    send: (id, extra, payload, sysid = 250, compid = 190) => s.write(frame(seq++, sysid, compid, id, extra, payload)),
    close: () => s.destroy(),
  };
}

/** Set the simulator's parameters: { SIM_WIND_SPD: 6 }. */
export async function simParams(slot, params) {
  const port = await simPort(slot);
  for (let round = 0; round < 3; round++) {
    for (const [name, value] of Object.entries(params)) {
      const p = Buffer.alloc(23);
      p.writeFloatLE(value, 0);
      p.set([1, 1], 4);
      p.write(name, 6, 16, "ascii");
      p[22] = 9;
      port.send(23, 168, p);
    }
    await new Promise((r) => setTimeout(r, 500));
  }
  port.close();
}

/** Made-up aircraft (marked simulated) near the plane, sent as an ADS-B receiver does, until stopped. */
async function traffic(slot) {
  const port = await simPort(slot);
  const planes = [
    { icao: 0xabc001, lat: 41.8655, lon: -87.5985, alt: 520, hdg: 215, spd: 55, call: "DEMO01", type: 1 },
    { icao: 0xabc002, lat: 41.8535, lon: -87.5945, alt: 330, hdg: 320, spd: 40, call: "DEMO02", type: 7 },
    { icao: 0xabc003, lat: 41.865, lon: -87.6165, alt: 2400, hdg: 100, spd: 120, call: "DEMO03", type: 3 },
  ];
  const tick = () => {
    for (const a of planes) {
      const p = Buffer.alloc(38);
      p.writeUInt32LE(a.icao, 0);
      p.writeInt32LE(Math.round(a.lat * 1e7), 4);
      p.writeInt32LE(Math.round(a.lon * 1e7), 8);
      p.writeInt32LE(a.alt * 1000, 12);
      p.writeUInt16LE(a.hdg * 100, 16);
      p.writeUInt16LE(a.spd * 100, 18);
      p.writeUInt16LE(1 | 2 | 4 | 8 | 16 | 32 | 64, 22);
      p.writeUInt16LE(1200, 24);
      p[26] = 1;
      p.write(a.call, 27, 8, "ascii");
      p[36] = a.type;
      p[37] = 1;
      port.send(246, 184, p, 1, 156);
    }
  };
  tick();
  const timer = setInterval(tick, 500);
  return () => (clearInterval(timer), port.close());
}

const number = async (mcs, label) => Number(await mcs.quickValue(label).first().innerText());

/** The simulated plane in the air on a mission round Meigs Field (kept between runs), just started. */
export async function flying({ mcs, page, expect }) {
  const slot = mcs.cdpPort - 9340;
  // Three IMUs, from the simulator's next start (with two, its third compass makes MCS's Gyro /
  // Accel show a third one reading 0): start the app a second time in a new scratch folder.
  const third = { INS_ACC3OFFS_X: 0.001, INS_ACC3OFFS_Y: 0.001, INS_ACC3OFFS_Z: 0.001, INS_ACC3SCAL_X: 1.001, INS_ACC3SCAL_Y: 1.001, INS_ACC3SCAL_Z: 1.001 };
  await simParams(slot, { SIM_WIND_SPD: 6, SIM_WIND_DIR: 250, SIM_IMU_COUNT: 3, ...third });
  await mcs.screen("plan");
  const plan = mcs.screenContent("plan");
  if (await plan.getByText(/^0 items$/).count()) {
    await mcs.mapsDrawn("plan");
    const box = await plan.locator(".map-canvas:visible").first().boundingBox();
    const alt = plan.locator("label").filter({ hasText: "Default Alt" }).locator("input");
    for (const [x, y, m] of [
      [700, 90, 100],
      [830, 60, 150],
      [930, 180, 80],
      [900, 330, 120],
      [760, 360, 60],
    ]) {
      await alt.fill(String(m));
      await alt.press("Enter");
      await page.mouse.click(box.x + x, box.y + y);
    }
    await expect(plan.getByText(/^5 items$/)).toBeVisible();
  }
  await mcs.screen("data");
  await mcs.tab("Actions").click();
  const actions = mcs.group("Actions");
  const mode = async (name) => {
    await actions.locator("select:has(option:text-is('Takeoff'))").selectOption({ label: name });
    await actions.getByRole("button", { name: "Set Mode" }).click();
    await expect(actions.getByText(new RegExp(`current: ${name}`, "i"))).toBeVisible({ timeout: 15_000 });
  };
  if (await actions.getByText("DISARMED").count()) {
    await mcs.screen("plan");
    await plan.getByRole("button", { name: /Write$/ }).click();
    await mcs.screen("data");
  }
  await expect(actions.getByRole("button", { name: "Restart Mission" })).toBeEnabled({ timeout: 30_000 });
  if (await actions.getByText("DISARMED").count()) {
    await mode("Takeoff");
    // Refused until the simulator has its position (about a minute after it starts).
    await expect(async () => {
      await mcs.confirmTwice("Arm");
      await expect(actions.getByText("DISARMED")).toHaveCount(0, { timeout: 5000 });
    }).toPass({ timeout: 120_000 });
    await mcs.tab("Quick").click();
    await expect.poll(() => number(mcs, "Altitude"), { timeout: 90_000 }).toBeGreaterThan(40);
    await mcs.tab("Actions").click();
  }
  await mode("Auto");
  await actions.getByRole("button", { name: "Restart Mission" }).click();
  const sure = actions.getByRole("button", { name: "Restart from 1?" });
  await expect(sure)
    .toBeVisible({ timeout: 2000 })
    .then(
      () => sure.click(),
      () => {},
    );
  await mcs.tab("Quick").click();
}

/** A panel's window (tabs and content) as a clip of the page: maps and graphs are drawn over it. */
export async function clipOf(mcs, title) {
  return { clip: await mcs.group(title).boundingBox() };
}

export default async (t) => {
  const { mcs, page, pic, expect } = t;
  await flying(t);
  const stopTraffic = await traffic(2);
  try {
    const map = mcs.screenContent("data").locator(".map-panel:visible").first();
    const button = (name) => map.getByRole("button", { name, exact: true });
    const layers = button("Layers");
    const panel = page.locator(".map-layers-panel");
    const zoomTo = async (level) => {
      for (let i = 0; i < 12; i++) {
        const now = Number(await map.locator(".map-zoom-level").innerText());
        if (Math.abs(now - level) < 0.5) break;
        await button(now > level ? "Zoom out" : "Zoom in").click();
        await page.waitForTimeout(500);
      }
      await mcs.mapsDrawn("data");
    };
    const overlay = async (label) => {
      await layers.click();
      await panel.getByLabel("Map overlay").selectOption({ label });
      await layers.click();
      await expect(panel).toHaveCount(0);
    };
    const jump = async (where) => {
      await map
        .locator("canvas")
        .first()
        .click({ button: "right", position: { x: 500, y: 620 } });
      await mcs.openMenu().getByText("Jump to…").click();
      await page.getByRole("dialog", { name: "Jump to" }).getByRole("textbox").fill(where);
      await page.keyboard.press("Enter");
      await page.waitForTimeout(1000);
    };

    // The whole mission in view, the track most of the way round it.
    await button("Clear track").click();
    await button("Follow").click();
    await jump("41.8590, -87.6035");
    await zoomTo(15);
    await expect(map.locator(".map-adsb")).toHaveCount(3, { timeout: 20_000 });
    await expect.poll(() => number(mcs, "Dist to Home"), { timeout: 90_000 }).toBeGreaterThan(690);
    await page.waitForTimeout(8000);
    await pic(map, "maps/flight-map");

    // An aircraft's details, cropped round it.
    const demo = map.locator(".map-adsb").filter({ hasText: "DEMO02" });
    await demo.hover();
    await expect(map.locator(".adsb-tip")).toBeVisible();
    const at = await demo.boundingBox();
    await pic(page, "maps/traffic", { clip: { x: at.x - 260, y: at.y - 130, width: 520, height: 260 } });

    // Measuring over the water south of the mission.
    const box = await map.boundingBox();
    const go = (x, y) => page.mouse.move(box.x + x, box.y + y, { steps: 4 });
    await go(300, 560);
    await page.mouse.click(box.x + 300, box.y + 560, { button: "right" });
    await mcs.openMenu().getByText("Measure distance from here").click();
    await go(470, 650);
    await page.mouse.click(box.x + 470, box.y + 650);
    await go(780, 610);
    await page.mouse.click(box.x + 780, box.y + 610);
    await page.keyboard.press("Enter");
    await go(600, 480);
    await pic(page, "maps/measure", { clip: { x: box.x + 180, y: box.y + 400, width: 700, height: 300 } });
    await page.mouse.click(box.x + 300, box.y + 560, { button: "right" });
    await mcs.openMenu().getByText("Clear measurement").click();

    // Taller, so the whole Layers panel fits.
    await page.setViewportSize({ width: 1440, height: 960 });
    await layers.click();
    await pic(panel, "maps/layers");
    await panel.getByRole("checkbox", { name: "Expected path" }).check();
    await layers.click();
    await page.setViewportSize({ width: 1440, height: 810 });
    // Closer, to see the corners rounded; without the track, which the plane flies along it.
    await zoomTo(16);
    await button("Clear track").click();
    await pic(map, "maps/expected-path");
    await layers.click();
    await panel.getByRole("checkbox", { name: "Expected path" }).uncheck();
    await layers.click();

    await overlay("Sectional");
    await zoomTo(11);
    await expect(map.getByText(/^VFR chart .*valid to/)).toBeVisible({ timeout: 40_000 });
    await mcs.mapsDrawn("data");
    await pic(map, "maps/sectional");

    await overlay("NOAA Radar");
    await zoomTo(7);
    await expect(map.getByText(/Latest radar frame/i)).toBeVisible({ timeout: 40_000 });
    await mcs.mapsDrawn("data");
    await pic(map, "maps/radar");
    await overlay("No overlay");

    // 3D, from the Orbit camera, over the map.
    await jump("41.8590, -87.6035");
    await button("3D").click();
    await expect(button("Orbit")).toBeVisible();
    await layers.click();
    await panel.getByLabel("Ground").selectOption({ label: "Map" });
    await layers.click();
    await page.waitForTimeout(15_000);
    await pic(map, "maps/3d");
    await button("3D").click();

    await (await mcs.tabMenu("HUD")).getByRole("menuitemradio", { name: "Synthetic Vision" }).click();
    await page.waitForTimeout(12_000);
    await pic(page, "maps/synthetic-vision", await clipOf(mcs, "HUD"));
    await (await mcs.tabMenu("HUD")).getByRole("menuitemradio", { name: "Horizon" }).click();
  } finally {
    stopTraffic();
  }
};
