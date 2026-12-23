// Pictures for "Connections, relay and RTK". Needs the plane simulator (app.mjs start N … plane).
// The second ground station and the NTRIP caster are pretend ones, on 127.0.0.1 only.
import { connect, createServer } from "node:net";

const RELAY_PORT = 14552; // what MCS offers first
const CASTER_PORT = 14573;

/** A ground station's MAVLink 1 heartbeat (system id 254, type GCS). */
function heartbeat(seq) {
  const body = Buffer.from([9, seq & 255, 254, 190, 0, 0, 0, 0, 0, 6, 8, 0, 4, 3]);
  let crc = 0xffff;
  for (const b of [...body, 50]) {
    let t = b ^ (crc & 255);
    t = (t ^ (t << 4)) & 255;
    crc = ((crc >> 8) ^ (t << 8) ^ (t << 3) ^ (t >> 4)) & 0xffff;
  }
  return Buffer.concat([Buffer.from([0xfe]), body, Buffer.from([crc & 255, crc >> 8])]);
}

/** An RTCM 3 frame of message `number`, its contents zero. */
function rtcm(number, len) {
  const frame = Buffer.alloc(3 + len);
  frame[0] = 0xd3;
  frame[1] = len >> 8;
  frame[2] = len & 255;
  frame[3] = number >> 4;
  frame[4] = (number & 15) << 4;
  let crc = 0;
  for (const b of frame) {
    crc ^= b << 16;
    for (let i = 0; i < 8; i++) crc = crc & 0x800000 ? ((crc << 1) ^ 0x1864cfb) & 0xffffff : crc << 1;
  }
  return Buffer.concat([frame, Buffer.from([crc >> 16, (crc >> 8) & 255, crc & 255])]);
}

const SOURCES = [
  "STR;LAKEFRONT;Chicago;RTCM 3.2;1005(1),1074(1),1084(1),1094(1),1124(1),1230(1);2;GPS+GLO+GAL+BDS;Example;USA;41.87;-87.62;0;0;example;none;N;N;5000;",
  "STR;NETWORK;Nearest base;RTCM 3.2;1005(1),1074(1);2;GPS;Example;USA;41.90;-87.65;1;1;example;none;N;N;5000;",
];

/** An NTRIP caster with two streams. */
function caster() {
  const server = createServer((s) => {
    s.on("error", () => {});
    s.once("data", (d) => {
      if (/^GET \/ /.test(String(d))) return s.end(`SOURCETABLE 200 OK\r\nContent-Type: text/plain\r\n\r\n${SOURCES.join("\r\n")}\r\nENDSOURCETABLE\r\n`);
      s.write("ICY 200 OK\r\n");
      const send = () =>
        [
          [1005, 19],
          [1074, 180],
          [1084, 150],
          [1094, 160],
          [1124, 140],
          [1230, 6],
        ].forEach(([n, len]) => s.write(rtcm(n, len)));
      send();
      const timer = setInterval(send, 1000);
      s.on("close", () => clearInterval(timer));
    });
  });
  return new Promise((resolve) => server.listen(CASTER_PORT, "127.0.0.1", () => resolve(server)));
}

export default async ({ mcs, page, pic, expect }) => {
  const conn = mcs.connection();
  // The bar shows how the simulator is connected (app.mjs connects it past the bar).
  await page.evaluate(
    (port) => {
      for (const [key, value] of Object.entries({ port: "TCP", host: "127.0.0.1", tcpPort: port }))
        localStorage.setItem(`mcs.conn.${key}`, JSON.stringify(value));
    },
    5760 + 10 * (mcs.cdpPort - 9340),
  );
  await page.reload();
  /** `box` down to the end of its last visible child: a page's empty space cut off. */
  const cut = async (box) => {
    const b = await box.boundingBox();
    const bottom = await box.evaluate((e) => Math.max(...[...e.children].map((c) => c.getBoundingClientRect().bottom)));
    return { x: b.x, y: b.y, width: b.width, height: Math.min(b.height, bottom - b.y + 16) };
  };
  await expect(conn.locator(".conn-vehicle")).not.toHaveValue("", { timeout: 30_000 });

  const system = mcs.screenContent("system");
  // The relay, open to this PC only before it is turned on.
  await mcs.settingsPage("GCS Relay");
  await system.getByRole("button", { name: "+ TCP server" }).click();
  await system.getByLabel("This PC only (127.0.0.1)").check();
  await system.getByLabel("Port", { exact: true }).fill(String(RELAY_PORT));
  await system.getByLabel("Port", { exact: true }).press("Enter");
  await system.getByLabel("Share the vehicle link with other ground stations").check();
  await expect(system.locator(".relay-state")).toHaveText("Open");
  const other = connect(RELAY_PORT, "127.0.0.1");
  other.on("error", () => {});
  other.resume();
  let seq = 0;
  const beat = setInterval(() => other.write(heartbeat(seq++)), 1000);
  try {
    await expect(system.locator(".relay-clients tbody")).toContainText("254", { timeout: 15_000 });
    await page.mouse.move(5, 805);
    await pic(page, "connections/relay", { clip: await cut(system.locator(".system-settings")) });
  } finally {
    clearInterval(beat);
    other.destroy();
    await system.getByLabel("Share the vehicle link with other ground stations").uncheck();
  }

  // RTK: the base GPS page as it is without one, then a caster.
  await mcs.settingsPage("RTK / GPS Inject");
  // The simulated GPS takes up to a minute to find its position.
  await expect(system.getByText(/^\d{2,} positions$/)).toBeVisible({ timeout: 90_000 });
  await pic(system.locator("section.relay-endpoint"), "connections/rtk-base");
  await pic(system.getByRole("region", { name: "Vehicle GPS" }), "connections/rtk-vehicle-gps");
  const server = await caster();
  try {
    await system.getByRole("button", { name: "NTRIP caster" }).click();
    const type = async (label, text) => {
      await system.getByLabel(label, { exact: true }).fill(text);
      await system.getByLabel(label, { exact: true }).press("Enter");
    };
    await type("Caster", "127.0.0.1");
    await type("Caster port", String(CASTER_PORT));
    await system.getByRole("button", { name: "List mountpoints" }).click();
    await expect(system.locator(".rtk-mounts")).toContainText("LAKEFRONT");
    await pic(system.locator("section.relay-endpoint"), "connections/rtk-ntrip");
    await system
      .getByRole("row", { name: /LAKEFRONT/ })
      .getByRole("button", { name: "Use" })
      .click();
    await system.getByRole("button", { name: "Connect", exact: true }).click();
    await expect(system.locator(".rtk-messages tbody tr")).toHaveCount(6, { timeout: 15_000 });
    await pic(system.locator(".rtk-stream").first(), "connections/rtk-received");
  } finally {
    const disconnect = system.getByRole("button", { name: "Disconnect", exact: true });
    if (await disconnect.isVisible()) await disconnect.click();
    server.close();
  }

  // The bar connected, then not (last: ArduPilot's simulator ends when MCS disconnects, so start
  // it again before another run).
  await mcs.screen("data");
  await page.mouse.move(700, 500);
  await pic(conn, "connections/connected");
  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("disconnect"));
  await expect(conn).toHaveAttribute("data-state", "disconnected");
  await expect(conn.locator(".conn-vehicle")).toContainText("No vehicle");
  await conn.locator(".conn-portnum").fill("5760");
  await page.mouse.move(700, 500);
  await pic(conn, "connections/not-connected");
};
