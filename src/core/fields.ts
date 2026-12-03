// Registry of displayable telemetry values. The Quick and Status panels (and anything else that
// shows numbers) pick from this list, so adding a value here makes it available everywhere.
import type { VehicleState } from "./types";
import { type Quantity, type Units, convert, decimalsFor, unit } from "./units";

export interface FieldDef {
  id: string;
  label: string;
  /** Unit-converted quantity, or a fixed unit string. */
  quantity?: Quantity;
  unit?: string;
  decimals: number;
  get: (v: VehicleState) => number | string | null;
}

const GPS_FIX = ["No GPS", "No Fix", "2D", "3D", "DGPS", "RTK Float", "RTK Fixed", "Static", "PPP"];

/** Great-circle distance in metres. */
export function distanceM(lat1: number, lon1: number, lat2: number, lon2: number): number {
  const R = 6371000;
  const toRad = Math.PI / 180;
  const dLat = (lat2 - lat1) * toRad;
  const dLon = (lon2 - lon1) * toRad;
  const a =
    Math.sin(dLat / 2) ** 2 +
    Math.cos(lat1 * toRad) * Math.cos(lat2 * toRad) * Math.sin(dLon / 2) ** 2;
  return 2 * R * Math.asin(Math.min(1, Math.sqrt(a)));
}

export const FIELDS: FieldDef[] = [
  { id: "altRel", label: "Altitude", quantity: "alt", decimals: 1, get: (v) => v.altRel },
  { id: "altMsl", label: "Altitude (MSL)", quantity: "alt", decimals: 1, get: (v) => v.altMsl },
  { id: "groundspeed", label: "Ground Speed", quantity: "speed", decimals: 1, get: (v) => v.groundspeed },
  { id: "airspeed", label: "Air Speed", quantity: "speed", decimals: 1, get: (v) => v.airspeed },
  { id: "climb", label: "Vertical Speed", quantity: "vspeed", decimals: 1, get: (v) => v.climb },
  { id: "windSpeed", label: "Wind Speed", quantity: "speed", decimals: 1, get: (v) => v.wind?.speed ?? null },
  { id: "windDir", label: "Wind From", unit: "°", decimals: 0, get: (v) => (v.wind ? Math.round(v.wind.direction) % 360 : null) },
  { id: "wpDist", label: "Dist to WP", quantity: "dist", decimals: 0, get: (v) => v.wpDist },
  {
    id: "distHome", label: "Dist to Home", quantity: "dist", decimals: 0,
    get: (v) => (v.home && v.hasPosition ? distanceM(v.lat, v.lon, v.home.lat, v.home.lon) : null),
  },
  { id: "yaw", label: "Yaw", unit: "°", decimals: 0, get: (v) => (v.yaw + 360) % 360 },
  { id: "heading", label: "Heading", unit: "°", decimals: 0, get: (v) => v.heading },
  { id: "roll", label: "Roll", unit: "°", decimals: 1, get: (v) => v.roll },
  { id: "aoa", label: "Angle of Attack", unit: "°", decimals: 1, get: (v) => v.aoa },
  { id: "ssa", label: "Sideslip", unit: "°", decimals: 1, get: (v) => v.ssa },
  { id: "pitch", label: "Pitch", unit: "°", decimals: 1, get: (v) => v.pitch },
  { id: "throttle", label: "Throttle", unit: "%", decimals: 0, get: (v) => v.throttle },
  { id: "currentWp", label: "Current WP", decimals: 0, get: (v) => v.currentWp },
  { id: "navBearing", label: "Nav Bearing", unit: "°", decimals: 0, get: (v) => v.navBearing },
  { id: "targetBearing", label: "Target Bearing", unit: "°", decimals: 0, get: (v) => v.targetBearing },
  { id: "xtrackError", label: "Crosstrack Err", quantity: "short", decimals: 1, get: (v) => v.xtrackError },
  { id: "altError", label: "Alt Error", quantity: "alt", decimals: 1, get: (v) => v.altError },
  { id: "aspdError", label: "Speed Error", quantity: "speed", decimals: 1, get: (v) => v.aspdError },
  { id: "batteryVoltage", label: "Battery", unit: "V", decimals: 2, get: (v) => v.batteryVoltage },
  {
    id: "batteryCurrent", label: "Current", unit: "A", decimals: 1,
    get: (v) => (v.batteryCurrent < 0 ? null : v.batteryCurrent),
  },
  {
    id: "batteryRemaining", label: "Battery Left", unit: "%", decimals: 0,
    get: (v) => (v.batteryRemaining < 0 ? null : v.batteryRemaining),
  },
  { id: "gpsFix", label: "GPS Fix", decimals: 0, get: (v) => GPS_FIX[v.gpsFix] ?? String(v.gpsFix) },
  { id: "gpsSats", label: "Satellites", decimals: 0, get: (v) => v.gpsSats },
  { id: "gpsHdop", label: "HDOP", decimals: 2, get: (v) => v.gpsHdop },
  { id: "lat", label: "Latitude", decimals: 7, get: (v) => (v.hasPosition ? v.lat : null) },
  { id: "lon", label: "Longitude", decimals: 7, get: (v) => (v.hasPosition ? v.lon : null) },
  { id: "modeName", label: "Mode", decimals: 0, get: (v) => v.modeName },
  { id: "linkQuality", label: "Link Quality", unit: "%", decimals: 0, get: (v) => v.linkQuality },
  { id: "packetsLost", label: "Packets Lost", decimals: 0, get: (v) => v.packetsLost },
  { id: "sysid", label: "System ID", decimals: 0, get: (v) => v.sysid },
];

export const FIELD_BY_ID = new Map(FIELDS.map((f) => [f.id, f]));

export function fieldUnit(f: FieldDef, sys: Units): string {
  return f.quantity ? unit(f.quantity, sys).label : (f.unit ?? "");
}

export function formatField(f: FieldDef, v: VehicleState | null, sys: Units): string {
  if (!v) return "--";
  const raw = f.get(v);
  if (raw === null || raw === undefined) return "--";
  if (typeof raw === "string") return raw;
  const n = f.quantity ? convert(f.quantity, raw, sys) : raw;
  return Number.isFinite(n) ? n.toFixed(f.quantity ? decimalsFor(f.quantity, f.decimals, sys) : f.decimals) : "--";
}
