// Unit tests of the editor's side of the vocabulary (the engine and its values are tested in
// Rust: mcs-logic). The words the editor uses for actions must match Rust's (which it uses in
// questions and the Messages tab): logic-describe-samples.json is Rust's text for sample actions.
import { describe, expect, it } from "vitest";
import samples from "../core/generated/logic-describe-samples.json";
import type { Action, LogicControl } from "../core/types";
import { act } from "../test/harness";
import { ACTIONS, ACTION_BY_KIND, EXAMPLES, INPUTS, asksFirst, defaultCondition, inputFor, metByLive, newRule, opsFor, parsePoint, vehicleWords } from "./model";

const env = { modes: [{ value: "Auto", label: "Auto" }], commands: [{ value: 22, label: "TAKEOFF" }] };

describe("inputs from the Rust catalogue", () => {
  it("choices come from the catalogue or from what the editor knows", () => {
    expect(inputFor("mode", [])!.choices!(env)).toEqual(env.modes);
    expect(inputFor("missionCommand", [])!.choices!(env)).toEqual(env.commands);
    expect(inputFor("gpsFix", [])!.choices!(env)[0]).toEqual({ value: 1, label: "No fix" });
    expect(INPUTS.filter((i) => i.type === "choice").every((i) => i.choices)).toBe(true);
  });

  it("readouts are inputs, text ones and positions aren't", () => {
    expect(inputFor("field:batteryRemaining", [])).toMatchObject({ type: "number", unit: "%" });
    expect(inputFor("field:altRel", [])).toMatchObject({ quantity: "alt", decimals: 1 });
    for (const id of ["field:gpsFix", "field:modeName", "field:lat", "field:sysid"]) expect(inputFor(id, [])).toBeUndefined();
  });

  it("functions and buttons as inputs", () => {
    const controls: LogicControl[] = [{ id: "b", name: "Drop", type: "button" }];
    expect(inputFor("ctrl:b", [], controls)).toMatchObject({ type: "bool", boolLabels: ["pressed", "not pressed"] });
    expect(inputFor("ctrl:gone", [], controls)).toBeUndefined();
    expect(inputFor("rule:gone", [])).toBeUndefined();
  });

  it("a new condition starts sensibly for each kind of input", () => {
    expect(defaultCondition(inputFor("armed", [])!, env)).toMatchObject({ op: "is", values: [true] });
    expect(defaultCondition(inputFor("mode", [])!, env)).toMatchObject({ op: "is", values: ["Auto"] });
    expect(defaultCondition(inputFor("field:altRel", [])!, env)).toMatchObject({ op: "ge", values: [0] });
    expect(defaultCondition(inputFor("message", [])!, env)).toMatchObject({ op: "contains", values: [""] });
    expect(opsFor(inputFor("gpsFix", [])!)).toEqual(["is", "isNot", "atLeast", "below"]);
  });

  it("points parse like Rust's", () => {
    expect(parsePoint("41.85, -87.6")).toEqual({ lat: 41.85, lon: -87.6 });
    expect(parsePoint(" 41.85   -87.6 ")).toEqual({ lat: 41.85, lon: -87.6 });
    expect(parsePoint("91, 0")).toBeNull();
    expect(parsePoint("a, b")).toBeNull();
  });

  it("met by live values: all / any, none = never", () => {
    const r = { match: "all" as const, conditions: [{ id: "a" }, { id: "b" }] } as never;
    expect(metByLive(r, { a: { ok: true }, b: { ok: false } })).toBe(false);
    expect(metByLive({ ...(r as object), match: "any" } as never, { a: { ok: true } })).toBe(true);
    expect(metByLive({ match: "all", conditions: [] } as never, {})).toBe(false);
  });
});

describe("actions", () => {
  it("vehicle commands ask unless the prompt is off; arm / disarm always; reading and UI actions never", () => {
    expect(asksFirst({ confirm: true }, act("setServo", {}))).toBe(true);
    expect(asksFirst({ confirm: false }, act("setServo", {}))).toBe(false);
    expect(asksFirst({ confirm: false }, act("arm", {}))).toBe(true);
    expect(asksFirst({ confirm: false }, act("disarm", {}))).toBe(true);
    expect(asksFirst({ confirm: true }, act("readMission", {}))).toBe(false);
    expect(asksFirst({ confirm: true }, act("message", {}))).toBe(false);
  });

  it("every action has defaults for its parameters", () => {
    for (const a of ACTIONS) for (const p of a.params) expect(a.defaults, `${a.kind}.${p.key}`).toHaveProperty(p.key);
    expect(ACTION_BY_KIND.get("hudText")?.whileActive).toBe(true);
  });

  it("the editor describes every action in Rust's words", async () => {
    const { describeAction } = await import("./engine");
    const { controlsStore } = await import("./engine");
    controlsStore.set(samples.controls as LogicControl[]);
    expect(samples.samples.length).toBeGreaterThan(ACTIONS.length);
    for (const s of samples.samples) {
      const a = s.action as Action;
      // A screen is named by its label in the editor (Rust only has the id): checked separately.
      if (a.kind === "screen") continue;
      expect([a.kind, describeAction(a)]).toEqual([a.kind, s.text]);
    }
  });
});

describe("which vehicle a function watches", () => {
  it("a new function watches the selected vehicle of any kind (nothing to change for one vehicle)", () => {
    const r = newRule();
    expect([r.vehicle, r.vehicleKind]).toEqual([{ kind: "selected" }, "any"]);
  });

  it("fixed-wing examples say so", () => {
    const kind = (t: string) => EXAMPLES.find((e) => e.title.startsWith(t))!.make().rule.vehicleKind;
    expect(kind("Airspeed sensor failure")).toBe("fixedWing");
    expect(kind("High angle of attack")).toBe("fixedWing");
    expect(kind("Low battery")).toBe("any");
  });

  it("summary words", () => {
    expect(vehicleWords({ vehicle: { kind: "selected" }, vehicleKind: "any" })).toBe("the selected vehicle");
    expect(vehicleWords({ vehicle: { kind: "selected" }, vehicleKind: "multirotor" })).toBe("the multirotor vehicle");
    expect(vehicleWords({ vehicle: { kind: "sysid", sysid: 2 }, vehicleKind: "fixedWing" })).toBe("vehicle 2 (if fixed-wing)");
  });
});
