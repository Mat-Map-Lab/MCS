// Component test: LAYOUT > AHRS / HUD > Airspeed colors and Target markers save what the HUD draws.
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { startApp, vehicle } from "../test/harness";

beforeEach(() => localStorage.clear());

async function open() {
  const app = await startApp();
  const editor = await import("./TapesEditor");
  const style = await import("../panels/hud/tapeStyle");
  const ps = await import("../vehicle/paramStore");
  return { app, editor, style, ps };
}

describe("LAYOUT > Airspeed colors", () => {
  it("a limit from a parameter, or your own speed in your units; bands on and off; default", async () => {
    localStorage.setItem("mcs.units.v2", JSON.stringify({ speed: "kph" }));
    const { app, editor, style, ps } = await open();
    // ArduPlane 4.4: the list shows the vehicle's names, the setting keeps the current ones.
    await app.sendTelemetry(vehicle());
    ps.singleParamStore.set({ sysid: 1, values: new Map([["ARSPD_FBW_MIN", 12]]) });
    const { container } = render(<editor.SpeedBandsFields />);
    const min = screen.getByLabelText("Minimum speed from") as HTMLSelectElement;
    expect(min.selectedOptions[0].textContent).toBe("ARSPD_FBW_MIN");
    expect(min.value).toBe("AIRSPEED_MIN");

    fireEvent.change(min, { target: { value: "(own value)" } });
    expect(style.getSpeedBands().limits.min).toMatchObject({ from: "value", value: 12 }); // starts where it was
    const input = container.querySelector(".speed-limit input") as HTMLInputElement;
    fireEvent.focus(input);
    fireEvent.change(input, { target: { value: "54" } });
    fireEvent.blur(input);
    expect(style.getSpeedBands().limits.min.value).toBeCloseTo(15); // 54 kph

    fireEvent.click(screen.getByLabelText("Green, minimum to maximum"));
    fireEvent.change(screen.getByLabelText("Airspeed colors width"), { target: { value: "9" } });
    expect(style.getSpeedBands()).toMatchObject({ show: { low: true, caution: true, normal: false, high: true }, width: 9 });

    fireEvent.click(screen.getByRole("button", { name: "Default airspeed colors", hidden: true }));
    expect(style.getSpeedBands()).toEqual(style.DEFAULT_SPEED_BANDS);
  });
});

describe("LAYOUT > Speed tape > Airspeed shown", () => {
  it("picks the speed tape's airspeed; the autopilot's by default; a bad saved value falls back", async () => {
    const { editor, style } = await open();
    render(<editor.SpeedTapeEditor />);
    const group = screen.getByRole("radiogroup", { name: "Airspeed shown" });
    expect(style.getSpeedTapeSource()).toBe("autopilot");
    expect(group.querySelector("input:checked")!.closest("label")).toHaveTextContent("Autopilot's airspeed (default)");
    fireEvent.click(screen.getByLabelText(/Synthetic estimate/));
    expect(style.getSpeedTapeSource()).toBe("synthetic");
    fireEvent.click(screen.getByLabelText(/Reported airspeed/));
    expect(style.getSpeedTapeSource()).toBe("reported");
    const settings = await import("../core/settings");
    settings.setSetting(style.SPEED_SOURCE_KEY, "nonsense");
    expect(style.getSpeedTapeSource()).toBe("autopilot");
  });
});

describe("LAYOUT > Altitude tape > Altitude shown", () => {
  it("picks the altitude tape's altitude; relative by default; a bad saved value falls back", async () => {
    const { editor, style } = await open();
    render(<editor.AltitudeTapeEditor />);
    const group = screen.getByRole("radiogroup", { name: "Altitude shown" });
    expect(style.getAltTapeSource()).toBe("relative");
    expect(group.querySelector("input:checked")!.closest("label")).toHaveTextContent("Relative (above home) (default)");
    fireEvent.click(screen.getByLabelText(/Above terrain \(AGL\)/));
    expect(style.getAltTapeSource()).toBe("terrain");
    fireEvent.click(screen.getByLabelText(/Absolute \(MSL\)/));
    expect(style.getAltTapeSource()).toBe("msl");
    const settings = await import("../core/settings");
    settings.setSetting(style.ALT_SOURCE_KEY, "nonsense");
    expect(style.getAltTapeSource()).toBe("relative");
  });
});

describe("speed tape value", () => {
  const v = (over: Partial<import("../panels/hud/tapeStyle").AirspeedFields>) => ({ airspeed: 30, airspeedSource: null, syntheticAirspeed: 25, tecsAirspeed: null, ...over });
  it("autopilot: what TECS flies on; the reported one dimmed when it flies on none; unknown source = reported", async () => {
    const { style } = await open();
    const f = style.speedTapeValue;
    expect(f(v({}), "autopilot")).toEqual({ value: 30, dim: false }); // PX4
    expect(f(v({ airspeedSource: "sensor", tecsAirspeed: 30 }), "autopilot")).toEqual({ value: 30, dim: false });
    expect(f(v({ airspeedSource: "synthetic", tecsAirspeed: 25 }), "autopilot")).toEqual({ value: 25, dim: false }); // unused sensor still reporting
    expect(f(v({ airspeedSource: "none" }), "autopilot")).toEqual({ value: 30, dim: true });
  });
  it("reported and synthetic: dimmed whenever TECS isn't flying on the number shown", async () => {
    const { style } = await open();
    const f = style.speedTapeValue;
    expect(f(v({ airspeedSource: "sensor", tecsAirspeed: 30 }), "reported")).toEqual({ value: 30, dim: false });
    expect(f(v({ airspeedSource: "synthetic", tecsAirspeed: 25 }), "reported")).toEqual({ value: 30, dim: true });
    expect(f(v({ airspeedSource: "synthetic", tecsAirspeed: 25 }), "synthetic")).toEqual({ value: 25, dim: false });
    expect(f(v({ airspeedSource: "sensor", tecsAirspeed: 30 }), "synthetic")).toEqual({ value: 25, dim: true });
    expect(f(v({ airspeedSource: "sensor", tecsAirspeed: 30, syntheticAirspeed: null }), "synthetic")).toEqual({ value: null, dim: true }); // no wind yet: "---"
    expect(f(v({}), "reported")).toEqual({ value: 30, dim: false });
  });
  it("falls back to dimmed reported airspeed when TECS uses a synthetic estimate MCS cannot calculate", async () => {
    const { style } = await open();
    const noEstimate = v({ airspeedSource: "synthetic", tecsAirspeed: null, syntheticAirspeed: null });
    expect(style.speedTapeValue(noEstimate, "autopilot")).toEqual({ value: 30, dim: true });
    expect(style.speedTapeValue(noEstimate, "reported")).toEqual({ value: 30, dim: true });
  });

  it("unknown source (PX4 and others): the reported airspeed in every mode, with or without an estimate", async () => {
    const { style } = await open();
    for (const syntheticAirspeed of [null, 25]) {
      for (const mode of style.SPEED_SOURCES) {
        expect(style.speedTapeValue(v({ syntheticAirspeed }), mode)).toEqual({ value: 30, dim: false });
      }
    }
  });

  it("keeps zero as a valid TECS estimate", async () => {
    const { style } = await open();
    const stopped = v({ airspeedSource: "synthetic", tecsAirspeed: 0, syntheticAirspeed: 0 });
    expect(style.speedTapeValue(stopped, "autopilot")).toEqual({ value: 0, dim: false });
    expect(style.speedTapeValue(stopped, "synthetic")).toEqual({ value: 0, dim: false });
  });
});

describe("LAYOUT > Speed tape / Altitude tape > Target marker", () => {
  it("each tape has its own style, marker size and bar width", async () => {
    const { editor, style } = await open();
    render(<><editor.TargetMarkerFields tape="speed" /><editor.TargetMarkerFields tape="alt" /></>);
    fireEvent.change(screen.getByLabelText("Altitude target style"), { target: { value: "chevron" } });
    fireEvent.change(screen.getByLabelText("Airspeed target bar width"), { target: { value: "14" } });
    fireEvent.change(screen.getByLabelText("Airspeed target marker size"), { target: { value: "8" } });
    expect(style.getTargetStyles()).toEqual({
      speed: { showMarker: true, showBar: true, shape: "tick", size: 8, width: 14 },
      alt: { showMarker: true, showBar: true, shape: "chevron", size: 12, width: 5 },
    });
    fireEvent.click(screen.getByLabelText("Show airspeed target bar"));
    fireEvent.click(screen.getByLabelText("Show altitude target marker"));
    expect(style.getTargetStyles()).toMatchObject({ speed: { showMarker: true, showBar: false }, alt: { showMarker: false, showBar: true } });
    expect(screen.getByLabelText("Airspeed target bar width")).toBeDisabled();
    expect(screen.getByLabelText("Airspeed target marker size")).toBeEnabled();
    // Never over 15 px, whatever a profile brings.
    style.setTargetStyle("alt", { size: 30 });
    expect(style.getTargetStyles().alt.size).toBe(15);
  });
});
