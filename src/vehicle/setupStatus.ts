// What the VEHICLE screen's page list says about each page at a glance (calibrated or not), from
// the vehicle's parameters: Mission Planner shows nothing there.
import { t } from "@lingui/core/macro";
import { imuStatus } from "./accelCal";
import { copterCalPending, quadCalSet } from "./escCal";
import { failsafeSummary } from "./failsafeFlow";
import { LARGE_OFFSET, compassSlots } from "./compass";
import { AXES, rcMap } from "./radioCal";

export interface PageStatus {
  level: "ok" | "warn" | "off";
  text: string;
}

type Get = (name: string) => number | undefined;

function accel(get: Get): PageStatus | null {
  const imus = imuStatus(get);
  if (!imus.length) return null;
  const not = imus.filter((i) => !i.calibrated);
  const list = not.map((i) => i.n).join(", ");
  return not.length ? { level: "warn", text: t`Not calibrated: IMU ${list}` } : { level: "ok", text: t`Calibrated` };
}

function compass(get: Get): PageStatus | null {
  if (get("COMPASS_ENABLE") === 0) return { level: "off", text: t`Compasses off` };
  const used = compassSlots(get).filter((c) => get(c.names.use) !== 0);
  if (!used.length) return null;
  const offsets = (c: (typeof used)[number]) => c.names.ofs.map((n) => get(n) ?? 0);
  if (used.some((c) => offsets(c).every((o) => o === 0))) return { level: "warn", text: t`Not calibrated` };
  if (used.some((c) => offsets(c).some((o) => Math.abs(o) > LARGE_OFFSET))) return { level: "warn", text: t`Large offsets` };
  return { level: "ok", text: t`Calibrated` };
}

/** ArduPilot's RCn_MIN / TRIM / MAX defaults: still there on every stick = never calibrated. */
function radio(get: Get): PageStatus | null {
  const map = rcMap(get);
  const chs = AXES.map((a) => map[a]);
  if (chs.some((ch) => get(`RC${ch}_MIN`) === undefined)) return null;
  const untouched = chs.every((ch) => get(`RC${ch}_MIN`) === 1100 && get(`RC${ch}_MAX`) === 1900 && get(`RC${ch}_TRIM`) === 1500);
  return untouched ? { level: "warn", text: t`Not calibrated (defaults)` } : { level: "ok", text: t`Calibrated` };
}

function battery(get: Get): PageStatus | null {
  const type = get("BATT_MONITOR");
  if (type === undefined) return null;
  return type === 0 ? { level: "off", text: t`Monitor off` } : { level: "ok", text: t`Monitor on` };
}

/** Only a calibration left on: whether the ESCs were calibrated isn't in any parameter. */
function esc(get: Get): PageStatus | null {
  if (copterCalPending(get) !== null) return { level: "warn", text: t`Calibrates at next start` };
  if (quadCalSet(get) !== null) return { level: "warn", text: t`Calibration left on` };
  return null;
}

const BY_PAGE: Record<string, (get: Get) => PageStatus | null> = { accel, compass, radio, esc, battery, failsafes: failsafeSummary };

/** The pages that have a status, in the list's order. */
export const STATUS_PAGES = ["accel", "compass", "radio", "esc", "failsafes", "battery"];

/** The page's status, or null when there's nothing to say (or no parameters). */
export const pageStatus = (page: string, get: Get): PageStatus | null => BY_PAGE[page]?.(get) ?? null;
