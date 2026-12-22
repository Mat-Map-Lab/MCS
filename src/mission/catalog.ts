// Mission command catalog (from crates/mcs-vehicle/src/mission_commands.rs) and the ONLY code
// that maps the editor's fixed columns onto raw P1-P4 slots.
//
// Rules (mirroring the Rust side, which is unit-tested):
//  * A column is read/written through the command's ParamMap for the planned vehicle family.
//  * Writing a column changes exactly one slot. Unmapped slots are never touched, so values
//    from files/vehicles that the editor doesn't show are preserved.
//  * Changing a row's command resets P1-P4 (their meaning changes with the command).
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { createStore } from "../core/store";
import type { Catalog, CommandDef, FieldDef, Firmware, MissionItem, MissionKind, ParamMap } from "../core/types";
import { type Quantity, type Units, convert, toSI, unit } from "../core/units";

export const PLANE = 1;
export const COPTER = 2;
export const ROVER = 4;
export const SUB = 8;

export type Family = typeof PLANE | typeof COPTER | typeof ROVER | typeof SUB;

export const FAMILIES: { id: Family; label: string }[] = [
  {
    id: PLANE,
    get label() {
      return t`Plane / QuadPlane`;
    },
  },
  {
    id: COPTER,
    get label() {
      return t`Copter / Heli`;
    },
  },
  {
    id: ROVER,
    get label() {
      return t`Rover / Boat`;
    },
  },
  {
    id: SUB,
    get label() {
      return t({ message: "Sub", context: "vehicle type: submarine" });
    },
  },
];

export function familyOf(fw: Firmware): Family | null {
  switch (fw) {
    case "ArduPlane":
      return PLANE;
    case "ArduCopter":
      return COPTER;
    case "ArduRover":
      return ROVER;
    case "ArduSub":
      return SUB;
    case "Px4":
      return COPTER; // PX4 follows the MAVLink spec meanings, closest to Copter's
    default:
      return null;
  }
}

export const catalogStore = createStore<Catalog | null>(null);

export async function loadCatalog() {
  if (catalogStore.get()) return;
  catalogStore.set(await api.missionCatalog());
}

export function commandDef(id: number): CommandDef | undefined {
  return catalogStore.get()?.commands.find((c) => c.id === id);
}

export function commandName(id: number): string {
  return commandDef(id)?.name ?? `CMD ${id}`;
}

/** Commands offered for a vehicle family in one list (unknown commands stay editable as raw). */
export function commandsFor(family: Family, kind: MissionKind = "mission"): CommandDef[] {
  return (catalogStore.get()?.commands ?? []).filter((c) => c.vehicles & family && c.kind === kind);
}

/** Which list a command belongs in (unknown commands count as mission commands). */
export const kindOf = (command: number): MissionKind => commandDef(command)?.kind ?? "mission";

/** Ids of the columns any of a list's commands use, so each mode shows only its own columns. */
export function fieldsUsedBy(kind: MissionKind): Set<string> {
  const out = new Set<string>();
  for (const c of catalogStore.get()?.commands ?? []) if (c.kind === kind) for (const p of c.params) out.add(p.field);
  return out;
}

/** The mapping for column `field` of this command, for this family; undefined = not applicable. */
export function mapping(command: number, field: string, family: Family): ParamMap | undefined {
  return commandDef(command)?.params.find((p) => p.field === field && p.vehicles & family);
}

const SLOT_KEYS = { 1: "param1", 2: "param2", 3: "param3", 4: "param4" } as const;

export function getField(item: MissionItem, field: string, family: Family): number | undefined {
  const m = mapping(item.command, field, family);
  return m ? item[SLOT_KEYS[m.slot]] : undefined;
}

/** Returns a new item with only the mapped slot changed, or the same item if not applicable. */
export function setField(item: MissionItem, field: string, value: number, family: Family): MissionItem {
  const m = mapping(item.command, field, family);
  if (!m || !Number.isFinite(value)) return item;
  return { ...item, [SLOT_KEYS[m.slot]]: value };
}

/** Columns holding a length / speed / altitude (always SI in the item and on the vehicle). The
 *  table shows and takes them in the units chosen on SYSTEM > Settings; Raw P1-P4 never converts. */
export const FIELD_QUANTITY: Record<string, Quantity> = {
  radius: "short",
  acceptRadius: "short",
  passRadius: "short",
  distance: "short",
  speed: "speed",
  abortAlt: "alt",
};

/** Column heading with the chosen unit: "Radius (m)" → "Radius (ft)". */
export function fieldLabel(f: FieldDef, units: Units): string {
  const q = FIELD_QUANTITY[f.id];
  if (!q) return f.label;
  return `${f.label.replace(/\s*\([^)]*\)\s*$/, "")} (${unit(q, units).label})`;
}

/** Item value (SI) → table value. Negative speeds are flags (-1 = no change), not speeds, so
 *  they are shown as they are. */
export function fieldToDisplay(field: string, si: number, units: Units): number {
  const q = FIELD_QUANTITY[field];
  if (!q || (q === "speed" && si < 0)) return si;
  return convert(q, si, units);
}

/** Table value → item value (SI). */
export function fieldFromDisplay(field: string, shown: number, units: Units): number {
  const q = FIELD_QUANTITY[field];
  if (!q || (q === "speed" && shown < 0)) return shown;
  return toSI(q, shown, units);
}

/** Change a row's command. P1-P4 are cleared because their meaning depends on the command;
 *  position is kept only if the new command uses it. */
export function changeCommand(item: MissionItem, command: number): MissionItem {
  if (command === item.command) return item;
  const def = commandDef(command);
  const hasLoc = def?.hasLocation ?? true;
  const hasAlt = def?.hasAlt ?? true;
  return {
    ...item,
    command,
    param1: 0,
    param2: 0,
    param3: 0,
    param4: 0,
    x: hasLoc ? item.x : 0,
    y: hasLoc ? item.y : 0,
    z: hasAlt ? item.z : 0,
  };
}

/** True if this item has a map position. */
export function isPositional(item: MissionItem): boolean {
  const def = commandDef(item.command);
  const hasLoc = def ? def.hasLocation : true;
  return hasLoc && (item.x !== 0 || item.y !== 0);
}

export const ALT_FRAMES = [
  {
    id: 3,
    get label() {
      return t({ message: "Relative", context: "altitude frame: above home" });
    },
    get short() {
      return t({ message: "Rel", context: "altitude frame: above home, abbreviated" });
    },
  },
  {
    id: 0,
    get label() {
      return t({ message: "Absolute (AMSL)", context: "altitude frame: above mean sea level" });
    },
    get short() {
      return t({ message: "Abs", context: "altitude frame: above mean sea level, abbreviated" });
    },
  },
  {
    id: 10,
    get label() {
      return t({ message: "Terrain", context: "altitude frame: above the ground" });
    },
    get short() {
      return t({ message: "Ter", context: "altitude frame: above the ground, abbreviated" });
    },
  },
];
