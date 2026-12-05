// Rust computes the readouts (mcs-vehicle readouts.rs); this checks them against the formulas the UI
// used (test/readoutReference.ts), on sample vehicles Rust exported with its own values
// (generated/readout-samples.json, refreshed by `npm run check:contract -- --write`).
import { describe, expect, it } from "vitest";
import { READOUTS } from "./generated/readouts";
import samples from "./generated/readout-samples.json";
import { FIELDS, FIELD_BY_ID, formatField } from "./fields";
import { METRIC } from "./units";
import type { VehicleState } from "./types";
import { REFERENCE, referenceReadouts } from "../test/readoutReference";
import { vehicle } from "../test/harness";

const SAMPLES = samples as unknown as VehicleState[];

describe("readouts: Rust and the UI agree", () => {
  it("every readout has a reference formula, and every formula a readout", () => {
    expect(READOUTS.map((r) => r.id).sort()).toEqual(Object.keys(REFERENCE).sort());
  });

  it("there are samples covering present and absent values", () => {
    expect(SAMPLES.length).toBeGreaterThanOrEqual(3);
    const present = new Set(SAMPLES.flatMap((v) => Object.keys(v.readouts)));
    expect([...present].sort()).toEqual(Object.keys(REFERENCE).sort());
    const absent = READOUTS.filter((r) => SAMPLES.some((v) => !(r.id in v.readouts))).map((r) => r.id);
    expect(absent).toEqual(expect.arrayContaining(["distHome", "lat", "windSpeed", "batteryCurrent"]));
  });

  for (const [i, v] of SAMPLES.entries()) {
    it(`sample ${i}: every value matches the reference`, () => {
      const want = referenceReadouts(v);
      expect(Object.keys(v.readouts).sort()).toEqual(Object.keys(want).sort());
      for (const [id, x] of Object.entries(want)) {
        const got = v.readouts[id];
        // Great-circle maths may differ in the last bits between Rust and JS; all else is exact.
        if (id === "distHome") expect(got as number).toBeCloseTo(x as number, 6);
        else expect([id, got]).toEqual([id, x]);
      }
    });
  }
});

describe("fields", () => {
  it("lists Rust's readouts in order, with units and text flags", () => {
    expect(FIELDS.map((f) => f.id)).toEqual(READOUTS.map((r) => r.id));
    expect(FIELD_BY_ID.get("altRel")).toMatchObject({ quantity: "alt", text: false });
    expect(FIELD_BY_ID.get("gpsFix")).toMatchObject({ text: true });
    expect(FIELD_BY_ID.get("batteryVoltage")).toMatchObject({ unit: "V", quantity: undefined });
  });

  it("formats the value Rust sent, -- when absent", () => {
    const v = vehicle({ batteryCurrent: -1 });
    expect(formatField(FIELD_BY_ID.get("batteryVoltage")!, v, METRIC)).toBe("12.60");
    expect(formatField(FIELD_BY_ID.get("gpsFix")!, v, METRIC)).toBe("3D");
    expect(formatField(FIELD_BY_ID.get("batteryCurrent")!, v, METRIC)).toBe("--");
    expect(formatField(FIELD_BY_ID.get("altRel")!, null, METRIC)).toBe("--");
  });
});
