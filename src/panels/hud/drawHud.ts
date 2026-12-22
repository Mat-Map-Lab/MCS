// Pure canvas drawing for the HUD (no React). The artificial horizon, pitch ladder and aircraft
// symbol are the fixed background; everything else is a movable widget (hudWidgets.ts) placed
// by the saved layout. Looks like Mission Planner's HUD by default so it reads the same.
import { t } from "@lingui/core/macro";
import { type HudData, type HudLayout, HUD_WIDGETS, type WidgetBox, type WidgetDef, font, hudUnit, pixelsPerDegree, text, widgetBox } from "./hudWidgets";

import { DEFAULT_HORIZON, type HorizonStyle } from "./horizonStyle";

const deg = Math.PI / 180;

/** EKF_STATUS_FLAGS (ArduPilot EKF_STATUS_REPORT) and ESTIMATOR_STATUS_FLAGS (PX4
 *  ESTIMATOR_STATUS) share these bits (MAVLink ardupilotmega.xml / common.xml): 16, "horizontal
 *  position (absolute) estimate is good"; 128, constant position mode, "does not know its
 *  absolute or relative position". */
const POS_HORIZ_ABS = 16;
const CONST_POS_MODE = 128;

/** Connected but its position is lost, whatever the source (GPS or not): no position reported
 *  yet, or the estimator says its absolute horizontal position isn't good (or it is in constant
 *  position mode). Without an estimator report (a .bin log, a vehicle that sends none) a
 *  reported position counts. */
export function noPosition(v: { hasPosition: boolean; ekf: { flags: number } | null }): boolean {
  if (!v.hasPosition) return true;
  if (!v.ekf) return false;
  return (v.ekf.flags & POS_HORIZ_ABS) === 0 || (v.ekf.flags & CONST_POS_MODE) !== 0;
}

/** Draws the HUD and returns the boxes of the widgets that drew something (for clicks). */
export function drawHud(ctx: CanvasRenderingContext2D, W: number, H: number, layout: HudLayout, d: HudData, widgets: WidgetDef[] = HUD_WIDGETS): WidgetBox[] {
  ctx.save();
  ctx.clearRect(0, 0, W, H);
  ctx.textBaseline = "middle";
  const u = hudUnit(W, H);
  const roll = d.v?.roll ?? 0;
  const pitch = d.v?.pitch ?? 0;

  drawHorizon(ctx, W, H, roll, pitch, u, d.horizon ?? DEFAULT_HORIZON, d.horizonImage ?? null, d.overlay ?? false);
  drawAircraftSymbol(ctx, W / 2, H / 2, u);

  const drawn: WidgetBox[] = [];
  const wd: HudData = { ...d, ppd: pixelsPerDegree(H) };
  for (const def of widgets) {
    const p = layout[def.id];
    if (!p?.visible) continue;
    const box = widgetBox(def, p, W, H);
    wd.place = { x: box.x, y: box.y, W, H };
    ctx.save();
    ctx.translate(box.x, box.y);
    ctx.textBaseline = "middle";
    let ok: boolean | void = true;
    try {
      ok = def.draw(ctx, box.w, box.h, u * p.scale, wd);
    } catch (e) {
      // One broken widget must not take the whole HUD down.
      console.error(`HUD widget ${def.id}`, e);
    }
    ctx.restore();
    if (ok !== false) drawn.push(box);
  }

  // No data overlays (not part of the layout).
  if (!d.editing) {
    if (!d.v) overlay(ctx, W, H, u, t`NO VEHICLE`, t`Connect using the controls at the top right`, "#e0e0e0");
    else if (!d.v.connected) {
      const seconds = (d.v.msSinceHeartbeat / 1000).toFixed(0);
      overlay(ctx, W, H, u, t`LINK LOST`, t`No heartbeat for ${seconds} s`, "#ff4040");
    }
    // A banner, not dimmed: the attitude indicator under it is what is left to fly by.
    else if (d.positionNeeded && noPosition(d.v)) {
      banner(ctx, W, u, bannerY(H, u, drawn.find((b) => b.id === "armed") ?? null, !!d.v.armed), t`NO POSITION`, t`Position lost: attitude only`, "#ffb020");
    }
  }
  ctx.restore();
  return drawn;
}

function drawHorizon(
  ctx: CanvasRenderingContext2D,
  W: number,
  H: number,
  roll: number,
  pitch: number,
  u: number,
  style: HorizonStyle,
  image: HTMLImageElement | null,
  overlay: boolean,
) {
  const ppd = pixelsPerDegree(H);
  const big = Math.hypot(W, H) * 2;
  ctx.save();
  ctx.translate(W / 2, H / 2);
  ctx.rotate(-roll * deg);
  ctx.translate(0, pitch * ppd);

  // Sky / ground colors (also what shows beyond the edges of a background image); none over a
  // scene that already shows them.
  if (!overlay) {
    const sky = ctx.createLinearGradient(0, -H, 0, 0);
    sky.addColorStop(0, style.skyTop);
    sky.addColorStop(1, style.skyBottom);
    ctx.fillStyle = sky;
    ctx.fillRect(-big, -big, big * 2, big);
    const ground = ctx.createLinearGradient(0, 0, 0, H);
    ground.addColorStop(0, style.groundTop);
    ground.addColorStop(1, style.groundBottom);
    ctx.fillStyle = ground;
    ctx.fillRect(-big, 0, big * 2, big);
  }

  // Background image: centered on the horizon, wide enough to cover the HUD at any bank angle;
  // it rolls and pitches with the horizon like the colors do.
  if (!overlay && image && image.naturalWidth > 0) {
    const w = Math.hypot(W, H) * 1.05;
    const h = w * (image.naturalHeight / image.naturalWidth);
    ctx.drawImage(image, -w / 2, -h / 2, w, h);
  }

  if (style.showHorizonLine) {
    ctx.strokeStyle = style.horizonLine;
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(-big, 0);
    ctx.lineTo(big, 0);
    ctx.stroke();
  }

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

/** Where the banner's title goes: 0.3 H, unless that lands on the Armed state widget's text
 *  (DISARMED / ARMED, wherever the layout put it): then just above that text, or just below it
 *  when there's no room above (the roll arc and heading). The banner spans 15 u above its title
 *  line to 29 u below (its second line). */
export function bannerY(H: number, u: number, armed: WidgetBox | null, isArmed: boolean): number {
  const y = H * 0.3;
  if (!armed) return y;
  const k = armed.h / 70; // the widget is 70 k tall
  const half = ((isArmed ? 60 : 27) / 2 + 2) * k;
  const top = armed.y + armed.h / 2 - half;
  const bottom = armed.y + armed.h / 2 + half;
  if (y + 29 * u < top || y - 15 * u > bottom) return y;
  const above = top - 4 * u - 29 * u;
  return above - 15 * u >= H * 0.12 ? above : bottom + 4 * u + 15 * u;
}

/** A warning over the upper part of the horizon, the HUD left undimmed under it. */
function banner(ctx: CanvasRenderingContext2D, W: number, u: number, y: number, title: string, sub: string, color: string) {
  ctx.save();
  ctx.textAlign = "center";
  ctx.font = font(u, 30, 700);
  text(ctx, title, W / 2, y, color);
  ctx.font = font(u, 13, 500);
  text(ctx, sub, W / 2, y + 22 * u, "#ddd");
  ctx.restore();
}
