// Pure canvas drawing for the HUD (no React). The artificial horizon, pitch ladder and aircraft
// symbol are the fixed background; everything else is a movable widget (hudWidgets.ts) placed
// by the saved layout. Looks like Mission Planner's HUD by default so it reads the same.
import { type HudData, type HudLayout, HUD_WIDGETS, type WidgetBox, font, hudUnit, text, widgetBox } from "./hudWidgets";

const SKY_TOP = "#0f4fa8";
const SKY_BOTTOM = "#5aa0f0";
const GROUND_TOP = "#9a6a33";
const GROUND_BOTTOM = "#4a3014";
const deg = Math.PI / 180;

/** Draws the HUD and returns the boxes of the widgets that drew something (for clicks). */
export function drawHud(ctx: CanvasRenderingContext2D, W: number, H: number, layout: HudLayout, d: HudData): WidgetBox[] {
  ctx.save();
  ctx.clearRect(0, 0, W, H);
  ctx.textBaseline = "middle";
  const u = hudUnit(W, H);
  const roll = d.v?.roll ?? 0;
  const pitch = d.v?.pitch ?? 0;

  drawHorizon(ctx, W, H, roll, pitch, u);
  drawAircraftSymbol(ctx, W / 2, H / 2, u);

  const drawn: WidgetBox[] = [];
  for (const def of HUD_WIDGETS) {
    const p = layout[def.id];
    if (!p?.visible) continue;
    const box = widgetBox(def, p, W, H);
    ctx.save();
    ctx.translate(box.x, box.y);
    ctx.textBaseline = "middle";
    let ok: boolean | void = true;
    try {
      ok = def.draw(ctx, box.w, box.h, u * p.scale, d);
    } catch (e) {
      // One broken widget must not take the whole HUD down.
      console.error(`HUD widget ${def.id}`, e);
    }
    ctx.restore();
    if (ok !== false) drawn.push(box);
  }

  // No data overlays (not part of the layout).
  if (!d.editing) {
    if (!d.v) overlay(ctx, W, H, u, "NO VEHICLE", "Connect using the controls at the top right", "#e0e0e0");
    else if (!d.v.connected)
      overlay(ctx, W, H, u, "LINK LOST", `No heartbeat for ${(d.v.msSinceHeartbeat / 1000).toFixed(0)} s`, "#ff4040");
  }
  ctx.restore();
  return drawn;
}

function drawHorizon(ctx: CanvasRenderingContext2D, W: number, H: number, roll: number, pitch: number, u: number) {
  const ppd = H / 50;
  const big = Math.hypot(W, H) * 2;
  ctx.save();
  ctx.translate(W / 2, H / 2);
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
  ctx.font = font(u, 11);
  ctx.lineWidth = 1.5;
  for (let p = -90; p <= 90; p += 5) {
    if (p === 0 || Math.abs(p - pitch) > 17) continue; // clear of the roll arc labels
    const y = -p * ppd;
    const half = p % 10 === 0 ? W * 0.09 : W * 0.04;
    ctx.strokeStyle = "rgba(255,255,255,0.9)";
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

function drawAircraftSymbol(ctx: CanvasRenderingContext2D, cx: number, cy: number, u: number) {
  const w = 67 * u;
  ctx.save();
  ctx.strokeStyle = "#ff2020";
  ctx.lineWidth = 4 * Math.min(u, 1.5);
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

function overlay(ctx: CanvasRenderingContext2D, W: number, H: number, u: number, title: string, sub: string, color: string) {
  ctx.save();
  ctx.fillStyle = "rgba(0,0,0,0.45)";
  ctx.fillRect(0, 0, W, H);
  ctx.textAlign = "center";
  ctx.font = font(u, 44, 700);
  text(ctx, title, W / 2, H / 2 - 12 * u, color);
  ctx.font = font(u, 14, 500);
  text(ctx, sub, W / 2, H / 2 + 26 * u, "#ddd");
  ctx.restore();
}
