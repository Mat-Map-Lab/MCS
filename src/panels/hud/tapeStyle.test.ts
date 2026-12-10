// The speed tape's color bands: where they run for given limits, the parameters behind them under
// the names each firmware uses, and the climb rate bar's separate width and height.
import { beforeEach, describe, expect, it } from "vitest";
import { startApp, vehicle } from "../../test/harness";
import { bandSegments } from "./tapeStyle";

const INF = Infinity;
const bands = (stall: number | null, min: number | null, max: number | null) => bandSegments({ stall, min, max }).map((b) => [b.band, b.from, b.to]);
const settle = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => localStorage.clear());

describe("airspeed bands", () => {
  it("red to stall, yellow to minimum, green to maximum, yellow above", () => {
    expect(bands(9, 12, 28)).toEqual([["low", -INF, 9], ["caution", 9, 12], ["normal", 12, 28], ["high", 28, INF]]);
  });
  it("no stall speed: red up to the minimum; unknown limits leave their bands out", () => {
    expect(bands(null, 12, 28)).toEqual([["low", -INF, 12], ["normal", 12, 28], ["high", 28, INF]]);
    expect(bands(null, null, 28)).toEqual([["high", 28, INF]]);
    expect(bands(9, null, null)).toEqual([["low", -INF, 9]]);
    expect(bands(null, null, null)).toEqual([]);
  });
  it("limits out of order never overlap", () => {
    expect(bands(15, 12, 28)).toEqual([["low", -INF, 15], ["normal", 15, 28], ["high", 28, INF]]);
    expect(bands(9, 20, 18)).toEqual([["low", -INF, 9], ["caution", 9, 20], ["high", 20, INF]]);
  });
});

describe("the parameters behind the bands", () => {
  /** Connect a plane whose autopilot has only `onVehicle`; what the reads found. */
  async function connect(onVehicle: Record<string, number>, over: Parameters<typeof vehicle>[0] = {}) {
    const app = await startApp({
      reply: (cmd, a) => (cmd === "param_read" ? ((a.name as string) in onVehicle ? onVehicle[a.name as string] : Promise.reject("no such parameter")) : undefined),
    });
    const sp = await import("./speedParams");
    const style = await import("./tapeStyle");
    sp.startSpeedParamReads();
    await app.sendTelemetry(vehicle(over));
    for (let i = 0; i < 20; i++) await settle();
    const asked = () => app.commands().filter((c) => c.cmd === "param_read").map((c) => c.args.name);
    return { app, sp, style, asked };
  }

  it("ArduPlane with a stall speed: reads just the three, once", async () => {
    const { app, sp, asked } = await connect({ AIRSPEED_STALL: 9, AIRSPEED_MIN: 12, AIRSPEED_MAX: 28 });
    expect(sp.limitSpeeds()).toEqual({ stall: 9, min: 12, max: 28 });
    expect(asked()).toEqual(["AIRSPEED_STALL", "AIRSPEED_MIN", "AIRSPEED_MAX"]);
    await app.sendTelemetry(vehicle({ airspeed: 30 }));
    await settle();
    expect(asked()).toHaveLength(3);
  });

  it("ArduPlane 4.4's names, and its cruise speed in cm/s", async () => {
    const { sp, style } = await connect({ ARSPD_FBW_MIN: 13, ARSPD_FBW_MAX: 25, TRIM_ARSPD_CM: 1800 });
    expect(sp.limitSpeeds()).toEqual({ stall: null, min: 13, max: 25 });
    expect(sp.speedParam("AIRSPEED_MIN")).toEqual({ name: "ARSPD_FBW_MIN", speed: 13 });
    const { limits } = style.getSpeedBands();
    style.setSpeedBands({ limits: { ...limits, max: { ...limits.max, param: "AIRSPEED_CRUISE" } } });
    for (let i = 0; i < 10; i++) await settle();
    expect(sp.limitSpeeds().max).toBe(18);
  });

  it("a new link reads them again, even for the same vehicle", async () => {
    const { app, asked } = await connect({ AIRSPEED_STALL: 9, AIRSPEED_MIN: 12, AIRSPEED_MAX: 28 });
    await (await import("../../vehicle/paramStore")).startParams(); // drops the last link's values
    await app.emit("link-status", { link: 2, connected: true, description: "mock", error: null, playback: false, reconnecting: false });
    await app.sendTelemetry(vehicle());
    for (let i = 0; i < 20; i++) await settle();
    expect(asked()).toHaveLength(6);
  });

  it("a null saved style (an edited profile) is the default one", async () => {
    const { style } = await connect({});
    const defaults = [style.getSpeedBands(), style.getTargetStyles()];
    localStorage.setItem("mcs.hud.speedBands.v1", "null");
    localStorage.setItem("mcs.hud.targets.v1", "null");
    expect([style.getSpeedBands(), style.getTargetStyles()]).toEqual(defaults);
  });

  it("a choice made under the old name works on 4.5 and later", async () => {
    const { sp } = await connect({ AIRSPEED_MIN: 12 });
    expect(sp.currentName("ARSPD_FBW_MIN")).toBe("AIRSPEED_MIN");
    expect(sp.speedParam("ARSPD_FBW_MIN")).toEqual({ name: "AIRSPEED_MIN", speed: 12 });
  });

  it("PX4's names; AIRSPEED_STALL 0 = not set; no reads for a copter", async () => {
    const px4 = await connect({ FW_AIRSPD_STALL: 7, FW_AIRSPD_MIN: 10, FW_AIRSPD_MAX: 20 }, { firmware: "Px4" });
    expect(px4.sp.limitSpeeds()).toEqual({ stall: 7, min: 10, max: 20 });
    const zero = await connect({ AIRSPEED_STALL: 0, AIRSPEED_MIN: 12, AIRSPEED_MAX: 28 });
    expect(zero.sp.limitSpeeds().stall).toBeNull();
    const copter = await connect({ AIRSPEED_MIN: 12 }, { firmware: "ArduCopter", vehicleClass: "copter" });
    expect(copter.asked()).toEqual([]);
  });
});

describe("climb rate bar", () => {
  it("width and height are set apart; a layout saved before keeps its shape", async () => {
    await startApp();
    const { WIDGET_BY_ID, widgetBox } = await import("./hudWidgets");
    const box = (p: object) => {
      const b = widgetBox(WIDGET_BY_ID.get("vsi")!, { x: 0.5, y: 0.5, scale: 1, visible: true, ...p }, 560, 420);
      return [Math.round(b.w), Math.round(b.h)];
    };
    expect(box({})).toEqual([8, 210]);
    expect(box({ scale: 1.5 })).toEqual([12, 315]);
    expect(box({ scale: 1.5, widthScale: 1 })).toEqual([8, 315]);
    expect(box({ widthScale: 4 })).toEqual([32, 210]);
  });
});
