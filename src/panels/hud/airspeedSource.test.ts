import { describe, expect, it } from "vitest";
import { type HudData, WIDGET_BY_ID } from "./hudWidgets";
import type { AirspeedSource, VehicleState } from "../../core/types";
import { vehicle } from "../../test/harness";

/** A canvas that records the texts drawn and the fill color each was drawn in. */
function recorder() {
  const texts: { s: string; color: string }[] = [];
  const state: Record<string, unknown> = { fillStyle: "" };
  const ctx = new Proxy(state, {
    get: (t, k) => {
      if (k === "fillText") return (s: string) => texts.push({ s, color: String(t.fillStyle) });
      if (k === "measureText") return (s: string) => ({ width: s.length * 7 });
      if (k in t) return t[k as string];
      return () => {};
    },
    set: (t, k, val) => {
      t[k as string] = val;
      return true;
    },
  });
  return { ctx: ctx as unknown as CanvasRenderingContext2D, texts };
}

function draw(id: string, v: VehicleState | null, editing = false) {
  const { ctx, texts } = recorder();
  const units = { speed: "ms", alt: "m" } as unknown as HudData["units"];
  const d = { v, units, message: null, now: new Date(), editing } as HudData;
  const drew = WIDGET_BY_ID.get(id)!.draw(ctx, 62, 300, 1, d);
  return { drew, texts };
}

describe("airspeed source flag", () => {
  it.each<[AirspeedSource, string]>([
    ["sensor", "AIR"],
    ["synthetic", "SYN"],
    ["none", "NO SRC"],
  ])("%s shows %s", (source, label) => {
    expect(draw("airspeedSource", vehicle({ airspeedSource: source })).texts.map((t) => t.s)).toEqual([label]);
  });

  it("is hidden when unknown (other vehicles, before SYS_STATUS), shown on LAYOUT", () => {
    expect(draw("airspeedSource", vehicle({ airspeedSource: null })).drew).toBe(false);
    expect(draw("airspeedSource", null).drew).toBe(false);
    expect(draw("airspeedSource", null, true).texts.map((t) => t.s)).toEqual(["AIR"]);
  });

  it("dims the speed tape's number only when TECS uses no airspeed", () => {
    const valueColor = (source: AirspeedSource | null) =>
      draw("speed", vehicle({ airspeed: 21, airspeedSource: source })).texts.find((t) => t.s === "21")!.color;
    expect(valueColor("sensor")).toBe("#fff");
    expect(valueColor("synthetic")).toBe("#fff");
    expect(valueColor(null)).toBe("#fff");
    expect(valueColor("none")).not.toBe("#fff");
  });
});
