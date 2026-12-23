import { FIELD_BY_ID, fieldUnit, formatField } from "../core/fields";
import type { VehicleState } from "../core/types";
import type { Units } from "../core/units";

/** A readout (core/fields.ts) in the user's units, with its unit: "104.2 m"; "--" when unknown. */
export type Show = (id: string) => string;

export const showFor =
  (v: VehicleState | null, units: Units): Show =>
  (id) => {
    const f = FIELD_BY_ID.get(id)!;
    const text = formatField(f, v, units);
    const u = fieldUnit(f, units);
    return text === "--" || !u ? text : `${text}${u === "°" || u === "%" ? "" : " "}${u}`;
  };
