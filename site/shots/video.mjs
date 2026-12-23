// Pictures for "Video". Needs the plane simulator (app.mjs start N … plane). The camera is a
// pretend one (MJPEG), on 127.0.0.1 only: a drawn landscape, nobody's real place.
import { createServer } from "node:http";
import { flying } from "./maps.mjs";

/** A JPEG picture of a view from the air, drawn in the page. */
const drawFrame = (page) =>
  page.evaluate(() => {
    const [w, h] = [1280, 720];
    const c = Object.assign(document.createElement("canvas"), { width: w, height: h });
    const g = c.getContext("2d");
    const sky = g.createLinearGradient(0, 0, 0, 300);
    sky.addColorStop(0, "#4a86c5");
    sky.addColorStop(1, "#cfe3f2");
    g.fillStyle = sky;
    g.fillRect(0, 0, w, 300);
    g.fillStyle = "#5d8a4a";
    g.fillRect(0, 300, w, h - 300);
    // Fields, wider the nearer they are, and a road between them.
    for (let row = 0; row < 7; row++) {
      const [top, bottom] = [row, row + 1].map((r) => 300 + 420 * (r / 7) ** 1.7);
      for (let k = -8; k < 8; k++) {
        const x = (n, y) => w / 2 + n * (60 + (y - 300) * 0.9);
        g.fillStyle = `hsl(${70 + ((k * 37 + row * 53) & 63)} 38% ${32 + ((k * 17 + row * 29) & 15)}%)`;
        g.beginPath();
        g.moveTo(x(k, top), top);
        g.lineTo(x(k + 1, top), top);
        g.lineTo(x(k + 1, bottom), bottom);
        g.lineTo(x(k, bottom), bottom);
        g.fill();
      }
    }
    g.fillStyle = "#8d8d88";
    g.beginPath();
    g.moveTo(w / 2 - 4, 300);
    g.lineTo(w / 2 + 4, 300);
    g.lineTo(w / 2 + 70, h);
    g.lineTo(w / 2 - 70, h);
    g.fill();
    return c.toDataURL("image/jpeg", 0.85).split(",")[1];
  });

export default async (t) => {
  const { mcs, page, pic, expect } = t;
  const frame = Buffer.from(await drawFrame(page), "base64");
  const camera = createServer((q, r) => {
    r.writeHead(200, { "Content-Type": "multipart/x-mixed-replace; boundary=frame" });
    const timer = setInterval(() => {
      r.write(`--frame\r\nContent-Type: image/jpeg\r\nContent-Length: ${frame.length}\r\n\r\n`);
      r.write(frame);
      r.write("\r\n");
    }, 100);
    q.on("close", () => clearInterval(timer));
  });
  await new Promise((done) => camera.listen(0, "127.0.0.1", done));
  try {
    await flying(t);
    const menu = await mcs.windowMenu("Quick");
    await menu.locator(".module-row", { has: page.getByText("Video", { exact: true }) }).click();
    const panel = mcs.screenContent("data").locator(".video-panel");

    await panel.getByRole("textbox", { name: "Address" }).fill("rtsp://192.168.144.25:8554/main.264");
    await panel.getByLabel("User name (if needed)").fill("pilot");
    await panel.getByLabel("Password").fill("example");
    await pic(panel.locator(".video-form"), "video/rtsp");

    await panel.getByRole("button", { name: "Web stream" }).click();
    await panel.getByRole("textbox", { name: "Address" }).fill(`http://127.0.0.1:${camera.address().port}/camera`);
    await panel.getByRole("button", { name: "Watch" }).click();
    await expect(panel.locator("canvas")).toBeVisible();
    // Off the picture, so the bar over it goes.
    await page.mouse.move(2, 2);
    await pic(page, "video/panel");

    await mcs.settingsPage("Video streams");
    const streams = mcs.screenContent("system").locator(".system-settings");
    await streams.getByRole("button", { name: /^Edit / }).click();
    await streams.getByRole("textbox", { name: "Name", exact: true }).fill("Nose camera");
    await streams.getByRole("button", { name: "Save" }).click();
    await streams.getByRole("button", { name: "Add a stream" }).click();
    await streams.getByRole("textbox", { name: "Address" }).fill("rtsp://192.168.144.25:8554/main.264");
    await streams.getByRole("textbox", { name: "Name", exact: true }).fill("Gimbal");
    await streams.getByRole("button", { name: "Save" }).click();
    const box = await streams.boundingBox();
    await pic(page, "video/streams", { clip: { ...box, height: 210 } });

    await mcs.screen("data");
    await (await mcs.tabMenu("HUD")).getByRole("menuitemradio", { name: "Nose camera" }).click();
    const hud = mcs.screenContent("data").locator(".hud-host");
    await expect(hud.locator(".hud-video > canvas").first()).toBeVisible();
    await page.mouse.move(2, 2);
    await page.waitForTimeout(1000);
    await pic(hud, "video/hud");
    await (await mcs.tabMenu("HUD")).getByRole("menuitemradio", { name: "Horizon" }).click();
  } finally {
    camera.closeAllConnections();
    camera.close();
  }
};
