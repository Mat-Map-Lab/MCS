// Spoken alerts: what is said for each change on a vehicle (vehicleAlerts, pure), which vehicle
// messages are said, and the whole path: telemetry / status-text events → speechSynthesis, with
// the setting, playback and repeats respected.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, vehicle } from "../test/harness";
import { METRIC } from "./units";
import { SPOKEN_ALERTS_DEFAULT, type SpokenAlerts, type Track, saysMessage, vehicleAlerts } from "./spokenAlerts";
import type { VehicleState } from "./types";

const S = SPOKEN_ALERTS_DEFAULT;
const FEET = { ...METRIC, alt: "ft" };

/** Feed states one after another; what was said at each. */
function run(states: Partial<VehicleState>[], s: SpokenAlerts = S, units = METRIC, stepMs = 1000): string[][] {
  let track: Track | undefined;
  return states.map((over, i) => {
    const r = vehicleAlerts(track, vehicle(over), s, i * stepMs, units);
    track = r.track;
    return r.say;
  });
}

describe("vehicleAlerts", () => {
  it("says nothing about the state a vehicle was first heard in", () => {
    expect(run([{ armed: true, modeName: "RTL", systemStatus: 5, fenceBreached: true }])).toEqual([[]]);
  });

  it("says armed, disarmed and mode changes", () => {
    expect(run([{}, { armed: true }, { armed: true, modeName: "Loiter" }, { armed: false, modeName: "Loiter" }])).toEqual([
      [], ["Armed"], ["Mode Loiter"], ["Disarmed"],
    ]);
  });

  it("leaves out what is turned off", () => {
    expect(run([{}, { armed: true, modeName: "RTL" }], { ...S, armed: false, mode: false })).toEqual([[], []]);
  });

  it("says a failsafe once, an emergency and a fence breach", () => {
    expect(run([{}, { systemStatus: 5 }, { systemStatus: 5 }, { systemStatus: 6 }, { systemStatus: 4, fenceBreached: true }])).toEqual([
      [], ["Failsafe"], [], ["Emergency"], ["Fence breached"],
    ]);
  });

  it("says a low battery when it falls to the line, again each minute while armed, not at the line again", () => {
    const said = run(
      [{ batteryRemaining: 30 }, { batteryRemaining: 20 }, { batteryRemaining: 21 }, { batteryRemaining: 20 }, { batteryRemaining: 19, armed: true }],
      S, METRIC, 30_000,
    );
    expect(said).toEqual([[], ["Battery low, 20 percent"], [], [], ["Armed", "Battery low, 19 percent"]]);
    // Back over 25 %, then down again: said again.
    expect(run([{ batteryRemaining: 30 }, { batteryRemaining: 15 }, { batteryRemaining: 26 }, { batteryRemaining: 18 }])).toEqual([
      [], ["Battery low, 15 percent"], [], ["Battery low, 18 percent"],
    ]);
  });

  it("says a low battery by voltage, and one already low when first heard", () => {
    const s = { ...S, batteryPercent: 0, batteryVoltage: 10.5 };
    expect(run([{ batteryVoltage: 11.1, batteryRemaining: -1 }, { batteryVoltage: 10.4, batteryRemaining: -1 }], s)).toEqual([[], ["Battery low, 10.4 volts"]]);
    expect(run([{ batteryRemaining: 10 }])).toEqual([["Battery low, 10 percent"]]);
  });

  it("says the link lost and back, and keeps the state from before the loss", () => {
    expect(run([{ armed: true }, { armed: true, connected: false }, { armed: true, connected: true }])).toEqual([[], ["Link lost"], ["Link regained"]]);
  });

  it("says a waypoint reached when asked to", () => {
    const s = { ...S, waypoint: true };
    expect(run([{ lastWpReached: null }, { lastWpReached: 3 }, { lastWpReached: 3 }, { lastWpReached: 4 }], s)).toEqual([[], ["Waypoint 3"], [], ["Waypoint 4"]]);
  });

  it("calls out altitude marks in the chosen unit while armed, once per mark", () => {
    const s = { ...S, armed: false, altStep: 100 * 0.3048 }; // 100 ft
    const ft = (x: number) => x * 0.3048;
    const said = run([{ armed: true, altRel: 0 }, { armed: true, altRel: ft(98) }, { armed: true, altRel: ft(105) }, { armed: true, altRel: ft(150) }, { armed: true, altRel: ft(199) }, { armed: true, altRel: ft(101) }], s, FEET);
    expect(said).toEqual([[], ["Altitude 100 feet"], [], [], ["Altitude 200 feet"], ["Altitude 100 feet"]]);
    // Disarmed: no callouts.
    expect(run([{ altRel: 0 }, { altRel: ft(100) }], s, FEET)).toEqual([[], []]);
  });

  it("calls out distance from home", () => {
    const s = { ...S, armed: false, distStep: 500 };
    const home = { lat: 41.87, lon: -87.61, alt: 180 };
    const at = (d: number) => ({ armed: true, home, readouts: { distHome: d } });
    expect(run([at(10), at(490), at(1010)], s)).toEqual([[], ["Distance 500 meters"], ["Distance 1000 meters"]]);
  });
});

describe("saysMessage", () => {
  it("says messages this severe or more, and failsafe messages whatever their severity", () => {
    expect(saysMessage({ severity: 2, text: "PreArm: Throttle below failsafe" }, S)).toBe(true);
    expect(saysMessage({ severity: 4, text: "Low airspeed" }, S)).toBe(false);
    expect(saysMessage({ severity: 4, text: "Radio Failsafe - Continuing Auto" }, S)).toBe(true);
    expect(saysMessage({ severity: 4, text: "Radio Failsafe" }, { ...S, failsafe: false })).toBe(false);
    expect(saysMessage({ severity: 0, text: "Crash" }, { ...S, messages: -1, failsafe: false })).toBe(false);
  });
});

describe("spoken alerts in the app", () => {
  let said: string[];
  beforeEach(() => {
    said = [];
    vi.stubGlobal("SpeechSynthesisUtterance", class {
      text: string;
      onend: (() => void) | null = null;
      constructor(t: string) {
        this.text = t;
      }
    });
    vi.stubGlobal("speechSynthesis", {
      speaking: false,
      pending: false,
      getVoices: () => [],
      cancel: () => {},
      // Each line ends at once (MCS hands over the next one when the last has ended).
      speak: (u: { text: string; onend: (() => void) | null }) => {
        said.push(u.text);
        u.onend?.();
      },
    });
  });
  afterEach(() => vi.unstubAllGlobals());

  it("is off until turned on, then reads out telemetry changes and vehicle messages, once a minute for the same message", async () => {
    localStorage.clear();
    const app = await startApp();
    const alerts = await import("./spokenAlerts");
    await alerts.startSpokenAlerts();
    await app.sendTelemetry(vehicle());
    await app.sendTelemetry(vehicle({ modeName: "Loiter" }));
    await app.emit("status-text", { sysid: 1, severity: 0, text: "Crash: Disarming", time: 0 });
    expect(said).toEqual([]);
    // Turned on: changes from now are said (it kept watching while off).
    alerts.setSpokenAlerts({ ...alerts.getSpokenAlerts(), enabled: true });
    await app.sendTelemetry(vehicle());
    expect(said).toEqual(["Mode Auto"]);
    said.length = 0;
    await app.sendTelemetry(vehicle({ armed: true }));
    await app.sendTelemetry([vehicle({ armed: true, modeName: "RTL" }), vehicle({ sysid: 2 })]);
    await app.emit("status-text", { sysid: 1, severity: 2, text: "PreArm: Compass not calibrated", time: 0 });
    await app.emit("status-text", { sysid: 1, severity: 2, text: "PreArm: Compass not calibrated", time: 0 });
    await app.emit("status-text", { sysid: 1, severity: 6, text: "Reached waypoint #2", time: 0 });
    expect(said).toEqual(["Armed", "Vehicle 1, Mode RTL", "Vehicle 1, PreArm: Compass not calibrated"]);

    // Turned off: nothing.
    alerts.setSpokenAlerts({ ...alerts.getSpokenAlerts(), enabled: false });
    await app.sendTelemetry([vehicle({ armed: false, modeName: "RTL" }), vehicle({ sysid: 2 })]);
    expect(said).toHaveLength(3);
  });

  it("stops an alert being said when alerts are turned off or playback starts", async () => {
    // Lines don't end by themselves here: the first one is still being said.
    let canceled = 0;
    vi.stubGlobal("speechSynthesis", {
      getVoices: () => [],
      speak: (u: { text: string }) => said.push(u.text),
      cancel: () => canceled++,
    });
    localStorage.clear();
    const app = await startApp();
    const alerts = await import("./spokenAlerts");
    alerts.setSpokenAlerts({ ...alerts.getSpokenAlerts(), enabled: true });
    await alerts.startSpokenAlerts();
    await app.sendTelemetry(vehicle());
    await app.sendTelemetry(vehicle({ armed: true, modeName: "Loiter" }));
    expect(said).toEqual(["Armed"]); // "Mode Loiter" waits
    alerts.setSpokenAlerts({ ...alerts.getSpokenAlerts(), enabled: false });
    expect(canceled).toBe(1);
    expect(said).toEqual(["Armed"]); // and is taken back

    alerts.setSpokenAlerts({ ...alerts.getSpokenAlerts(), enabled: true });
    await app.sendTelemetry(vehicle({ armed: false, modeName: "Loiter" }));
    expect(said).toEqual(["Armed", "Disarmed"]);
    app.telemetry.linkStore.set({ ...app.telemetry.linkStore.get(), playback: true });
    expect(canceled).toBe(2);
  });

  it("says nothing while a telemetry log is played back", async () => {
    localStorage.clear();
    const app = await startApp({ playback: true });
    const alerts = await import("./spokenAlerts");
    alerts.setSpokenAlerts({ ...alerts.getSpokenAlerts(), enabled: true });
    await alerts.startSpokenAlerts();
    await app.sendTelemetry(vehicle());
    await app.sendTelemetry(vehicle({ armed: true }));
    await app.emit("status-text", { sysid: 1, severity: 0, text: "Crash: Disarming", time: 0 });
    expect(said).toEqual([]);
  });
});
