// Unit tests: how a single condition is judged (evalCondition) and which actions ask first.
import { describe, expect, it } from "vitest";
import { act, cond, vehicle } from "../test/harness";
import { asksFirst, evalCondition, inputFor, type LogicContext } from "./model";

const ctx = (over: Partial<LogicContext> = {}): LogicContext => ({
  v: vehicle(),
  missionCommand: null,
  armedForSec: null,
  ruleActive: () => false,
  control: () => false,
  messages: [],
  ...over,
});

const judge = (input: string, op: string, values: (string | number | boolean)[], c = ctx(), arg?: string) =>
  evalCondition({ ...cond(input, op, values), arg }, inputFor(input, []), c);

describe("evalCondition: numbers", () => {
  const at = (pct: number) => ctx({ v: vehicle({ batteryRemaining: pct }) });
  it.each([
    ["lt", [20], 19, true], ["lt", [20], 20, false],
    ["le", [20], 20, true], ["le", [20], 21, false],
    ["gt", [20], 21, true], ["gt", [20], 20, false],
    ["ge", [20], 20, true], ["ge", [20], 19, false],
    ["between", [10, 20], 10, true], ["between", [10, 20], 20, true], ["between", [10, 20], 21, false],
    ["between", [20, 10], 15, true], // limits given the wrong way round still work
  ] as const)("battery %s %j at %d %% → %s", (op, values, pct, ok) => {
    expect(judge("field:batteryRemaining", op, [...values], at(pct)).ok).toBe(ok);
  });

  it("an unknown value (no battery monitor: -1) is never true, whatever the operator", () => {
    for (const op of ["lt", "gt", "le", "ge", "between"]) {
      const r = judge("field:batteryRemaining", op, [0, 100], at(-1));
      expect(r).toEqual({ ok: false, value: null });
    }
  });

  it("no vehicle: false, value unknown", () => {
    expect(judge("field:batteryRemaining", "lt", [20], ctx({ v: null }))).toEqual({ ok: false, value: null });
  });

  it("NaN / Infinity readouts count as unknown", () => {
    expect(judge("field:batteryVoltage", "lt", [11], ctx({ v: vehicle({ batteryVoltage: NaN }) })).ok).toBe(false);
  });
});

describe("evalCondition: booleans, choices, text", () => {
  it("armed is true / is false", () => {
    expect(judge("armed", "is", [true], ctx({ v: vehicle({ armed: true }) })).ok).toBe(true);
    expect(judge("armed", "is", [false], ctx({ v: vehicle({ armed: true }) })).ok).toBe(false);
  });

  it("mode is one of several, ignoring case", () => {
    expect(judge("mode", "is", ["guided", "AUTO"]).ok).toBe(true);
    expect(judge("mode", "isNot", ["Auto"]).ok).toBe(false);
  });

  it("link lost follows the heartbeat", () => {
    expect(judge("linkLost", "is", [true], ctx({ v: vehicle({ connected: false }) })).ok).toBe(true);
  });

  it("message contains: any phrase, case and spacing ignored, empty phrases ignored", () => {
    const c = ctx({ messages: ["PreArm:  Battery   low"] });
    expect(judge("message", "contains", ["", "battery low"], c).ok).toBe(true);
    expect(judge("message", "contains", [""], c).ok).toBe(false);
    expect(judge("message", "contains", ["gps"], ctx()).ok).toBe(false); // no messages = unknown
  });

  it("distance from a point needs a valid point and a position", () => {
    const v = vehicle({ lat: 41.87, lon: -87.61 });
    expect(judge("distFromPoint", "lt", [1], ctx({ v }), "41.87, -87.61").ok).toBe(true);
    expect(judge("distFromPoint", "lt", [1e9], ctx({ v }), "not a point").ok).toBe(false);
    expect(judge("distFromPoint", "lt", [1e9], ctx({ v: vehicle({ hasPosition: false }) }), "41.87, -87.61").ok).toBe(false);
  });

  it("an input that no longer exists (deleted function / button) is false", () => {
    expect(evalCondition(cond("rule:gone", "is", [true]), inputFor("rule:gone", []), ctx()).ok).toBe(false);
  });
});

describe("asksFirst", () => {
  it("vehicle commands ask unless the function's prompt is off", () => {
    expect(asksFirst({ confirm: true }, act("setServo", {}))).toBe(true);
    expect(asksFirst({ confirm: false }, act("setServo", {}))).toBe(false);
    expect(asksFirst({}, act("rtl", {}))).toBe(true); // missing = on
  });

  it("arm / disarm always ask; reading never does; UI actions never do", () => {
    expect(asksFirst({ confirm: false }, act("arm", {}))).toBe(true);
    expect(asksFirst({ confirm: false }, act("disarm", {}))).toBe(true);
    expect(asksFirst({ confirm: true }, act("readMission", {}))).toBe(false);
    expect(asksFirst({ confirm: true }, act("message", {}))).toBe(false);
  });
});
