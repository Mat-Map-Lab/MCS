// Registry of displayable telemetry values. The Quick and Status panels (and anything else that
// shows numbers) pick from this list. The list and the values come from Rust
// (src-tauri/crates/mcs-vehicle/src/readouts.rs: one implementation, also used by logic functions):
// a new readout is added there, and appears here after `npm run check:contract -- --write`.
import { READOUTS } from "./generated/readouts";
import type { VehicleState } from "./types";
import { type Quantity, type Units, convert, decimalsFor, unit } from "./units";

export interface FieldDef {
  id: string;
  label: string;
  /** Unit-converted quantity, or a fixed unit string. */
  quantity?: Quantity;
  unit?: string;
  decimals: number;
  /** A word (GPS fix, mode), not a number. */
  text: boolean;
  get: (v: VehicleState) => number | string | null;
}

/** Great-circle distance in meters. */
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

export const FIELDS: FieldDef[] = READOUTS.map((r) => ({
  id: r.id,
  label: r.label,
  quantity: r.quantity ?? undefined,
  unit: r.unit ?? undefined,
  decimals: r.decimals,
  text: r.text,
  get: (v: VehicleState) => v.readouts[r.id] ?? null,
}));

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
