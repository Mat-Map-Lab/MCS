// HUD widgets: every element on the HUD except the horizon background is a widget that can be
// shown/hidden, moved and resized (LAYOUT screen). A widget's placement is its CENTER as a
// fraction of the HUD's width/height plus a size factor, so a layout fits any panel size.
// Drawing is plain canvas (no React); each widget draws into its own box at (0,0)-(w,h).
import { t } from "@lingui/core/macro";
import { getSetting, setSetting } from "../../core/settings";
import { type AoaZones, DEFAULT_AOA_ZONES, aoaFraction } from "./aoaZones";
import type { HorizonStyle } from "./horizonStyle";
import {
  ALT_SOURCE_TAG,
  type AltTapeSource,
  BAND_COLOR,
  DEFAULT_ALT_SOURCE,
  DEFAULT_SPEED_SOURCE,
  DEFAULT_TARGETS,
  type LimitSpeeds,
  type SpeedBands,
  type SpeedTapeSource,
  type TargetStyle,
  type TargetStyles,
  altTapeValue,
  bandSegments,
  speedTapeValue,
} from "./tapeStyle";
import { type UserItem, getUserItems, itemLabel, itemText, typicalText } from "./userItems";
import type { AirspeedSource, VehicleState } from "../../core/types";
import { type Units, convert, decimalsFor, unit } from "../../core/units";

export interface WidgetPlacement {
  /** Center, as a fraction of the HUD width (0 = left edge, 1 = right edge). */
  x: number;
  /** Center, as a fraction of the HUD height (0 = top, 1 = bottom). */
  y: number;
  /** Size factor (1 = default size). */
  scale: number;
  /** Width factor of an element whose width is set apart from its height (`ownWidth`; `scale` is
   *  then its height). Missing: the same as `scale`. */
  widthScale?: number;
  visible: boolean;
}

export type HudLayout = Record<string, WidgetPlacement>;

export interface HudData {
  v: VehicleState | null;
  units: Units;
  /** Latest status text to flash on the HUD, if recent. */
  message: { text: string; severity: number } | null;
  now: Date;
  /** Show "ARMED": the vehicle armed only a few seconds ago (armTimer.ts). */
  armedBanner?: boolean;
  /** Texts from active logic functions (SYSTEM > Logic Functions), top to bottom. */
  logicTexts?: { text: string; color: string; large: boolean }[];
  /** Color zones of the AOA gauge (LAYOUT; Mission Planner's by default). */
  aoaZones?: AoaZones;
  /** The speed tape's color bands (LAYOUT > Speed tape) and their limits' speeds. */
  speedBands?: { style: SpeedBands; speeds: LimitSpeeds };
  /** The tapes' target markers (LAYOUT > Speed tape / Altitude tape). */
  targets?: TargetStyles;
  /** Which airspeed the speed tape shows (LAYOUT > Speed tape). */
  speedSource?: SpeedTapeSource;
  /** Which altitude the altitude tape shows (LAYOUT > Altitude tape). */
  altSource?: AltTapeSource;
  /** `v` is the layout editor's sample vehicle: user items show sample values. */
  sample?: boolean;
  /** Layout editor: draw conditional widgets (e.g. "Not Ready to Arm") even when not active. */
  editing: boolean;
  /** Sky / ground colors, horizon line and optional background image (LAYOUT > Horizon). */
  horizon?: HorizonStyle;
  /** The decoded background image, when there is one and it has loaded. */
  horizonImage?: HTMLImageElement | null;
  /** Drawn over a scene (the 3D Flight Map's Cockpit camera): no sky, ground or image. */
  overlay?: boolean;
  /** The view needs the vehicle's position (Synthetic Vision): "NO POSITION" while its position is lost (noPosition). */
  positionNeeded?: boolean;
  /** Pixels per degree of the horizon and pitch ladder (set by drawHud), for elements drawn to
   *  line up with them. */
  ppd?: number;
  /** Where the widget being drawn sits (its box's top-left on the HUD) and the HUD's size (set by
   *  drawHud), for an element drawn away from its box that must stay on the HUD. */
  place?: { x: number; y: number; W: number; H: number };
}

export interface WidgetDef {
  id: string;
  label: string;
  /** Shown in the layout editor. */
  hint: string;
  defaults: WidgetPlacement;
  /** Clicking it on the DATA screen opens a details popup. */
  clickable?: boolean;
  /** Its width and height are set separately on LAYOUT (`WidgetPlacement.widthScale`). */
  ownWidth?: true;
  /** Box size in px. `k` = HUD unit size x the widget's scale. */
  size(W: number, H: number, k: number, scale: number, widthScale: number): { w: number; h: number };
  /** Draw into the box (0,0)-(w,h). Return false if there was nothing to draw (no hit box). */
  draw(ctx: CanvasRenderingContext2D, w: number, h: number, k: number, d: HudData): boolean | void;
}

export const FONT = "Segoe UI, system-ui, sans-serif";
const TAPE_BG = "rgba(0,0,0,0.38)";
const GREEN = "#27a33a";
const YELLOW = "#d9a400";
const RED = "#c8221a";
const GRAY = "#5d6168";
/** A value shown but not used by the autopilot. */
const DIMMED = "#8a9099";
/** A value no longer updated (the last one received). */
const STALE = "#f0c000";
/** Speed / altitude target on the tapes. */
const TARGET = "#30e060";
/** GPS_FIX_TYPE as shown (only the one shown is looked up: drawn every frame). */
function gpsFixName(fix: number): string {
  switch (fix) {
    case 0:
      return t({ message: "No GPS", context: "GPS fix type" });
    case 1:
      return t({ message: "No Fix", context: "GPS fix type" });
    case 2:
      return t({ message: "2D Fix", context: "GPS fix type" });
    case 3:
      return t({ message: "3D Fix", context: "GPS fix type" });
    case 4:
      return t({ message: "3D DGPS", context: "GPS fix type" });
    case 5:
      return t({ message: "RTK Float", context: "GPS fix type" });
    case 6:
      return t({ message: "RTK Fixed", context: "GPS fix type" });
    case 7:
      return t({ message: "Static", context: "GPS fix type" });
    case 8:
      return "PPP";
    default:
      return String(fix);
  }
}
const deg = Math.PI / 180;

/** HUD unit size: 1 at Mission Planner's default HUD size (~560 x 420), so everything scales
 *  with the panel. */
export function hudUnit(W: number, H: number): number {
  return Math.max(0.6, Math.min(2.2, Math.min(W / 560, H / 420)));
}

/** Pixels per degree of pitch on the horizon and pitch ladder: ±25° fills the height. */
export const pixelsPerDegree = (H: number): number => H / 50;
/** The vertical field of view (degrees) of a camera whose view lines up with the pitch ladder at
 *  the center: the same pixels per degree there (any HUD height). */
export const HUD_FIELD_OF_VIEW = (2 * Math.atan((25 * Math.PI) / 180) * 180) / Math.PI;

export function font(k: number, px: number, weight = 600): string {
  return `${weight} ${Math.max(7, Math.round(px * k))}px ${FONT}`;
}

/** Text with a dark outline so it reads on sky and ground. */
export function text(ctx: CanvasRenderingContext2D, s: string, x: number, y: number, color = "#fff") {
  ctx.lineWidth = 3;
  ctx.strokeStyle = "rgba(0,0,0,0.7)";
  ctx.strokeText(s, x, y);
  ctx.fillStyle = color;
  ctx.fillText(s, x, y);
}

/** Bold font in the largest size (px, at most `maxPx`) at which `sample` is at most `maxW` wide. */
function fitFont(ctx: CanvasRenderingContext2D, sample: string, maxW: number, maxPx: number): string {
  ctx.font = `700 100px ${FONT}`;
  const px = Math.min(maxPx, (100 * maxW) / Math.max(1, ctx.measureText(sample).width));
  return `700 ${Math.max(7, Math.floor(px))}px ${FONT}`;
}

/** A rounded status "button" like Mission Planner's EKF / VIBE / Not Ready to Arm boxes. */
function pill(ctx: CanvasRenderingContext2D, w: number, h: number, k: number, label: string, bg: string, fg = "#fff") {
  ctx.fillStyle = bg;
  ctx.strokeStyle = "rgba(0,0,0,0.55)";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.roundRect(0.5, 0.5, w - 1, h - 1, Math.min(4 * k, h / 2));
  ctx.fill();
  ctx.stroke();
  ctx.fillStyle = fg;
  ctx.textAlign = "center";
  ctx.font = font(k, 12, 700);
  ctx.fillText(label, w / 2, h / 2 + 0.5);
}

/** Traffic-light color: < caution green, < bad yellow, else red. */
const level = (value: number, caution: number, bad: number) => (value < caution ? GREEN : value < bad ? YELLOW : RED);

// ---------------------------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------------------------

const headingTape: WidgetDef = {
  id: "heading",
  get label() {
    return t`Heading tape`;
  },
  get hint() {
    return t`Compass heading along the top`;
  },
  defaults: { x: 0.5, y: 0.04, scale: 1, visible: true },
  size: (W, _H, k, scale) => ({ w: W * 0.7 * scale, h: 32 * k }),
  draw(ctx, w, h, k, d) {
    const heading = d.v?.heading ?? 0;
    const tapeH = h - 14 * k;
    const ppd = w / 70; // ±35° visible
    ctx.save();
    ctx.fillStyle = TAPE_BG;
    ctx.fillRect(0, 0, w, tapeH);
    ctx.beginPath();
    ctx.rect(0, 0, w, tapeH);
    ctx.clip();
    ctx.strokeStyle = "#fff";
    ctx.lineWidth = 1.5;
    ctx.font = font(k, 11);
    ctx.textAlign = "center";
    const names: Record<number, string> = { 0: "N", 45: "NE", 90: "E", 135: "SE", 180: "S", 225: "SW", 270: "W", 315: "NW" };
    const start = Math.floor((heading - 40) / 5) * 5;
    for (let a = start; a <= heading + 40; a += 5) {
      const x = w / 2 + (a - heading) * ppd;
      const n = ((a % 360) + 360) % 360;
      const major = n % 15 === 0;
      ctx.beginPath();
      ctx.moveTo(x, tapeH);
      ctx.lineTo(x, tapeH - (major ? 8 : 4) * k);
      ctx.stroke();
      if (major) text(ctx, names[n] ?? String(n), x, tapeH / 2 - 2 * k, names[n] ? "#ffd000" : "#fff");
    }
    ctx.restore();
    // Current heading box.
    const bw = 44 * k;
    const bh = 17 * k;
    ctx.fillStyle = "#000";
    ctx.strokeStyle = "#fff";
    ctx.lineWidth = 1;
    ctx.fillRect(w / 2 - bw / 2, h - bh, bw, bh);
    ctx.strokeRect(w / 2 - bw / 2, h - bh, bw, bh);
    ctx.font = font(k, 12, 700);
    ctx.textAlign = "center";
    ctx.fillStyle = "#fff";
    ctx.fillText(String(Math.round(((heading % 360) + 360) % 360)).padStart(3, "0"), w / 2, h - bh / 2);
  },
};

/** Roll indicator: a labeled arc that turns with the horizon under a fixed pointer. */
const rollArc: WidgetDef = {
  id: "roll",
  get label() {
    return t`Roll indicator`;
  },
  get hint() {
    return t`Bank angle arc with a fixed pointer`;
  },
  defaults: { x: 0.5, y: 0.25, scale: 1, visible: true },
  size(W, H, k, scale) {
    const r = Math.min(W, H) * 0.42 * scale;
    return { w: 2 * r * Math.sin(60 * deg) + 36 * k, h: r * (1 - Math.cos(60 * deg)) + 34 * k };
  },
  draw(ctx, w, _h, k, d) {
    const r = (w - 36 * k) / 2 / Math.sin(60 * deg);
    const cx = w / 2;
    const cy = 24 * k + r; // arc center (below the box)
    const roll = d.v?.roll ?? 0;
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(-roll * deg);
    ctx.strokeStyle = "#fff";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(0, 0, r, (-90 - 60) * deg, (-90 + 60) * deg);
    ctx.stroke();
    ctx.font = font(k, 11);
    ctx.textAlign = "center";
    for (const a of [-60, -45, -30, -20, -10, 0, 10, 20, 30, 45, 60]) {
      const t = (a - 90) * deg;
      const len = (a % 30 === 0 ? 10 : 6) * k;
      ctx.beginPath();
      ctx.moveTo(Math.cos(t) * r, Math.sin(t) * r);
      ctx.lineTo(Math.cos(t) * (r + len), Math.sin(t) * (r + len));
      ctx.stroke();
      const lr = r + 19 * k;
      text(ctx, String(Math.abs(a)), Math.cos(t) * lr, Math.sin(t) * lr);
    }
    ctx.restore();
    // Fixed pointer at the top, just inside the arc.
    ctx.fillStyle = "#ff2a2a";
    ctx.beginPath();
    ctx.moveTo(cx, 24 * k + 3 * k);
    ctx.lineTo(cx - 7 * k, 24 * k + 14 * k);
    ctx.lineTo(cx + 7 * k, 24 * k + 14 * k);
    ctx.closePath();
    ctx.fill();
  },
};

/** The target marker at (0, y) on a tape's outside edge, pointing inward (+x), `w` long. */
function targetMarker(ctx: CanvasRenderingContext2D, y: number, w: number, halfH: number, shape: TargetStyle["shape"]) {
  ctx.fillStyle = TARGET;
  ctx.strokeStyle = "rgba(0,0,0,0.7)";
  ctx.lineWidth = 1;
  ctx.beginPath();
  if (shape === "chevron") {
    ctx.moveTo(0, y - halfH);
    ctx.lineTo(w * 0.45, y - halfH);
    ctx.lineTo(w, y);
    ctx.lineTo(w * 0.45, y + halfH);
    ctx.lineTo(0, y + halfH);
    ctx.lineTo(w * 0.55, y);
    ctx.closePath();
  } else ctx.rect(0, y - halfH, w, 2 * halfH);
  ctx.fill();
  ctx.stroke();
}

function tape(id: "speed" | "alt"): WidgetDef {
  const left = id === "speed";
  return {
    id,
    get label() {
      return left ? t`Speed tape` : t`Altitude tape`;
    },
    get hint() {
      return left
        ? t`Airspeed (planes) or ground speed. Which airspeed (the autopilot's, as reported, or synthetic), the airspeed colors on the inside edge and the target marker on the outside edge are set under "Speed tape". A dimmed number is one the autopilot isn't flying on`
        : t`Altitude above home, above sea level (MSL) or above terrain (AGL), as chosen under "Altitude tape"; green bar on the outside edge = the altitude the autopilot is flying to (style under "Altitude tape")`;
    },
    defaults: { x: left ? 0.055 : 0.945, y: 0.5, scale: 1, visible: true },
    size: (_W, H, k, scale) => ({ w: 62 * k, h: H * 0.62 * scale }),
    draw(ctx, w, h, k, d) {
      const v = d.v;
      const speedIsAir = v ? ["plane", "vtol"].includes(v.vehicleClass) : true;
      // The airspeed shown (LAYOUT > Speed tape), and whether the autopilot flies on it.
      const air = left && speedIsAir && v ? speedTapeValue(v, d.speedSource ?? DEFAULT_SPEED_SOURCE) : null;
      // The altitude shown (LAYOUT > Altitude tape) and its target in the same reference; null
      // above terrain when the vehicle reports no terrain height ("---").
      const altSource = d.altSource ?? DEFAULT_ALT_SOURCE;
      const alt = left ? null : altTapeValue(v, altSource);
      const unknown = left ? air?.value === null : alt?.value === null;
      const raw = left ? (v ? (speedIsAir ? (air?.value ?? v.airspeed) : v.groundspeed) : 0) : (alt?.value ?? 0);
      const value = convert(left ? "speed" : "alt", raw, d.units);
      const major = left ? 5 : 20;
      const minorDiv = left ? 1 : 2;
      const cy = h / 2;
      const range = major * 5;
      const ppu = h / range;
      ctx.save();
      ctx.fillStyle = TAPE_BG;
      ctx.fillRect(0, 0, w, h);
      ctx.beginPath();
      ctx.rect(0, 0, w, h);
      ctx.clip();
      // Airspeed limits: color bands along the inside edge (toward the horizon), as on an
      // airspeed indicator. The scale moves over to make room for them.
      const bands = left && speedIsAir && d.speedBands ? bandSegments(d.speedBands.speeds).filter((b) => d.speedBands!.style.show[b.band]) : [];
      const bandW = bands.length ? d.speedBands!.style.width * k : 0;
      const yOf = (si: number) => Math.max(0, Math.min(h, cy - (convert(left ? "speed" : "alt", si, d.units) - value) * ppu));
      for (const b of bands) {
        const top = yOf(b.to);
        ctx.fillStyle = BAND_COLOR[b.band];
        ctx.fillRect(w - bandW, top, bandW, yOf(b.from) - top);
      }
      ctx.strokeStyle = "#fff";
      ctx.lineWidth = 1.5;
      ctx.font = font(k, 11);
      const step = major / (minorDiv * 2);
      const start = Math.floor((value - range / 2) / step) * step;
      const edge = left ? w - bandW : 0;
      const dir = left ? -1 : 1;
      ctx.textAlign = left ? "right" : "left";
      // Counted, not stepped: at a huge value adding the step no longer changes it.
      const ticks = Math.ceil(range / step) + 1;
      for (let i = 0; i <= ticks; i++) {
        const t = start + i * step;
        if (t > value + range / 2) break;
        const ty = cy - (t - value) * ppu;
        const isMajor = Math.abs(t / major - Math.round(t / major)) < 1e-6;
        ctx.beginPath();
        ctx.moveTo(edge, ty);
        ctx.lineTo(edge + dir * (isMajor ? 10 : 5) * k, ty);
        ctx.stroke();
        if (isMajor) text(ctx, String(Math.round(t)), edge + dir * 13 * k, ty);
      }
      // What the autopilot is flying to (Mission Planner's green bars): a bar along the outside
      // edge from the current value to the target. A target off the tape runs the bar to the
      // end, so it still shows which way.
      const target = left ? (speedIsAir ? v?.targetAirspeed : null) : alt?.target;
      const targetY = target === null || target === undefined ? null : cy - (convert(left ? "speed" : "alt", target, d.units) - value) * ppu;
      const style = (d.targets ?? DEFAULT_TARGETS)[id];
      if (targetY !== null && style.showBar) {
        const bw = style.width * k;
        ctx.fillStyle = TARGET;
        ctx.fillRect(left ? 0 : w - bw, Math.min(cy, targetY), bw, Math.abs(targetY - cy));
      }
      ctx.restore();
      const bh = 22 * k;
      // The value box is in front of the color bands and always the same size.
      ctx.fillStyle = "#000";
      ctx.strokeStyle = "#fff";
      ctx.lineWidth = 1;
      ctx.fillRect(2, cy - bh / 2, w - 4, bh);
      ctx.strokeRect(2, cy - bh / 2, w - 4, bh);
      // Whole numbers, at most 3 characters for speed and 5 for altitude (clamped), in the
      // largest font that fits the widest such number in the box, so the size never changes.
      const chars = left ? 3 : 5;
      const max = 10 ** chars - 1;
      const min = -(10 ** (chars - 1) - 1);
      const shown = Math.min(max, Math.max(min, Math.round(value)));
      ctx.font = fitFont(ctx, "8".repeat(chars), w - 4 - 6 * k, bh * 0.85);
      ctx.textAlign = "center";
      // Dimmed when the autopilot isn't flying on the number; yellow when it is an old one (the
      // vehicle's terrain reports paused); "---" when it isn't known (no synthetic airspeed before
      // a wind estimate, no height above terrain without a terrain report or a vehicle).
      ctx.fillStyle = air?.dim ? DIMMED : alt?.stale ? STALE : "#fff";
      ctx.fillText(unknown ? "---" : String(shown === 0 ? 0 : shown), w / 2, cy + 1);
      // Always say which unit the tape is in (ft vs m matters), just under the value box, and
      // which altitude when it isn't the usual one above home.
      const tag = left ? "" : ALT_SOURCE_TAG[altSource];
      const u = unit(left ? "speed" : "alt", d.units).label + (tag ? ` ${tag}` : "");
      ctx.font = font(k, 10, 700);
      const uw = ctx.measureText(u).width + 8 * k;
      const uy = cy + bh / 2;
      ctx.fillStyle = "#000";
      ctx.fillRect(w / 2 - uw / 2, uy, uw, 13 * k);
      ctx.strokeRect(w / 2 - uw / 2, uy, uw, 13 * k);
      ctx.fillStyle = "#fff";
      ctx.fillText(u, w / 2, uy + 6.5 * k);
      // The target itself, on top of the value box so it shows when the vehicle is close to it
      // (the usual case), held at the tape's end when off the scale.
      if (targetY !== null && style.showMarker) {
        const halfH = style.size * (style.shape === "chevron" ? 0.54 : 0.125) * k;
        const my = Math.min(h - halfH, Math.max(halfH, targetY));
        if (!left) {
          // The altitude tape's outside edge is its right one: mirrored.
          ctx.translate(w, 0);
          ctx.scale(-1, 1);
        }
        targetMarker(ctx, my, style.size * k, halfH, style.shape);
      }
    },
  };
}

const vsi: WidgetDef = {
  id: "vsi",
  get label() {
    return t`Climb rate bar`;
  },
  get hint() {
    return t`Vertical speed, ±5 m/s full scale`;
  },
  defaults: { x: 0.876, y: 0.5, scale: 1, visible: true },
  ownWidth: true,
  size: (_W, H, k, scale, widthScale) => ({ w: (8 * k * widthScale) / scale, h: H * 0.5 * scale }),
  draw(ctx, w, h, _k, d) {
    const climb = d.v?.climb ?? 0;
    const half = h / 2;
    const c = Math.max(-5, Math.min(5, climb)) / 5;
    ctx.fillStyle = TAPE_BG;
    ctx.fillRect(0, 0, w, h);
    ctx.fillStyle = climb >= 0 ? "#30ff60" : "#ff8030";
    const len = -c * half;
    ctx.fillRect(1, Math.min(half, half + len), w - 2, Math.abs(len));
  },
};

/** Angle-of-attack gauge, as on Mission Planner's HUD: a bar with blue / green / yellow / red
 *  zones (from the bottom; their angles are set on LAYOUT, Mission Planner's by default) and a
 *  pointer at the angle of attack. Shown once the vehicle sends AOA (ArduPilot AOA_SSA). */
const aoaGauge: WidgetDef = {
  id: "aoa",
  get label() {
    return t`Angle of attack`;
  },
  get hint() {
    return t`AOA gauge: blue / green / yellow / red zones (angles set under "Angle of attack gauge" below); shown when the vehicle sends AOA`;
  },
  defaults: { x: 0.83, y: 0.66, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 48 * k, h: 120 * k }),
  draw(ctx, w, h, k, d) {
    const aoa = d.v?.aoa ?? (d.editing ? 4.5 : null);
    if (aoa === null || aoa === undefined) return false;
    const z = d.aoaZones ?? DEFAULT_AOA_ZONES;
    const bw = 22 * k; // bar width
    const cap = 14 * k; // caption below the bar
    const pad = bw / 2; // room for the pointer at the ends
    const bh = h - cap - 2 * pad;
    const x0 = w - bw - 1;
    const y0 = pad;
    /** y of a point `f` (0 bottom … 1 top) of the bar. */
    const yAt = (f: number) => y0 + bh * (1 - f);
    const zone = (from: number, to: number, color: string) => {
      ctx.fillStyle = color;
      ctx.fillRect(x0, yAt(to), bw, yAt(from) - yAt(to));
    };
    const fg = aoaFraction(z, z.green);
    const fy = aoaFraction(z, z.yellow);
    const fr = aoaFraction(z, z.red);
    zone(0, fg, "#0000ff");
    zone(fg, fy, "#008000");
    zone(fy, fr, "#ffff00");
    zone(fr, 1, "#ff0000");
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1;
    ctx.strokeRect(x0 + 0.5, y0 + 0.5, bw - 1, bh - 1);
    const py = yAt(aoaFraction(z, aoa));
    ctx.beginPath();
    ctx.moveTo(x0 + bw / 5, py);
    ctx.lineTo(x0 - bw / 2 + bw / 5, py + bw / 2);
    ctx.lineTo(x0 - bw / 2 + bw / 5, py - bw / 2);
    ctx.closePath();
    ctx.fillStyle = "#000000";
    ctx.fill();
    ctx.strokeStyle = "#ffffff";
    ctx.stroke();
    ctx.font = font(k, 10, 600);
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    text(ctx, `AOA ${aoa.toFixed(1)}°`, w / 2, h - cap / 2, aoa >= z.red ? "#ff5050" : "#ffffff");
  },
};

/** Largest offset of the flight path marker from the box center, degrees (keeps it on the HUD). */
const FPM_MAX_DEG = 20;

/** Where the flight path marker goes, in screen px from the reference (the HUD's center): null
 *  without a flight path. `ppd` = pixels per degree of the pitch ladder. */
export function flightPathOffset(v: Pick<VehicleState, "flightPath" | "heading" | "pitch" | "roll">, ppd: number): { x: number; y: number } | null {
  const fp = v.flightPath;
  if (!fp) return null;
  const drift = ((((fp.course - v.heading) % 360) + 540) % 360) - 180;
  const lim = (a: number) => Math.max(-FPM_MAX_DEG, Math.min(FPM_MAX_DEG, a));
  // In the horizon's frame (rolled with it), then turned to the screen.
  const hx = lim(drift) * ppd;
  const hy = lim(v.pitch - fp.angle) * ppd;
  const r = -v.roll * deg;
  return { x: hx * Math.cos(r) - hy * Math.sin(r), y: hx * Math.sin(r) + hy * Math.cos(r) };
}

/** Flight path marker (Mission Planner's velocity vector): a circle with wings and a fin where
 *  the vehicle is actually going, drawn against the horizon. Left / right of center = the drift
 *  between heading and course over the ground; above / below = the flight path angle against
 *  the pitch (both from one GLOBAL_POSITION_INT velocity: Rust's `flightPath`, None when stale;
 *  each new one faded in by HudCanvas, `hudSmooth.ts`).
 *  Its box is the reference (the aircraft symbol by default): kept at the HUD's center, the
 *  marker lines up with the horizon and pitch ladder; it never leaves the HUD. Hidden below
 *  1 m/s over the ground. On LAYOUT it is drawn at its box, where it is grabbed. */
const flightPath: WidgetDef = {
  id: "flightPath",
  get label() {
    return t`Flight path marker`;
  },
  get hint() {
    return t`Red circle with wings where the vehicle is actually going (drift and climb angle), lined up with the horizon; keep it at the center. Hidden below 1 m/s`;
  },
  defaults: { x: 0.5, y: 0.5, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 60 * k, h: 36 * k }),
  draw(ctx, w, h, k, d) {
    const at = !d.editing && d.v && d.ppd ? flightPathOffset(d.v, d.ppd) : null;
    if (!at && !d.editing) return false;
    const rad = 8 * k;
    let x = w / 2 + (at?.x ?? 0);
    let y = h / 2 + (at?.y ?? 0);
    if (d.place) {
      // The whole marker stays on the HUD (a narrow one can be less than ±20° wide).
      const reach = rad + 12 * k; // center to wing tip
      const keep = (c: number, origin: number, span: number) => Math.max(reach - origin, Math.min(span - reach - origin, c));
      x = keep(x, d.place.x, d.place.W);
      y = keep(y, d.place.y, d.place.H);
    }
    ctx.save();
    ctx.translate(x, y);
    ctx.lineCap = "round";
    // A dark edge under the red, so it reads on sky and ground.
    for (const [color, width] of [
      ["rgba(0,0,0,0.55)", 4],
      ["#ff2020", 2],
    ] as const) {
      ctx.strokeStyle = color;
      ctx.lineWidth = width * Math.min(k, 1.5);
      ctx.beginPath();
      ctx.arc(0, 0, rad, 0, 2 * Math.PI);
      ctx.moveTo(-rad, 0);
      ctx.lineTo(-rad - 12 * k, 0);
      ctx.moveTo(rad, 0);
      ctx.lineTo(rad + 12 * k, 0);
      ctx.moveTo(0, -rad);
      ctx.lineTo(0, -rad - 8 * k);
      ctx.stroke();
    }
    ctx.restore();
  },
};

const speeds: WidgetDef = {
  id: "speeds",
  get label() {
    return t`Air / ground speed`;
  },
  get hint() {
    return t`AS and GS readouts`;
  },
  defaults: { x: 0.105, y: 0.865, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 116 * k, h: 36 * k }),
  draw(ctx, _w, h, k, d) {
    const v = d.v;
    const su = unit("speed", d.units).label;
    ctx.font = font(k, 13);
    ctx.textAlign = "left";
    text(ctx, `AS ${convert("speed", v?.airspeed ?? 0, d.units).toFixed(1)}${su}`, 0, h * 0.25);
    text(ctx, `GS ${convert("speed", v?.groundspeed ?? 0, d.units).toFixed(1)}${su}`, 0, h * 0.75);
  },
};

const mode: WidgetDef = {
  id: "mode",
  get label() {
    return t`Flight mode`;
  },
  get hint() {
    return t`Current mode name`;
  },
  defaults: { x: 0.885, y: 0.855, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 130 * k, h: 24 * k }),
  draw(ctx, w, h, k, d) {
    ctx.font = font(k, 17, 700);
    ctx.textAlign = "right";
    const name = d.v
      ? d.v.modeName || t({ message: "Unknown", context: "HUD: flight mode not known" })
      : d.editing
        ? t({ message: "Unknown", context: "HUD: flight mode not known" })
        : "";
    if (!name) return false;
    text(ctx, name, w, h / 2, d.v?.modeName ? "#fff" : "#ff3030");
  },
};

const waypoint: WidgetDef = {
  id: "waypoint",
  get label() {
    return t`Waypoint`;
  },
  get hint() {
    return t`Distance to the current waypoint > its number`;
  },
  defaults: { x: 0.9, y: 0.9, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 110 * k, h: 18 * k }),
  draw(ctx, w, h, k, d) {
    const v = d.v;
    const du = unit("dist", d.units).label;
    ctx.font = font(k, 13);
    ctx.textAlign = "right";
    text(ctx, `${convert("dist", v?.wpDist ?? 0, d.units).toFixed(decimalsFor("dist", 0, d.units))}${du}>${v?.currentWp ?? 0}`, w, h / 2);
  },
};

/** Battery icon filled by remaining %, then volts / amps / %. */
const battery: WidgetDef = {
  id: "battery",
  get label() {
    return t`Battery`;
  },
  get hint() {
    return t`Battery icon, voltage, current and remaining %`;
  },
  defaults: { x: 0.2, y: 0.955, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 200 * k, h: 30 * k }),
  draw(ctx, _w, h, k, d) {
    const v = d.v;
    const pct = v && v.batteryRemaining >= 0 ? v.batteryRemaining : null;
    const low = pct !== null ? pct < 20 : false;
    const color = !v ? "#ddd" : pct === null ? "#fff" : low ? "#ff3030" : pct < 40 ? "#ffd040" : "#30e060";
    // Icon: upright cell with a terminal nub on top.
    const iw = 13 * k;
    const ih = h - 4 * k;
    const ix = 1;
    const iy = 3 * k;
    ctx.strokeStyle = low || !v ? "#ff3030" : "#fff";
    ctx.lineWidth = Math.max(1.5, 1.6 * k);
    ctx.strokeRect(ix, iy, iw, ih);
    ctx.fillStyle = ctx.strokeStyle;
    ctx.fillRect(ix + iw * 0.3, iy - 2.5 * k, iw * 0.4, 2.5 * k);
    if (pct !== null) {
      const fh = ((ih - 4) * Math.max(0, Math.min(100, pct))) / 100;
      ctx.fillStyle = color;
      ctx.fillRect(ix + 2, iy + ih - 2 - fh, iw - 4, fh);
    }
    ctx.font = font(k, 14);
    ctx.textAlign = "left";
    const volts = (v?.batteryVoltage ?? 0).toFixed(2);
    const amps = v && v.batteryCurrent >= 0 ? v.batteryCurrent.toFixed(1) : "0.0";
    text(ctx, `${volts}v ${amps} A ${pct ?? 0}%`, iw + 8 * k, h / 2 + 1, v ? (low ? "#ff3030" : "#fff") : "#ff3030");
  },
};

const prearm: WidgetDef = {
  id: "prearm",
  get label() {
    return t`Ready / Not Ready to Arm`;
  },
  get hint() {
    return t`While disarmed: red Not Ready to Arm while pre-arm checks fail, green Ready to Arm once they pass; hidden when armed. Click for the reasons`;
  },
  defaults: { x: 0.5, y: 0.905, scale: 1, visible: true },
  clickable: true,
  size: (_W, _H, k) => ({ w: 134 * k, h: 22 * k }),
  draw(ctx, w, h, k, d) {
    const v = d.v;
    // Hidden when armed, and while the vehicle hasn't reported its pre-arm state (null).
    const ready = v && !v.armed ? v.prearmOk : null;
    if (ready === true) return pill(ctx, w, h, k, t`Ready to Arm`, GREEN);
    if (ready === false || d.editing) return pill(ctx, w, h, k, t`Not Ready to Arm`, RED);
    return false;
  },
};

const ekf: WidgetDef = {
  id: "ekf",
  get label() {
    return t`EKF`;
  },
  get hint() {
    return t`Estimator health (worst variance); click for details`;
  },
  defaults: { x: 0.44, y: 0.962, scale: 1, visible: true },
  clickable: true,
  size: (_W, _H, k) => ({ w: 64 * k, h: 20 * k }),
  draw(ctx, w, h, k, d) {
    const e = d.v?.ekf;
    if (!e) return pill(ctx, w, h, k, "EKF", GRAY, "#cfd3d8");
    pill(ctx, w, h, k, "EKF", level(Math.max(e.velocity, e.posHoriz, e.posVert, e.compass, e.terrain), 0.5, 0.8));
  },
};

/** HUD flag per airspeed source (Rust `AirspeedSource`; the readout uses the same words). */
export const AIRSPEED_FLAG: Record<AirspeedSource, { label: string; color: string }> = {
  sensor: { label: "AIR", color: GREEN },
  synthetic: { label: "SYN", color: GREEN },
  none: { label: "NO SRC", color: YELLOW },
};

/** Green: flying as the plane is set up to (AIR, or SYN on a plane with no airspeed sensor).
 *  Amber: SYN while a sensor is set up but not used (failed, or ARSPD_USE 0), and NO SRC. */
export function airspeedFlagColor(source: AirspeedSource, sensorFitted: boolean): string {
  return source === "synthetic" && sensorFitted ? YELLOW : AIRSPEED_FLAG[source].color;
}

const airspeedSource: WidgetDef = {
  id: "airspeedSource",
  get label() {
    return t`Airspeed source`;
  },
  get hint() {
    return t`What ArduPlane's speed / height controller (TECS) uses for airspeed: AIR = the airspeed sensor, SYN = synthetic (ground speed minus wind, TECS_SYNAIRSPEED; amber when a fitted sensor isn't being used), NO SRC = none (throttle from THR_CRUISE). Which airspeed the speed tape shows is set under "Speed tape". Hidden for other vehicles`;
  },
  defaults: { x: 0.055, y: 0.155, scale: 1, visible: true },
  // As wide as the speed tape: the longest label ("NO SRC") fits, and the size never changes.
  size: (_W, _H, k) => ({ w: 58 * k, h: 18 * k }),
  draw(ctx, w, h, k, d) {
    const source = d.v?.airspeedSource ?? (d.editing ? "sensor" : null);
    if (!source) return false;
    pill(ctx, w, h, k, AIRSPEED_FLAG[source].label, airspeedFlagColor(source, d.v?.airspeedSensorFitted ?? false));
  },
};

const vibe: WidgetDef = {
  id: "vibe",
  get label() {
    return t`VIBE`;
  },
  get hint() {
    return t`Vibration level (30 / 60 m/s² thresholds); click for details`;
  },
  defaults: { x: 0.56, y: 0.962, scale: 1, visible: true },
  clickable: true,
  size: (_W, _H, k) => ({ w: 64 * k, h: 20 * k }),
  draw(ctx, w, h, k, d) {
    const vb = d.v?.vibration;
    if (!vb) return pill(ctx, w, h, k, "VIBE", GRAY, "#cfd3d8");
    pill(ctx, w, h, k, "VIBE", level(Math.max(vb.x, vb.y, vb.z), 30, 60));
  },
};

const gps: WidgetDef = {
  id: "gps",
  get label() {
    return t`GPS status`;
  },
  get hint() {
    return t`Red box without a 3D fix, otherwise fix type and satellites`;
  },
  defaults: { x: 0.93, y: 0.962, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 76 * k, h: 22 * k }),
  draw(ctx, w, h, k, d) {
    const v = d.v;
    const fix = v?.gpsFix ?? 0;
    if (fix >= 3 && v) {
      ctx.font = font(k, 12);
      ctx.textAlign = "right";
      text(ctx, `${gpsFixName(fix)} ${v.gpsSats}`, w, h / 2);
      return;
    }
    pill(ctx, w, h, k, (fix >= 0 && fix <= 8 ? gpsFixName(fix) : t({ message: "No GPS", context: "GPS fix type" })).toUpperCase(), RED);
  },
};

/** Telemetry link: signal bars + link quality %, crossed out when the link is lost. With a
 *  telemetry radio, also its local / remote RSSI. */
const link: WidgetDef = {
  id: "link",
  get label() {
    return t`Telemetry link`;
  },
  get hint() {
    return t`Link quality %, plus radio RSSI (local/remote) when a telemetry radio reports it`;
  },
  defaults: { x: 0.9, y: 0.11, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 112 * k, h: 36 * k }),
  draw(ctx, w, _h, k, d) {
    const v = d.v;
    const lost = !v || !v.connected || v.linkQuality <= 0;
    const q = lost ? 0 : v!.linkQuality;
    const rowH = 18 * k;
    // Bars.
    const bars = 4;
    const bw = 4 * k;
    const gap = 2 * k;
    const bx0 = w - 46 * k - bars * (bw + gap);
    const lit = q > 80 ? 4 : q > 50 ? 3 : q > 20 ? 2 : q > 0 ? 1 : 0;
    for (let i = 0; i < bars; i++) {
      const bh = ((rowH - 4 * k) * (i + 1)) / bars;
      ctx.fillStyle = i < lit ? (lit <= 1 ? "#ff3030" : lit === 2 ? "#ffd040" : "#30e060") : "rgba(255,255,255,0.35)";
      ctx.fillRect(bx0 + i * (bw + gap), rowH - 2 * k - bh, bw, bh);
    }
    ctx.font = font(k, 13);
    ctx.textAlign = "right";
    text(ctx, `${q.toFixed(0)}%`, w, rowH / 2);
    if (lost) {
      ctx.strokeStyle = "#ff2020";
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(bx0 - 2 * k, 1);
      ctx.lineTo(w, rowH - 1);
      ctx.moveTo(bx0 - 2 * k, rowH - 1);
      ctx.lineTo(w, 1);
      ctx.stroke();
    }
    const r = v?.radio;
    if (r) {
      ctx.font = font(k, 11);
      text(ctx, `RSSI ${r.rssi}/${r.remrssi}`, w, rowH + rowH / 2);
    }
  },
};

const clock: WidgetDef = {
  id: "clock",
  get label() {
    return t`Clock`;
  },
  get hint() {
    return t`Local time; while a log plays, the time in the log`;
  },
  defaults: { x: 0.925, y: 0.165, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 70 * k, h: 18 * k }),
  draw(ctx, w, h, k, d) {
    ctx.font = font(k, 13);
    ctx.textAlign = "right";
    const p = (n: number) => String(n).padStart(2, "0");
    text(ctx, `${p(d.now.getHours())}:${p(d.now.getMinutes())}:${p(d.now.getSeconds())}`, w, h / 2);
  },
};

const armed: WidgetDef = {
  id: "armed",
  get label() {
    return t`Armed state`;
  },
  get hint() {
    return t`Big DISARMED text while disarmed; ARMED for 5 s after arming`;
  },
  defaults: { x: 0.5, y: 0.355, scale: 1, visible: true },
  size: (_W, _H, k) => ({ w: 230 * k, h: 70 * k }),
  draw(ctx, w, h, k, d) {
    if (!d.v) return false;
    ctx.textAlign = "center";
    if (!d.v.armed) {
      ctx.font = font(k, 27, 700);
      text(ctx, t`DISARMED`, w / 2, h / 2, "#ff2020");
    } else if (d.armedBanner || d.editing) {
      ctx.font = font(k, 60, 700);
      text(ctx, t`ARMED`, w / 2, h / 2, "#30ff60");
    } else {
      return false;
    }
  },
};

const message: WidgetDef = {
  id: "message",
  get label() {
    return t`Status message`;
  },
  get hint() {
    return t`Latest message from the vehicle, for a few seconds`;
  },
  defaults: { x: 0.5, y: 0.8, scale: 1, visible: true },
  size: (W, _H, k, scale) => ({ w: W * 0.6 * scale, h: 22 * k }),
  draw(ctx, w, h, k, d) {
    const m = d.message ?? (d.editing ? { text: t`PreArm: example status message`, severity: 4 } : null);
    if (!m) return false;
    ctx.textAlign = "center";
    ctx.font = font(k, 14);
    const color = m.severity <= 3 ? "#ff5050" : m.severity === 4 ? "#ffd040" : "#ffffff";
    text(ctx, m.text, w / 2, h / 2, color);
  },
};

const logicText: WidgetDef = {
  id: "logicText",
  get label() {
    return t`Logic function text`;
  },
  get hint() {
    return t`Text from active logic functions (SETTINGS > Logic Functions), stacked from the top of the box`;
  },
  defaults: { x: 0.5, y: 0.64, scale: 1, visible: true },
  size: (W, _H, k, scale) => ({ w: W * 0.7 * scale, h: 96 * k }),
  draw(ctx, w, _h, k, d) {
    const lines = d.logicTexts?.length ? d.logicTexts : d.editing ? [{ text: t`Logic function text`, color: "#30ff60", large: true }] : [];
    if (!lines.length) return false;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    let y = 0;
    for (const l of lines) {
      const size = l.large ? 34 : 20;
      const lineH = size * 1.25 * k;
      ctx.font = font(k, size, 700);
      text(ctx, l.text, w / 2, y + lineH / 2, l.color);
      y += lineH;
    }
  },
};

/** A user item (userItems.ts): the user's text with a live value. Text longer or
 *  shorter than usual grows from the end it is aligned to; the box itself keeps its size. */
function userWidget(item: UserItem): WidgetDef {
  const chars = Math.max(6, typicalText(item).length);
  return {
    id: item.id,
    label: itemLabel(item),
    get hint() {
      return t`Your own text and value`;
    },
    // Hidden unless the layout places it: a preset or profile from before it doesn't show it.
    defaults: { x: 0.5, y: 0.7, scale: 1, visible: false },
    size: (_W, _H, k) => ({ w: chars * 7.6 * k, h: 20 * k }),
    draw(ctx, w, h, k, d) {
      const s = itemText(item, d.v, d.units, d.sample) || (d.editing ? t`New item` : "");
      if (!s) return false;
      ctx.font = font(k, 14);
      ctx.textAlign = item.align;
      text(ctx, s, item.align === "left" ? 0 : item.align === "right" ? w : w / 2, h / 2, item.color);
    },
  };
}

/** MCS's own widgets, in drawing order (later ones draw on top). */
export const HUD_WIDGETS: WidgetDef[] = [
  flightPath,
  rollArc,
  headingTape,
  tape("speed"),
  tape("alt"),
  vsi,
  aoaGauge,
  armed,
  message,
  logicText,
  speeds,
  mode,
  waypoint,
  link,
  clock,
  battery,
  ekf,
  vibe,
  prearm,
  gps,
  airspeedSource,
];

export const WIDGET_BY_ID = new Map(HUD_WIDGETS.map((w) => [w.id, w]));

/** Every widget there is now: MCS's, then the user's items. */
export const hudWidgets = (): WidgetDef[] => [...HUD_WIDGETS, ...getUserItems().map(userWidget)];

export const widgetById = (id: string): WidgetDef | undefined => WIDGET_BY_ID.get(id) ?? hudWidgets().find((w) => w.id === id);

// ---------------------------------------------------------------------------------------------
// Layout (persisted)
// ---------------------------------------------------------------------------------------------

export const HUD_LAYOUT_KEY = "hud.layout.v1";

/** Saved layout merged over the defaults (new widgets appear at their default place). */
export function getHudLayout(): HudLayout {
  const saved = getSetting<HudLayout>(HUD_LAYOUT_KEY, {});
  const out: HudLayout = {};
  for (const w of hudWidgets()) out[w.id] = { ...w.defaults, ...saved[w.id] };
  return out;
}

export function setHudLayout(layout: HudLayout) {
  setSetting(HUD_LAYOUT_KEY, layout);
}

export function resetHudLayout(id?: string) {
  if (!id) return setSetting(HUD_LAYOUT_KEY, {});
  const saved = { ...getSetting<HudLayout>(HUD_LAYOUT_KEY, {}) };
  delete saved[id];
  setSetting(HUD_LAYOUT_KEY, saved);
}

export interface WidgetBox {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Where a widget sits on a W x H HUD (top-left + size, in px). */
export function widgetBox(def: WidgetDef, p: WidgetPlacement, W: number, H: number): WidgetBox {
  const u = hudUnit(W, H);
  const { w, h } = def.size(W, H, u * p.scale, p.scale, p.widthScale ?? p.scale);
  // Keep the whole box on the HUD (not just its center), so an element placed near an edge is
  // never clipped, whatever the HUD's size or shape.
  const inside = (c: number, size: number, span: number) => (size >= span ? (span - size) / 2 : Math.min(span - size, Math.max(0, c - size / 2)));
  return { id: def.id, x: inside(p.x * W, w, W), y: inside(p.y * H, h, H), w, h };
}
