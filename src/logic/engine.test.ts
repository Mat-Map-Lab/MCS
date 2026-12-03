// Integration tests of the logic engine as the app runs it: telemetry arrives as the Rust pump's
// "telemetry" event (mocked Tauri events), the engine's own timers run (fake time), and what it
// sends to the vehicle is what the UI invokes (mocked IPC).
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, cond, rule, startApp, vehicle, type App } from "../test/harness";

const low = cond("field:batteryRemaining", "lt", [20]);
const servo = (n = 9, pwm = 1500) => act("setServo", { servo: n, pwm });
const sent = (app: App) => app.commands().filter((c) => c.cmd === "send_command");
/** Let the engine see the telemetry (its debounce is 100 ms, its timer 250 ms). */
const settle = (ms = 300) => vi.advanceTimersByTimeAsync(ms);
const texts = (app: App) => app.telemetry.messagesStore.get().map((m) => m.text);

let app: App;
beforeEach(async () => {
  vi.useFakeTimers();
  app = await startApp();
});

describe("sending vehicle commands", () => {
  it("sends once when the function becomes active, with the right MAVLink command", async () => {
    app.engine.saveRules([rule({ conditions: [low], actions: [servo(9, 1900)] })]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 80 }));
    await settle();
    expect(sent(app)).toHaveLength(0);

    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle();
    expect(sent(app)).toEqual([{ cmd: "send_command", args: { sysid: 1, command: 183, params: [9, 1900, 0, 0, 0, 0, 0] } }]);
  });

  it("never repeats while the function stays active", async () => {
    app.engine.saveRules([rule({ conditions: [low], actions: [servo()] })]);
    for (let i = 0; i < 50; i++) {
      await app.sendTelemetry(vehicle({ batteryRemaining: 15 - (i % 3) }));
      await settle(100);
    }
    await settle(60_000);
    expect(sent(app)).toHaveLength(1);
  });

  it("does not send to a vehicle that stopped sending heartbeats, and says so", async () => {
    app.engine.saveRules([rule({ conditions: [low], actions: [servo()] })]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15, connected: false }));
    await settle();
    expect(sent(app)).toHaveLength(0);
    expect(texts(app).some((t) => t.includes("not sent (no vehicle connected)"))).toBe(true);
  });

  it("logs a failed command instead of throwing", async () => {
    app = await startApp({ reply: (cmd) => (cmd === "send_command" ? Promise.reject("no vehicle with system id 1") : undefined) });
    app.engine.saveRules([rule({ name: "Drop", conditions: [low], actions: [servo()] })]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle();
    expect(texts(app).some((t) => t.startsWith('Logic "Drop"') && t.includes("failed"))).toBe(true);
  });

  it("acts on the vehicle selected in the UI only", async () => {
    app.engine.saveRules([rule({ conditions: [low], actions: [servo()] })]);
    // Vehicle 2 is low but vehicle 1 (selected: the first one) is not.
    await app.sendTelemetry([vehicle({ sysid: 1 }), vehicle({ sysid: 2, batteryRemaining: 10 })]);
    await settle();
    expect(sent(app)).toHaveLength(0);
    app.telemetry.selectedSysidStore.set(2);
    await settle();
    expect(sent(app).map((c) => c.args.sysid)).toEqual([2]);
  });
});

describe("timing guards", () => {
  it("hold time: active only after the conditions stay true that long", async () => {
    app.engine.saveRules([rule({ conditions: [low], holdSec: 3, actions: [servo()] })]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle(2_500);
    expect(sent(app)).toHaveLength(0);
    await settle(1_000);
    expect(sent(app)).toHaveLength(1);
  });

  it("hold time restarts when the value drops out in between", async () => {
    app.engine.saveRules([rule({ conditions: [low], holdSec: 3, actions: [servo()] })]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle(2_000);
    await app.sendTelemetry(vehicle({ batteryRemaining: 25 }));
    await settle(500);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle(2_500);
    expect(sent(app)).toHaveLength(0);
    await settle(1_000);
    expect(sent(app)).toHaveLength(1);
  });

  it("a vehicle command is not sent again within 30 s of the last one", async () => {
    app.engine.saveRules([rule({ conditions: [low], actions: [servo()] })]);
    const cycle = async (pct: number) => {
      await app.sendTelemetry(vehicle({ batteryRemaining: pct }));
      await settle();
    };
    await cycle(15); // sent
    await cycle(25);
    await cycle(15); // within 30 s: skipped
    expect(sent(app)).toHaveLength(1);
    await cycle(25);
    await settle(30_000);
    await cycle(15);
    expect(sent(app)).toHaveLength(2);
  });

  it("a button press is deliberate: the repeat guard doesn't apply", async () => {
    app.engine.saveControls([{ id: "b1", name: "Drop", type: "button" }]);
    app.engine.saveRules([rule({ conditions: [cond("ctrl:b1", "is", [true])], actions: [servo()] })]);
    await app.sendTelemetry(vehicle());
    app.engine.pressButton("b1");
    await settle(1_000);
    app.engine.pressButton("b1");
    await settle(1_000);
    expect(sent(app)).toHaveLength(2);
  });
});

describe("start / end actions and switching off", () => {
  it("runs 'when it stops' actions when the conditions go false", async () => {
    app.engine.saveRules([rule({ conditions: [low], actions: [servo(9, 1900), act("setServo", { servo: 9, pwm: 1100 }, "end")] })]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle();
    await app.sendTelemetry(vehicle({ batteryRemaining: 25 }));
    await settle();
    expect(sent(app).map((c) => (c.args.params as number[])[1])).toEqual([1900, 1100]);
  });

  it("disabling an active function just stops it: no 'when it stops' actions", async () => {
    const r = rule({ conditions: [low], actions: [servo(9, 1900), act("setServo", { servo: 9, pwm: 1100 }, "end")] });
    app.engine.saveRules([r]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle();
    app.engine.saveRules([{ ...r, enabled: false }]);
    await settle();
    expect(sent(app)).toHaveLength(1);
    expect(app.engine.activeStore.get()[r.id]).toBe(false);
  });

  it("match 'any' vs 'all'", async () => {
    const armed = cond("armed", "is", [true]);
    const any = rule({ match: "any", conditions: [low, armed], actions: [servo(1)] });
    const all = rule({ match: "all", conditions: [low, armed], actions: [servo(2)] });
    app.engine.saveRules([any, all]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15, armed: false }));
    await settle();
    expect(app.engine.activeStore.get()).toEqual({ [any.id]: true, [all.id]: false });
  });

  it("a function with no conditions never runs", async () => {
    app.engine.saveRules([rule({ conditions: [], actions: [servo()] })]);
    await app.sendTelemetry(vehicle());
    await settle(5_000);
    expect(sent(app)).toHaveLength(0);
  });
});

describe("asking first", () => {
  const question = () => document.querySelector(".logic-ask");
  const button = (label: RegExp) =>
    [...document.querySelectorAll<HTMLButtonElement>(".logic-ask button")].find((b) => label.test(b.textContent ?? ""))!;

  it("with 'Prompt for confirmation' on, nothing is sent until Send is clicked", async () => {
    app.engine.saveRules([rule({ confirm: true, conditions: [low], actions: [servo()] })]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle();
    expect(question()).not.toBeNull();
    expect(sent(app)).toHaveLength(0);
    button(/^Send$/).click();
    await settle();
    expect(sent(app)).toHaveLength(1);
    expect(question()).toBeNull();
  });

  it("no answer in 20 s = not sent", async () => {
    app.engine.saveRules([rule({ confirm: true, conditions: [low], actions: [servo()] })]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle(21_000);
    expect(question()).toBeNull();
    expect(sent(app)).toHaveLength(0);
    expect(texts(app).some((t) => t.includes("not sent (no answer)"))).toBe(true);
  });

  it("arm always asks, even with the prompt off", async () => {
    app.engine.saveRules([rule({ confirm: false, conditions: [cond("armed", "is", [false])], actions: [act("arm", {})] })]);
    await app.sendTelemetry(vehicle({ armed: false }));
    await settle();
    expect(question()).not.toBeNull();
    expect(app.commands().filter((c) => c.cmd === "arm")).toHaveLength(0);
    button(/Don't send/).click();
    await settle();
    expect(app.commands().filter((c) => c.cmd === "arm")).toHaveLength(0);
  });

  it("does not ask twice while a question is open", async () => {
    app.engine.saveRules([rule({ confirm: true, conditions: [low], actions: [servo()] })]);
    for (const pct of [15, 25, 15, 25, 15]) {
      await app.sendTelemetry(vehicle({ batteryRemaining: pct }));
      await settle();
    }
    expect(document.querySelectorAll(".logic-ask")).toHaveLength(1);
  });
});

describe("mission actions", () => {
  it("'Write mission' refuses an empty plan (it would erase the vehicle's mission)", async () => {
    app.engine.saveRules([rule({ name: "W", conditions: [low], actions: [act("writeMission", {})] })]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 15 }));
    await settle();
    expect(app.commands().filter((c) => c.cmd === "mission_upload")).toHaveLength(0);
    expect(texts(app).some((t) => t.includes("the planned mission is empty"))).toBe(true);
  });
});
