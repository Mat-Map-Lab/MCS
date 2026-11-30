// Pure canvas drawing for the HUD (no React). Layout follows Mission Planner's HUD so it reads
// the same at a glance: artificial horizon + pitch ladder, roll scale on top, heading tape,
// speed tape left, altitude tape right, battery / GPS / mode along the bottom.
import type { VehicleState } from "../../core/types";
import { type UnitSystem, convert, unit } from "../../core/units";

export interface HudExtras {
  units: UnitSystem;
  /** Latest status text to flash on the HUD, if recent. */
  message: { text: string; severity: number } | null;
}

const FONT = "Segoe UI, system-ui, sans-serif";
const SKY_TOP = "#0f4fa8";
const SKY_BOTTOM = "#5aa0f0";
const GROUND_TOP = "#9a6a33";
const GROUND_BOTTOM = "#4a3014";
const TAPE_BG = "rgba(0,0,0,0.38)";
const GPS_FIX = ["No GPS", "No Fix", "2D Fix", "3D Fix", "3D DGPS", "RTK Float", "RTK Fixed", "Static", "PPP"];

const deg = Math.PI / 180;

export function drawHud(ctx: CanvasRenderingContext2D, W: number, H: number, v: VehicleState | null, x: HudExtras) {
  ctx.save();
  ctx.clearRect(0, 0, W, H);
  ctx.textBaseline = "middle";
  const cx = W / 2;
  const cy = H / 2;
  const pxPerDeg = H / 50;
  const roll = v?.roll ?? 0;
  const pitch = v?.pitch ?? 0;

  drawHorizon(ctx, W, H, cx, cy, roll, pitch, pxPerDeg);
  drawRollScale(ctx, cx, cy, Math.min(W, H) * 0.4, roll);
  drawAircraftSymbol(ctx, cx, cy, W);

  const top = 30;
  const bottom = H - 46;
  const speedIsAir = v ? ["plane", "vtol"].includes(v.vehicleClass) : true;
  const speed = v ? (speedIsAir ? v.airspeed : v.groundspeed) : 0;
  drawHeadingTape(ctx, W, top, v?.heading ?? 0);
  drawTape(ctx, "left", 0, top + 6, 62, bottom - top - 12, convert("speed", speed, x.units), 5, 1);
  drawTape(ctx, "right", W - 62, top + 6, 62, bottom - top - 12, convert("alt", v?.altRel ?? 0, x.units), 20, 2);
  drawVsi(ctx, W - 74, cy, Math.min(120, (bottom - top) / 2 - 20), v?.climb ?? 0);

  // Small readouts above the bottom band.
  ctx.font = `600 12px ${FONT}`;
  ctx.fillStyle = "#fff";
  ctx.textAlign = "left";
  const su = unit("speed", x.units).label;
  if (v) {
    text(ctx, `AS ${convert("speed", v.airspeed, x.units).toFixed(1)}  GS ${convert("speed", v.groundspeed, x.units).toFixed(1)} ${su}`, 70, bottom - 12);
    ctx.textAlign = "right";
    const du = unit("dist", x.units).label;
    text(ctx, `WP ${v.currentWp}  ${convert("dist", v.wpDist, x.units).toFixed(0)} ${du}`, W - 82, bottom - 12);
  }

  drawBottomBand(ctx, W, H, v);

  // Armed state, Mission Planner style: big red DISARMED in the middle.
  if (v && !v.armed) {
    ctx.textAlign = "center";
    ctx.font = `700 ${Math.round(Math.max(16, H / 14))}px ${FONT}`;
    text(ctx, "DISARMED", cx, cy + H * 0.2, "#ff3030");
  } else if (v && v.armed) {
    ctx.textAlign = "center";
    ctx.font = `700 ${Math.round(Math.max(13, H / 22))}px ${FONT}`;
    text(ctx, "ARMED", cx, cy + H * 0.2, "#30ff60");
  }

  if (x.message) {
    ctx.textAlign = "center";
    ctx.font = `600 ${Math.round(Math.max(12, H / 26))}px ${FONT}`;
    const color = x.message.severity <= 3 ? "#ff5050" : x.message.severity === 4 ? "#ffd040" : "#ffffff";
    text(ctx, x.message.text, cx, cy + H * 0.29, color);
  }

  // No data overlays.
  if (!v) {
    overlay(ctx, W, H, "NO VEHICLE", "Connect using the controls at the top right", "#e0e0e0");
  } else if (!v.connected) {
    overlay(ctx, W, H, "LINK LOST", `No heartbeat for ${(v.msSinceHeartbeat / 1000).toFixed(0)} s`, "#ff4040");
  }
  ctx.restore();
}

function text(ctx: CanvasRenderingContext2D, s: string, x: number, y: number, color = "#fff") {
  ctx.lineWidth = 3;
  ctx.strokeStyle = "rgba(0,0,0,0.7)";
  ctx.strokeText(s, x, y);
  ctx.fillStyle = color;
  ctx.fillText(s, x, y);
}

function drawHorizon(ctx: CanvasRenderingContext2D, W: number, H: number, cx: number, cy: number, roll: number, pitch: number, ppd: number) {
  const big = Math.hypot(W, H) * 2;
  ctx.save();
  ctx.translate(cx, cy);
  ctx.rotate(-roll * deg);
  ctx.translate(0, pitch * ppd);

  const sky = ctx.createLinearGradient(0, -H, 0, 0);
  sky.addColorStop(0, SKY_TOP);
  sky.addColorStop(1, SKY_BOTTOM);
  ctx.fillStyle = sky;
  ctx.fillRect(-big, -big, big * 2, big);
  const ground = ctx.createLinearGradient(0, 0, 0, H);
  ground.addColorStop(0, GROUND_TOP);
  ground.addColorStop(1, GROUND_BOTTOM);
  ctx.fillStyle = ground;
  ctx.fillRect(-big, 0, big * 2, big);

  ctx.strokeStyle = "#fff";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.moveTo(-big, 0);
  ctx.lineTo(big, 0);
  ctx.stroke();

  // Pitch ladder, only the rungs near the current pitch.
  ctx.font = `600 11px ${FONT}`;
  ctx.lineWidth = 1.5;
  for (let p = -90; p <= 90; p += 5) {
    if (p === 0 || Math.abs(p - pitch) > 22) continue;
    const y = -p * ppd;
    const half = p % 10 === 0 ? W * 0.09 : W * 0.04;
    ctx.beginPath();
    ctx.moveTo(-half, y);
    ctx.lineTo(half, y);
    ctx.stroke();
    if (p % 10 === 0) {
      ctx.textAlign = "right";
      text(ctx, String(p), -half - 4, y);
      ctx.textAlign = "left";
      text(ctx, String(p), half + 4, y);
    }
  }
  ctx.restore();
}

function drawRollScale(ctx: CanvasRenderingContext2D, cx: number, cy: number, r: number, roll: number) {
  ctx.save();
  ctx.translate(cx, cy);
  ctx.strokeStyle = "#fff";
  ctx.fillStyle = "#fff";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.arc(0, 0, r, (-90 - 60) * deg, (-90 + 60) * deg);
  ctx.stroke();
  for (const a of [-60, -45, -30, -20, -10, 0, 10, 20, 30, 45, 60]) {
    const len = a % 30 === 0 ? 12 : 7;
    const t = (a - 90) * deg;
    ctx.beginPath();
    ctx.moveTo(Math.cos(t) * r, Math.sin(t) * r);
    ctx.lineTo(Math.cos(t) * (r - len), Math.sin(t) * (r - len));
    ctx.stroke();
  }
  // Pointer rotates with the horizon.
  ctx.rotate(-roll * deg);
  ctx.fillStyle = "#ffd000";
  ctx.beginPath();
  ctx.moveTo(0, -r + 2);
  ctx.lineTo(-8, -r + 16);
  ctx.lineTo(8, -r + 16);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}

function drawAircraftSymbol(ctx: CanvasRenderingContext2D, cx: number, cy: number, W: number) {
  const w = Math.max(40, W * 0.12);
  ctx.save();
  ctx.strokeStyle = "#ff2020";
  ctx.lineWidth = 4;
  ctx.lineCap = "round";
  ctx.beginPath();
  ctx.moveTo(cx - w, cy);
  ctx.lineTo(cx - w * 0.35, cy);
  ctx.lineTo(cx - w * 0.17, cy + w * 0.18);
  ctx.lineTo(cx, cy);
  ctx.lineTo(cx + w * 0.17, cy + w * 0.18);
  ctx.lineTo(cx + w * 0.35, cy);
  ctx.lineTo(cx + w, cy);
  ctx.stroke();
  ctx.restore();
}

function drawHeadingTape(ctx: CanvasRenderingContext2D, W: number, h: number, heading: number) {
  const tapeW = W * 0.7;
  const x0 = (W - tapeW) / 2;
  const ppd = tapeW / 70; // ±35° visible
  ctx.save();
  ctx.fillStyle = TAPE_BG;
  ctx.fillRect(x0, 0, tapeW, h);
  ctx.beginPath();
  ctx.rect(x0, 0, tapeW, h);
  ctx.clip();
  ctx.strokeStyle = "#fff";
  ctx.lineWidth = 1.5;
  ctx.font = `600 11px ${FONT}`;
  ctx.textAlign = "center";
  const names: Record<number, string> = { 0: "N", 45: "NE", 90: "E", 135: "SE", 180: "S", 225: "SW", 270: "W", 315: "NW" };
  const start = Math.floor((heading - 40) / 5) * 5;
  for (let d = start; d <= heading + 40; d += 5) {
    const x = W / 2 + (d - heading) * ppd;
    const n = ((d % 360) + 360) % 360;
    const major = n % 15 === 0;
    ctx.beginPath();
    ctx.moveTo(x, h);
    ctx.lineTo(x, h - (major ? 9 : 5));
    ctx.stroke();
    if (major) text(ctx, names[n] ?? String(n), x, 10, names[n] ? "#ffd000" : "#fff");
  }
  ctx.restore();
  // Current heading box.
  ctx.save();
  ctx.fillStyle = "#000";
  ctx.strokeStyle = "#fff";
  ctx.lineWidth = 1;
  ctx.fillRect(W / 2 - 22, h - 2, 44, 18);
  ctx.strokeRect(W / 2 - 22, h - 2, 44, 18);
  ctx.font = `700 12px ${FONT}`;
  ctx.textAlign = "center";
  ctx.fillStyle = "#fff";
  ctx.fillText(String(Math.round(((heading % 360) + 360) % 360)).padStart(3, "0"), W / 2, h + 7);
  ctx.restore();
}

/** Vertical tape (speed or altitude). `major` = labelled tick spacing, `minor` = small ticks. */
function drawTape(ctx: CanvasRenderingContext2D, side: "left" | "right", x: number, y: number, w: number, h: number, value: number, major: number, minorDiv: number) {
  const cy = y + h / 2;
  const range = major * 5; // visible units top to bottom
  const ppu = h / range;
  ctx.save();
  ctx.fillStyle = TAPE_BG;
  ctx.fillRect(x, y, w, h);
  ctx.beginPath();
  ctx.rect(x, y, w, h);
  ctx.clip();
  ctx.strokeStyle = "#fff";
  ctx.lineWidth = 1.5;
  ctx.font = `600 11px ${FONT}`;
  const step = major / (minorDiv * 2);
  const start = Math.floor((value - range / 2) / step) * step;
  const edge = side === "left" ? x + w : x;
  const dir = side === "left" ? -1 : 1;
  ctx.textAlign = side === "left" ? "right" : "left";
  for (let t = start; t <= value + range / 2; t += step) {
    const ty = cy - (t - value) * ppu;
    const isMajor = Math.abs(t / major - Math.round(t / major)) < 1e-6;
    ctx.beginPath();
    ctx.moveTo(edge, ty);
    ctx.lineTo(edge + dir * (isMajor ? 10 : 5), ty);
    ctx.stroke();
    if (isMajor) text(ctx, String(Math.round(t)), edge + dir * 13, ty);
  }
  ctx.restore();
  // Value box.
  ctx.save();
  ctx.fillStyle = "#000";
  ctx.strokeStyle = "#fff";
  ctx.lineWidth = 1;
  ctx.fillRect(x + 2, cy - 11, w - 4, 22);
  ctx.strokeRect(x + 2, cy - 11, w - 4, 22);
  ctx.font = `700 13px ${FONT}`;
  ctx.textAlign = "center";
  ctx.fillStyle = "#fff";
  ctx.fillText(value.toFixed(Math.abs(value) < 100 ? 1 : 0), x + w / 2, cy);
  ctx.restore();
}

function drawVsi(ctx: CanvasRenderingContext2D, x: number, cy: number, half: number, climb: number) {
  const clamped = Math.max(-5, Math.min(5, climb)) / 5; // ±5 m/s full scale
  ctx.save();
  ctx.fillStyle = TAPE_BG;
  ctx.fillRect(x, cy - half, 8, half * 2);
  ctx.fillStyle = climb >= 0 ? "#30ff60" : "#ff8030";
  const len = -clamped * half;
  ctx.fillRect(x + 1, Math.min(cy, cy + len), 6, Math.abs(len));
  ctx.restore();
}

function drawBottomBand(ctx: CanvasRenderingContext2D, W: number, H: number, v: VehicleState | null) {
  const h = 46;
  const y = H - h;
  ctx.save();
  ctx.fillStyle = "rgba(0,0,0,0.5)";
  ctx.fillRect(0, y, W, h);
  ctx.font = `600 12px ${FONT}`;
  ctx.textAlign = "left";
  if (v) {
    const bat = `Bat ${v.batteryVoltage.toFixed(2)}V` +
      (v.batteryCurrent >= 0 ? `  ${v.batteryCurrent.toFixed(1)}A` : "") +
      (v.batteryRemaining >= 0 ? `  ${v.batteryRemaining}%` : "");
    const batColor = v.batteryRemaining >= 0 && v.batteryRemaining < 20 ? "#ff4040" : "#fff";
    text(ctx, bat, 8, y + 14, batColor);
    const gpsColor = v.gpsFix >= 3 ? "#fff" : "#ff4040";
    text(ctx, `GPS: ${GPS_FIX[v.gpsFix] ?? v.gpsFix}  Sats ${v.gpsSats}  HDOP ${v.gpsHdop.toFixed(1)}`, 8, y + 32, gpsColor);
    text(ctx, `Link ${v.linkQuality.toFixed(0)}%`, W * 0.45, y + 32, v.linkQuality < 80 ? "#ffd040" : "#fff");

    ctx.textAlign = "right";
    ctx.font = `700 ${Math.round(Math.max(15, H / 20))}px ${FONT}`;
    text(ctx, v.modeName || "—", W - 10, y + h / 2, "#ffffff");
  }
  ctx.restore();
}

function overlay(ctx: CanvasRenderingContext2D, W: number, H: number, title: string, sub: string, color: string) {
  ctx.save();
  ctx.fillStyle = "rgba(0,0,0,0.45)";
  ctx.fillRect(0, 0, W, H);
  ctx.textAlign = "center";
  ctx.font = `700 ${Math.round(Math.max(18, H / 10))}px ${FONT}`;
  text(ctx, title, W / 2, H / 2 - 12, color);
  ctx.font = `500 13px ${FONT}`;
  text(ctx, sub, W / 2, H / 2 + H / 14, "#ddd");
  ctx.restore();
}
