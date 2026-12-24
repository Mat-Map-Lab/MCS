// Integration tests of the UI side of logic functions (the engine runs in Rust: mcs-logic, tested
// there). The Rust side is Tauri's mockIPC: what the UI sends is what it invokes, what Rust says
// is the "logic" event emitted here.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, cond, control, logicState, rule, startApp, vehicle, type App } from "../test/harness";
import type { Mission } from "../core/types";

let app: App;
const texts = () => app.telemetry.messagesStore.get().map((m) => m.text);
const sentTo = (cmd: string) => app.commands().filter((c) => c.cmd === cmd);

beforeEach(async () => {
  vi.useFakeTimers();
  app = await startApp();
});

describe("start", () => {
  it("shows the functions, buttons and state Rust has", async () => {
    const r = rule({ conditions: [cond("armed", "is", [true])], actions: [] });
    app = await startApp({
      logic: {
        rules: [r],
        controls: [control("s", "Hold", "switch")],
        state: logicState({ active: { [r.id]: true }, switches: { s: true } }),
      },
    });
    expect(app.engine.rulesStore.get()).toEqual([r]);
    expect(app.engine.controlsStore.get()).toHaveLength(1);
    expect(app.engine.activeStore.get()).toEqual({ [r.id]: true });
    expect(app.engine.switchStore.get()).toEqual({ s: true });
  });

  it("moves the functions saved in this window to Rust once (nothing saved there yet)", async () => {
    const r = { ...rule({ conditions: [], actions: [] }), confirm: undefined } as never;
    localStorage.setItem("mcs.logic.rules.v1", JSON.stringify([r]));
    localStorage.setItem("mcs.logic.controls.v1", JSON.stringify([{ id: "b", name: "Drop", type: "button" }]));
    app = await startApp({ logic: { stored: false } });
    const rules = sentTo("logic_set_rules");
    expect(rules).toHaveLength(1);
    expect((rules[0].args.rules as { confirm: boolean }[])[0].confirm).toBe(true); // missing = on
    expect(sentTo("logic_set_controls")).toHaveLength(1);
    expect(app.engine.rulesStore.get()).toHaveLength(1);

    // Already stored in Rust: never again.
    app = await startApp({ logic: { stored: true } });
    expect(sentTo("logic_set_rules")).toHaveLength(0);
  });

  it("tells Rust which vehicle is selected, and when that changes", async () => {
    await app.sendTelemetry([vehicle({ sysid: 1 }), vehicle({ sysid: 2 })]);
    app.telemetry.selectedSysidStore.set(2);
    await vi.advanceTimersByTimeAsync(0);
    expect(app.calls.filter((c) => c.cmd === "logic_select_vehicle").map((c) => c.args.sysid)).toContain(2);
  });
});

describe("edits and controls go to Rust, in order", () => {
  it("saveRules / saveControls / switches / buttons", async () => {
    const r = rule({ conditions: [], actions: [] });
    app.engine.saveRules([r]);
    app.engine.saveRules([{ ...r, name: "renamed" }]);
    app.engine.saveControls([control("b", "Drop", "button")]);
    app.engine.pressButton("b");
    app.engine.setSwitch("s", "toggle");
    await vi.advanceTimersByTimeAsync(0);
    expect(app.commands().map((c) => c.cmd)).toEqual(["logic_set_rules", "logic_set_rules", "logic_set_controls", "logic_press", "logic_set_switch"]);
    expect((app.commands()[1].args.rules as { name: string }[])[0].name).toBe("renamed");
    expect(app.commands()[4].args).toEqual({ id: "s", state: "toggle" });
    expect(app.engine.switchStore.get()).toEqual({ s: true }); // shown at once
  });

  it("a failed save is reported, and later edits still go", async () => {
    app = await startApp({ reply: (cmd) => (cmd === "logic_set_rules" ? Promise.reject("disk full") : undefined) });
    app.engine.saveRules([]);
    app.engine.saveControls([]);
    await vi.advanceTimersByTimeAsync(0);
    expect(texts().some((t) => t.includes("could not save the functions: disk full"))).toBe(true);
    expect(sentTo("logic_set_controls")).toHaveLength(1);
  });
});

describe("what Rust says", () => {
  it("state: active functions, HUD texts in their colors, live values", async () => {
    await app.sendLogic({
      type: "state",
      ...logicState({
        active: { r: true },
        pressed: ["b"],
        hud: [{ text: "LOW", color: "red", large: true }],
        live: { r: { c: { ok: true, value: 15 } } },
      }),
    });
    expect(app.engine.activeStore.get()).toEqual({ r: true });
    expect(app.engine.pressedStore.get()).toEqual({ b: true });
    expect(app.engine.hudTextStore.get()).toEqual([{ text: "LOW", color: "#ff4848", large: true }]);
    expect(app.engine.liveStore.get().r.c).toEqual({ ok: true, value: 15 });
  });

  it("messages go to the Messages tab", async () => {
    await app.sendLogic({ type: "message", text: 'Logic "R": sent: return to launch (RTL)', severity: 6, popup: false });
    expect(texts()).toContain('Logic "R": sent: return to launch (RTL)');
  });

  it("asks Send / Don't send and answers Rust", async () => {
    const q = () => document.querySelectorAll(".logic-ask");
    const button = (label: RegExp) => [...document.querySelectorAll<HTMLButtonElement>(".logic-ask button")].find((b) => label.test(b.textContent ?? ""))!;
    await app.sendLogic({ type: "ask", id: 7, from: "function", rule: "Payload", what: "set servo 9 to 1900 µs", secondsLeft: 20 });
    expect(q()).toHaveLength(1);
    expect(q()[0].textContent).toContain('Logic function "Payload" wants to:');
    expect(q()[0].textContent).toContain("Set servo 9 to 1900 µs");
    await vi.advanceTimersByTimeAsync(3000);
    expect(button(/Don't send/).textContent).toBe("Don't send (17)");
    button(/^Send$/).click();
    expect(q()).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(0);
    expect(sentTo("logic_answer").map((c) => c.args)).toEqual([{ id: 7, send: true }]);
  });

  it("questions follow Rust's list: shown again after a reload, gone when Rust closes them", async () => {
    const ask = { id: 3, from: "function" as const, rule: "R", what: "arm the vehicle", secondsLeft: 12 };
    app = await startApp({ logic: { state: logicState({ asks: [ask] }) } });
    expect(document.querySelectorAll(".logic-ask")).toHaveLength(1);
    await app.sendLogic({ type: "askClosed", id: 3 }); // timed out in Rust
    expect(document.querySelectorAll(".logic-ask")).toHaveLength(0);
  });

  it("supplies the planned mission for 'write the mission'", async () => {
    const planStore = await import("../mission/planStore");
    const m: Mission = {
      home: null,
      items: [{ command: 16, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x: 41, y: -87, z: 100, autocontinue: true }],
    };
    planStore.loadMission(m, true, "mission");
    await app.sendLogic({ type: "needPlan", request: 5 });
    const reply = sentTo("logic_plan_reply");
    expect(reply).toHaveLength(1);
    expect(reply[0].args.request).toBe(5);
    expect((reply[0].args.mission as Mission).items).toHaveLength(1);

    await app.sendLogic({ type: "missionWritten", sysid: 1, mission: m, plan: true });
    expect(planStore.docStore("mission").get().dirty).toBe(false);
    expect(texts().some((t) => t.includes("written to vehicle: 1 item"))).toBe(true);
  });

  it("shows a mission a function read in PLAN", async () => {
    const planStore = await import("../mission/planStore");
    const m: Mission = {
      home: null,
      items: [{ command: 22, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x: 41, y: -87, z: 50, autocontinue: true }],
    };
    await app.sendLogic({ type: "missionRead", sysid: 1, mission: m, plan: true });
    const { items } = planStore.docStore("mission").get();
    expect(items).toHaveLength(1);
    // Read again, unchanged: the plan (its rows' surveys and locks) stays as it is.
    await app.sendLogic({ type: "missionRead", sysid: 1, mission: m, plan: true });
    expect(planStore.docStore("mission").get().items).toBe(items);
  });

  it("a plugin's question names the plugin; what a plugin reads or writes leaves PLAN alone", async () => {
    const planStore = await import("../mission/planStore");
    const vm = await import("../mission/vehicleMission");
    await app.sendLogic({ type: "ask", id: 9, from: "plugin", rule: "Tracker", what: "change mode to RTL", secondsLeft: 20 });
    expect(document.querySelector(".logic-ask")?.textContent).toContain('Plugin "Tracker" wants to:');
    const m: Mission = {
      home: null,
      items: [{ command: 16, frame: 3, param1: 0, param2: 0, param3: 0, param4: 0, x: 41, y: -87, z: 50, autocontinue: true }],
    };
    await app.sendLogic({ type: "missionRead", sysid: 1, mission: m, plan: false });
    await app.sendLogic({ type: "missionWritten", sysid: 1, mission: m, plan: false });
    expect(planStore.docStore("mission").get().items).toHaveLength(0);
    expect(vm.vehicleListStore("mission").get()?.mission.items).toHaveLength(1);
  });

  it("switches screen only to a screen that exists", async () => {
    const nav = await import("../shell/navigation");
    await app.sendLogic({ type: "screen", screen: "plan" });
    expect(nav.screenStore.get()).toBe("plan");
    await app.sendLogic({ type: "screen", screen: "deleted-one" });
    expect(nav.screenStore.get()).toBe("plan");
  });
});

describe("files", () => {
  it("a control keeps its actions and ask-first style; unknown actions are left out and named", () => {
    const text = JSON.stringify({
      format: "mcs-logic-functions",
      rules: [],
      controls: [
        {
          id: "rb",
          name: "Reboot",
          type: "button",
          confirm: "hold",
          holdMs: 60000,
          revertOnRefusal: true,
          actions: [act("command", { command: 246, p1: 1 }), { id: "a", kind: "teleport", when: "start", params: {} }],
          offActions: [act("rtl", {})],
        },
        {
          id: "l",
          name: "Lights",
          type: "switch",
          confirm: "maybe",
          revertOnRefusal: true,
          actions: [act("setRelay", { relay: 0, state: "on" })],
          offActions: [act("setRelay", { relay: 0, state: "off" })],
        },
        { id: "old", name: "Old", type: "button" },
      ],
    });
    expect(app.engine.importText(text)).toEqual({
      rules: 0,
      controls: 3,
      disabled: [],
      leftOut: [{ name: 'Button "Reboot"', unknown: ['action "teleport"'] }],
    });
    const [rb, l, old] = app.engine.controlsStore.get();
    expect([rb.confirm, rb.actions.map((a) => a.kind), rb.offActions]).toEqual(["hold", ["command"], []]); // a button has no "off"
    expect([l.confirm, l.offActions.map((a) => a.params.state)]).toEqual(["double", ["off"]]); // unknown style: the default
    expect([l.revertOnRefusal, rb.revertOnRefusal, old.revertOnRefusal]).toEqual([true, false, false]); // switches only
    expect([rb.holdMs, old.holdMs]).toEqual([10000, 3000]); // within 0.5-10 s; the default when missing
    expect([old.actions, old.offActions, old.confirm]).toEqual([[], [], "double"]); // from an older version
  });

  it("import leaves out actions and operators this version doesn't know, and switches the function off", () => {
    const text = JSON.stringify({
      format: "mcs-logic-functions",
      rules: [
        {
          id: "x",
          name: "From the future",
          conditions: [cond("armed", "is", [true]), { id: "c", input: "armed", op: "isMaybe", values: [] }],
          actions: [act("rtl", {}), { id: "a", kind: "teleport", when: "start", params: {} }],
        },
      ],
    });
    expect(app.engine.importText(text)).toEqual({
      rules: 1,
      controls: 0,
      disabled: [{ name: "From the future", unknown: ['operator "isMaybe"', 'action "teleport"'] }],
      leftOut: [],
    });
    const r = app.engine.rulesStore.get()[0];
    expect(r.enabled).toBe(false); // never runs with half its conditions or actions
    expect(r.conditions.map((c) => c.op)).toEqual(["is"]);
    expect(r.actions.map((a) => a.kind)).toEqual(["rtl"]);
    expect([r.vehicle, r.vehicleKind]).toEqual([{ kind: "selected" }, "any"]);
  });

  it("import switches off a function whose input this version doesn't know", () => {
    const text = JSON.stringify({
      format: "mcs-logic-functions",
      rules: [{ id: "x", name: "Warp", conditions: [cond("warpFactor", "is", [9])], actions: [act("rtl", {})] }],
    });
    expect(app.engine.importText(text).disabled).toEqual([{ name: "Warp", unknown: ['input "warpFactor"'] }]);
    const r = app.engine.rulesStore.get()[0];
    expect([r.enabled, r.conditions.length, r.actions.length]).toEqual([false, 0, 1]);
  });

  it("import keeps a function's vehicle and kind, and drops ones it doesn't know", () => {
    const text = JSON.stringify({
      format: "mcs-logic-functions",
      rules: [
        { id: "a", name: "A", conditions: [], actions: [], vehicle: { kind: "sysid", sysid: 2 }, vehicleKind: "fixedWing" },
        { id: "b", name: "B", conditions: [], actions: [], vehicle: { kind: "sysid", sysid: 999 }, vehicleKind: "submarine" },
      ],
    });
    app.engine.importText(text);
    const [a, b] = app.engine.rulesStore.get();
    expect([a.vehicle, a.vehicleKind]).toEqual([{ kind: "sysid", sysid: 2 }, "fixedWing"]);
    expect([b.vehicle, b.vehicleKind]).toEqual([{ kind: "selected" }, "any"]);
  });
});
