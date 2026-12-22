// VEHICLE > DroneCAN helpers that don't need React: node and parameter text, the write order,
// .param file values, update and log text. (DroneCan.tsx; tests in dronecanUtil.test.ts.)
import { t } from "@lingui/core/macro";
import type { CanHealth, CanInterfaceKind, CanMode, CanNode, CanParam, CanParamValue, CanUpdateState } from "../core/types";
import { fmt } from "./FullParamTree";

// Getters: `t` runs when a label is shown, in the language of the moment.
export const KIND_LABEL: Record<CanInterfaceKind, string> = {
  get slcan() {
    return t`SLCAN (serial)`;
  },
  mavCan1: "MAVLink CAN1",
  mavCan2: "MAVLink CAN2",
  get mcast1() {
    return t`Multicast CAN1 (SITL)`;
  },
  get mcast2() {
    return t`Multicast CAN2 (SITL)`;
  },
};
export const KINDS = Object.keys(KIND_LABEL) as CanInterfaceKind[];
export const isMavCan = (k: CanInterfaceKind | null | undefined) => k === "mavCan1" || k === "mavCan2";

export const HEALTH_LABEL: Record<CanHealth, string> = {
  get ok() {
    return t({ message: "OK", context: "DroneCAN node health" });
  },
  get warning() {
    return t({ message: "Warning", context: "DroneCAN node health" });
  },
  get error() {
    return t({ message: "Error", context: "DroneCAN node health" });
  },
  get critical() {
    return t({ message: "Critical", context: "DroneCAN node health" });
  },
};
export const HEALTH_CLASS: Record<CanHealth, string> = { ok: "ok-text", warning: "warn-text", error: "bad-text", critical: "bad-text" };
export const MODE_LABEL: Record<CanMode, string> = {
  get operational() {
    return t({ message: "Operational", context: "DroneCAN node mode" });
  },
  get initialization() {
    return t({ message: "Initializing", context: "DroneCAN node mode" });
  },
  get maintenance() {
    return t({ message: "Maintenance", context: "DroneCAN node mode" });
  },
  get softwareUpdate() {
    return t({ message: "Updating", context: "DroneCAN node mode" });
  },
  get offline() {
    return t({ message: "Offline", context: "DroneCAN node mode" });
  },
  get unknown() {
    return t({ message: "Unknown", context: "DroneCAN node mode" });
  },
};

/** "3d 4h", "2h 05m", "4m 09s", "12s" */
export function uptimeText(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const d = Math.floor(s / 86400),
    h = Math.floor((s % 86400) / 3600),
    m = Math.floor((s % 3600) / 60),
    r = s % 60;
  const two = (n: number) => String(n).padStart(2, "0");
  if (d) return `${d}d ${h}h`;
  if (h) return `${h}h ${two(m)}m`;
  if (m) return `${m}m ${two(r)}s`;
  return `${r}s`;
}

/** "10 · com.cubepilot.here3" */
export function nodeLabel(n: CanNode | undefined, id: number): string {
  return n?.name ? `${id} · ${n.name}` : t`Node ${id}`;
}

/** A value as the table shows it. */
export function valueText(v: CanParamValue): string {
  switch (v.type) {
    case "empty":
      return "";
    case "integer":
      return String(v.value);
    case "real":
      return fmt(v.value);
    case "boolean":
      return v.value ? t`1 (true)` : t`0 (false)`;
    case "string":
      return v.value;
  }
}

/** A value as a number (.param files, compare); null for strings and empty. */
export function valueNumber(v: CanParamValue): number | null {
  switch (v.type) {
    case "integer":
    case "real":
      return v.value;
    case "boolean":
      return v.value ? 1 : 0;
    default:
      return null;
  }
}

/** A number for parameter `p`, in its own type (integers rounded, booleans 0 / non-0). Null when
 *  the parameter can't take a number (string, empty). */
export function numberAs(p: CanParam, n: number): CanParamValue | null {
  if (!Number.isFinite(n)) return null;
  switch (p.value.type) {
    case "integer":
      return { type: "integer", value: Math.round(n) };
    case "real":
      return { type: "real", value: n };
    case "boolean":
      return { type: "boolean", value: n !== 0 };
    default:
      return null;
  }
}

export function sameValue(a: CanParamValue, b: CanParamValue): boolean {
  if (a.type !== b.type) return false;
  if (a.type === "real" && b.type === "real") return a.value === b.value || Math.abs(a.value - b.value) <= 1e-6 * Math.max(1, Math.abs(a.value));
  return JSON.stringify(a) === JSON.stringify(b);
}

/** Outside the node's min / max. */
export function outOfRange(p: CanParam, v: CanParamValue): boolean {
  const n = v.type === "integer" || v.type === "real" ? v.value : null;
  return n !== null && ((p.min !== null && n < p.min) || (p.max !== null && n > p.max));
}

/** The order pending edits are written in: `*ENABLE*` parameters last (turning a feature on can
 *  make the node add parameters, as on the autopilot), otherwise by name. */
export function writeOrder(names: string[]): string[] {
  const enable = (n: string) => /ENABLE/i.test(n);
  return [...names].sort((a, b) => Number(enable(a)) - Number(enable(b)) || a.localeCompare(b));
}

/** Values of a .param file for these parameters: the ones that differ become edits; names the
 *  node lacks, and values its parameters can't take, are listed. */
export function fromFile(params: CanParam[], entries: [string, number][]): { edits: Map<string, CanParamValue>; unknown: string[]; same: number } {
  const byName = new Map(params.map((p) => [p.name, p]));
  const edits = new Map<string, CanParamValue>();
  const unknown: string[] = [];
  let same = 0;
  for (const [name, n] of entries) {
    const p = byName.get(name);
    const v = p && numberAs(p, n);
    if (!p || !v) unknown.push(name);
    else if (sameValue(p.value, v)) same++;
    else edits.set(name, v);
  }
  return { edits, unknown, same };
}

/** Numeric parameters for a .param file (strings can't go in one). */
export function toFile(params: CanParam[], pending: Map<string, CanParamValue>): [string, number][] {
  const out: [string, number][] = [];
  for (const p of params) {
    const n = valueNumber(pending.get(p.name) ?? p.value);
    if (n !== null) out.push([p.name, n]);
  }
  return out;
}

/** "Updating node 10: sending 45% (123 KB of 270 KB)" */
export function updateText(u: CanUpdateState): string {
  const kb = (b: number) => `${Math.round(b / 1024)} KB`;
  const pct = u.total ? Math.round((100 * u.sent) / u.total) : 0;
  const node = u.node;
  const file = u.file;
  const sent = kb(u.sent);
  const total = kb(u.total);
  const message = u.message;
  switch (u.phase) {
    case "downloading":
      return t`Node ${node}: downloading ${file}…`;
    case "starting":
      return t`Node ${node}: asking it to update from ${file}…`;
    case "sending":
      return t`Node ${node}: updating from ${file}, ${pct}% (${sent} of ${total})`;
    case "restarting":
      return t`Node ${node}: image sent, waiting for it to restart…`;
    case "done":
      return t`Node ${node}: updated from ${file}`;
    case "alreadyCurrent":
      return t`Node ${node}: already runs ${file}`;
    case "failed":
      return message ? t`Node ${node}: update failed: ${message}` : t`Node ${node}: update failed`;
    case "cancelled":
      return t`Node ${node}: update cancelled`;
  }
}

export const updateRunning = (u: CanUpdateState | null | undefined) =>
  !!u && (u.phase === "downloading" || u.phase === "starting" || u.phase === "sending" || u.phase === "restarting");
