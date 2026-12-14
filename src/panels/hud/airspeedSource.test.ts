import { describe, expect, it } from "vitest";
import { type HudData, WIDGET_BY_ID } from "./hudWidgets";
import { METRIC } from "../../core/units";
import type { AirspeedSource, VehicleState } from "../../core/types";
import { vehicle } from "../../test/harness";

/** A canvas that records the texts drawn and the fill color each was drawn in, and its fills. */
function recorder() {
  const texts: { s: string; color: string }[] = [];
  const fills: string[] = [];
  const state: Record<string, unknown> = { fillStyle: "" };
  const ctx = new Proxy(state, {
    get: (t, k) => {
      if (k === "fillText") return (s: string) => texts.push({ s, color: String(t.fillStyle) });
      if (k === "fill") return () => fills.push(String(t.fillStyle));
      if (k === "measureText") return (s: string) => ({ width: s.length * 7 });
      if (k in t) return t[k as string];
      return () => {};
    },
    set: (t, k, val) => {
      t[k as string] = val;
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, texts, fills };
}

function draw(id: string, v: VehicleState | null, options: Partial<Pick<HudData, "editing" | "speedSource">> = {}) {
  const { ctx, texts, fills } = recorder();
  const d: HudData = { v, units: METRIC, message: null, now: new Date(), editing: false, ...options };
  const drew = WIDGET_BY_ID.get(id)!.draw(ctx, 62, 300, 1, d);
  return { drew, texts, fills };
}

describe("airspeed source flag", () => {
  it.each<[AirspeedSource, string]>([
    ["sensor", "AIR"],
    ["synthetic", "SYN"],
    ["none", "NO SRC"],
  ])("%s shows %s", (source, label) => {
    expect(draw("airspeedSource", vehicle({ airspeedSource: source })).texts.map((t) => t.s)).toEqual([label]);
  });

  it("is green when flying as set up, amber for a fitted sensor not in use and for NO SRC", () => {
    const pill = (airspeedSource: AirspeedSource, airspeedSensorFitted: boolean) =>
      draw("airspeedSource", vehicle({ airspeedSource, airspeedSensorFitted })).fills[0];
    const green = pill("sensor", true);
    expect(pill("synthetic", false)).toBe(green); // no sensor: SYN is the normal setup
    const amber = pill("synthetic", true); // the sensor failed or ARSPD_USE is 0
    expect(amber).not.toBe(green);
    expect(pill("none", false)).toBe(amber);
    expect(pill("none", true)).toBe(amber);
  });

  it("is hidden when unknown (other vehicles, before SYS_STATUS), shown on LAYOUT", () => {
    expect(draw("airspeedSource", vehicle({ airspeedSource: null })).drew).toBe(false);
    expect(draw("airspeedSource", null).drew).toBe(false);
    expect(draw("airspeedSource", null, { editing: true }).texts.map((t) => t.s)).toEqual(["AIR"]);
  });

  it("the speed tape (autopilot's airspeed, the default) dims its number only when TECS flies on none", () => {
    const valueColor = (source: AirspeedSource | null, tecs: number | null) =>
      draw("speed", vehicle({ airspeed: 21, airspeedSource: source, tecsAirspeed: tecs })).texts.find((t) => t.s === "21")!.color;
    expect(valueColor("sensor", 21)).toBe("#fff");
    expect(valueColor("synthetic", 21)).toBe("#fff");
    expect(valueColor(null, null)).toBe("#fff");
    expect(valueColor("none", null)).not.toBe("#fff");
  });

  it("shows the synthetic airspeed TECS flies on instead of an unused sensor's reading", () => {
    const texts = draw("speed", vehicle({ airspeed: 31, airspeedSource: "synthetic", syntheticAirspeed: 26, tecsAirspeed: 26 })).texts.map((t) => t.s);
    expect(texts).toContain("26");
    expect(texts).not.toContain("31");
  });

  it("synthetic mode before a wind estimate: ---", () => {
    const { texts } = draw("speed", vehicle({ airspeed: 31, airspeedSource: "sensor", tecsAirspeed: 31, syntheticAirspeed: null }), { speedSource: "synthetic" });
    expect(texts.map((t) => t.s)).toContain("---");
    expect(texts.map((t) => t.s)).not.toContain("31");
  });

  it("dims the raw sensor in reported mode while TECS uses a different estimate", () => {
    const v = vehicle({ airspeed: 31, airspeedSource: "synthetic", syntheticAirspeed: 26, tecsAirspeed: 26 });
    const reported = draw("speed", v, { speedSource: "reported" }).texts.find((t) => t.s === "31");
    const synthetic = draw("speed", v, { speedSource: "synthetic" }).texts.find((t) => t.s === "26");
    expect(reported).toBeDefined();
    expect(reported?.color).not.toBe("#fff");
    expect(synthetic?.color).toBe("#fff");
  });

  it("a multirotor still displays ground speed when the synthetic mode is selected", () => {
    const v = vehicle({ vehicleClass: "copter", airspeed: 31, groundspeed: 17, syntheticAirspeed: null });
    const { texts } = draw("speed", v, { speedSource: "synthetic" });
    expect(texts).toContainEqual({ s: "17", color: "#fff" });
    expect(texts.map((t) => t.s)).not.toContain("---");
  });
});
