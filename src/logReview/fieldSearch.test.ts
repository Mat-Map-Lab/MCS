// Field search: fuzzy on names, ids, units and ArduPilot's docs; typos and like words; best first.
import { describe, expect, it } from "vitest";
import { fuzzy } from "../core/fuzzy";
import type { LogDocs, ReviewMessage } from "../core/types";
import { searchFields } from "./fieldSearch";

const msg = (name: string, kind: string, fields: [string, string?][]): ReviewMessage => ({
  name,
  kind,
  instance: null,
  count: 10,
  fields: fields.map(([n, unit]) => ({ name: n, unit })),
});

const MESSAGES = [
  msg("AETR", "AETR", [["Ail"], ["Elev"], ["Thr"]]),
  msg("AHR2", "AHR2", [
    ["Roll", "deg"],
    ["Alt", "m"],
    ["Lat", "deglatitude"],
  ]),
  msg("CTUN", "CTUN", [
    ["NavRoll", "deg"],
    ["As", "m/s"],
  ]),
  msg("GPS[0]", "GPS", [
    ["Alt", "m"],
    ["Spd", "m/s"],
  ]),
];
const DOCS: LogDocs = {
  messages: {
    AETR: {
      description: "Normalised pre-mixer control surface outputs",
      fields: { Elev: "Pre-mixer value for elevator output (between -4500 and 4500)", Thr: "Throttle output" },
    },
    CTUN: {
      description: "Control Tuning information",
      fields: { As: "Airspeed estimate (or measurement if airspeed sensor healthy and ARSPD_USE>0)", NavRoll: "desired roll" },
    },
  },
};

const ids = (q: string, docs: LogDocs | null = DOCS) => searchFields(MESSAGES, docs, q).flatMap((h) => h.fields.map((f) => `${h.m.name}.${f.name}`));

describe("field search", () => {
  it("scores letters in order: together and at word starts more", () => {
    expect(fuzzy("elev", "Elev")).toBeGreaterThan(fuzzy("elev", "PreElevator"));
    expect(fuzzy("gpsalt", "GPS[0].Alt")).toBeGreaterThan(0);
    expect(fuzzy("nr", "NavRoll")).toBeGreaterThan(fuzzy("nr", "Gain"));
    expect(fuzzy("xyz", "NavRoll")).toBe(0);
  });

  it("finds fields by fuzzy name and id, the best first", () => {
    expect(ids("gpsalt")[0]).toBe("GPS[0].Alt");
    expect(ids("gps.alt")[0]).toBe("GPS[0].Alt");
    expect(ids("nvrl")).toEqual(["CTUN.NavRoll"]);
    // An exact name before a looser match.
    expect(ids("roll").slice(0, 2)).toEqual(["AHR2.Roll", "CTUN.NavRoll"]);
  });

  it("finds them by what they are, with a typo or a like word", () => {
    // Only in the docs: the field's own first, then the message's other fields (its description).
    const found = searchFields(MESSAGES, DOCS, "mixer");
    expect(found[0].fields.map((f) => f.name)).toEqual(["Ail", "Elev", "Thr"]);
    expect(found[0].fields.find((f) => f.name === "Elev")).toMatchObject({ byDoc: true });
    expect(Math.max(...found[0].fields.map((f) => f.score))).toBe(found[0].fields[1].score);
    expect(ids("elevator")[0]).toBe("AETR.Elev");
    expect(ids("airsped")).toContain("CTUN.As");
    expect(ids("altitude", null)).toEqual(expect.arrayContaining(["AHR2.Alt", "GPS[0].Alt"]));
    expect(ids("throttle", null)).toContain("AETR.Thr");
    expect(ids("deglatitude")).toEqual(["AHR2.Lat"]);
  });

  it("finds like things with no documentation (our own words)", () => {
    expect(ids("airspeed", null)).toEqual(["CTUN.As"]);
    expect(ids("speed", null)).toContain("GPS[0].Spd");
    expect(ids("elevator", null)).toEqual(["AETR.Elev"]);
    expect(ids("bank", null)).toEqual(expect.arrayContaining(["AHR2.Roll"]));
  });

  it("needs every word; none: everything, in order", () => {
    expect(ids("gps alt")).toEqual(["GPS[0].Alt"]);
    expect(ids("")).toHaveLength(10);
    expect(ids("qqqq")).toEqual([]);
  });
});
