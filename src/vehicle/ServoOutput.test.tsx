// Component test: VEHICLE > Servo Output shows one row per output in the vehicle's parameter list
// with its live position, and writes a change straight away (param_set), asking first while
// the vehicle is armed.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import type { Param, ParamMeta, VehicleState } from "../core/types";
import { startApp, vehicle, type App } from "../test/harness";

const FUNCTIONS: [number, string][] = [
  [0, "Disabled"],
  [4, "Aileron"],
  [19, "Elevator"],
  [21, "Rudder"],
  [70, "Throttle"],
];

/** SERVO1…3 (function, reversed, min, trim, max), as ArduPilot reports them. */
function params(): Param[] {
  const out: Param[] = [];
  const add = (name: string, value: number) => out.push({ name, value, ptype: 4, default: null });
  [
    [4, 0],
    [19, 1],
    [0, 0],
  ].forEach(([func, rev], i) => {
    const n = i + 1;
    add(`SERVO${n}_FUNCTION`, func);
    add(`SERVO${n}_REVERSED`, rev);
    add(`SERVO${n}_MIN`, 1100);
    add(`SERVO${n}_TRIM`, 1500);
    add(`SERVO${n}_MAX`, 1900);
  });
  add("SERVO_RATE", 50);
  return out;
}

const meta = (): Record<string, ParamMeta> => {
  const doc = (values: [number, string][], range: [number, number] | null): ParamMeta => ({
    displayName: "",
    description: "",
    units: "",
    range,
    increment: null,
    values,
    bitmask: [],
    readOnly: false,
    rebootRequired: false,
    user: "Standard",
  });
  const m: Record<string, ParamMeta> = {};
  for (let n = 1; n <= 3; n++) {
    m[`SERVO${n}_FUNCTION`] = doc(FUNCTIONS, null);
    for (const f of ["MIN", "TRIM", "MAX"]) m[`SERVO${n}_${f}`] = doc([], [800, 2200]);
  }
  m.SERVO1_MAX = doc([], [800, 1901]); // 1 µs of room: the arrows stop there
  return m;
};

let app: App;
/** What the "are you sure?" dialog answers. */
let answer = false;
/** The vehicle takes this long to answer a param_set (0 = at once); the most answered at once. */
let setDelay = 0;
let inFlight = 0;
let maxInFlight = 0;

async function start(v: VehicleState) {
  app = await startApp({
    reply: (cmd, a) => {
      if (cmd === "params_download") return { params: params(), hasDefaults: false, via: "ftp" };
      if (cmd === "param_meta") return { source: "test", params: meta() };
      if (cmd === "param_set") {
        if (!setDelay) return a.value;
        maxInFlight = Math.max(maxInFlight, ++inFlight);
        return new Promise((r) =>
          setTimeout(() => {
            inFlight--;
            r(a.value);
          }, setDelay),
        );
      }
      if (cmd === "plugin:dialog|message") return answer ? "Yes" : "No";
      return undefined;
    },
  });
  await app.sendTelemetry(v);
  const ps = await import("./paramStore");
  await ps.refreshParams({ sysid: v.sysid, compid: v.compid });
  await ps.loadMeta(v.firmware);
  const { ServoOutput } = await import("./ServoOutput");
  render(<ServoOutput />);
  return ps;
}

const writes = () =>
  app
    .commands()
    .filter((c) => c.cmd === "param_set")
    .map((c) => [c.args.name, c.args.value]);
const row = (n: number) => screen.getByText(String(n), { selector: "td.servo-n" }).closest("tr") as HTMLElement;

beforeEach(() => {
  answer = false;
  setDelay = 0;
  inFlight = 0;
  maxInFlight = 0;
});

describe("Servo Output page", () => {
  it("lists each output with its live position and parameters", async () => {
    await start(vehicle({ servoOutputs: [1234, 1900, 0] }));
    await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
    expect(within(row(1)).getByText("1234")).toBeInTheDocument();
    expect(within(row(3)).getByText("–", { selector: ".servo-pwm" })).toBeInTheDocument(); // not reported
    expect(within(row(1)).getByLabelText("Function of output 1")).toHaveValue("4");
    expect(within(row(1)).getByRole("option", { name: "Throttle - 70" })).toBeInTheDocument(); // number beside the name
    expect(within(row(2)).getByLabelText("Reverse output 2")).toBeChecked();
    expect(row(3)).toHaveClass("servo-disabled");
    expect(
      within(row(1))
        .getAllByRole("textbox")
        .map((i) => (i as HTMLInputElement).value),
    ).toEqual(["1100", "1500", "1900"]);
  });

  it("writes a change straight away", async () => {
    const ps = await start(vehicle());
    await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
    fireEvent.change(within(row(3)).getByLabelText("Function of output 3"), { target: { value: "70" } });
    fireEvent.click(within(row(1)).getByLabelText("Reverse output 1"));
    const trim = within(row(2)).getAllByRole("textbox")[1];
    fireEvent.focus(trim);
    fireEvent.change(trim, { target: { value: "1520" } });
    fireEvent.blur(trim);
    await waitFor(() =>
      expect(writes()).toEqual([
        ["SERVO3_FUNCTION", 70],
        ["SERVO1_REVERSED", 1],
        ["SERVO2_TRIM", 1520],
      ]),
    );
    await waitFor(() => expect(ps.paramStore.get().byName.get("SERVO3_FUNCTION")?.value).toBe(70));
    await waitFor(() => expect(within(row(3)).getByLabelText("Function of output 3")).toHaveValue("70"));
  });

  it("changes made while a write is on its way are queued: one at a time, the newest only", async () => {
    setDelay = 150;
    await start(vehicle());
    await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
    const func = () => within(row(1)).getByLabelText("Function of output 1");
    fireEvent.change(func(), { target: { value: "21" } });
    expect(func()).not.toBeDisabled(); // not locked meanwhile
    fireEvent.change(func(), { target: { value: "19" } });
    fireEvent.change(func(), { target: { value: "70" } });
    expect(func()).toHaveValue("70");
    await waitFor(
      () =>
        expect(writes()).toEqual([
          ["SERVO1_FUNCTION", 21],
          ["SERVO1_FUNCTION", 70],
        ]),
      { timeout: 2000 },
    );
    expect(maxInFlight).toBe(1);
    await act(() => new Promise((r) => setTimeout(r, 400)));
    expect(func()).toHaveValue("70"); // never flicks back to an older value
  });

  it("asks first while the vehicle is armed", async () => {
    await start(vehicle({ armed: true }));
    await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
    fireEvent.change(within(row(1)).getByLabelText("Function of output 1"), { target: { value: "21" } });
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(writes()).toEqual([]); // said no
    const asked = app.calls.filter((c) => c.cmd === "plugin:dialog|message");
    expect(String(asked[0]?.args.message)).toContain("The vehicle is ARMED.");

    answer = true;
    fireEvent.change(within(row(1)).getByLabelText("Function of output 1"), { target: { value: "21" } });
    await waitFor(() => expect(writes()).toEqual([["SERVO1_FUNCTION", 21]]));
  });

  it("marks a trim outside min … max", async () => {
    await start(vehicle());
    await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
    const [, trim] = within(row(1)).getAllByRole("textbox");
    fireEvent.focus(trim);
    fireEvent.change(trim, { target: { value: "2000" } });
    fireEvent.blur(trim);
    await waitFor(() => expect(writes()).toEqual([["SERVO1_TRIM", 2000]]));
    await waitFor(() => expect(within(row(1)).getAllByRole("textbox")[1]).toHaveClass("bad"));
  });

  describe("▲ ▼ arrows", () => {
    const click = (el: HTMLElement) => {
      fireEvent.pointerDown(el, { button: 0 });
      fireEvent.pointerUp(el, { button: 0 });
    };
    const wait = (ms: number) => act(() => new Promise((r) => setTimeout(r, ms)));

    it("step by 1 and write once, after the last click", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      const up = screen.getByLabelText("Trim of output 1 up");
      click(up);
      click(up);
      click(up);
      click(screen.getByLabelText("Trim of output 1 down"));
      expect(screen.getByLabelText("Trim of output 1")).toHaveValue("1502");
      expect(screen.getByLabelText("Trim of output 1")).toHaveClass("pending");
      await wait(200);
      expect(writes()).toEqual([]); // still clicking, maybe
      await waitFor(() => expect(writes()).toEqual([["SERVO1_TRIM", 1502]]), { timeout: 2000 });
      await waitFor(() => expect(screen.getByLabelText("Trim of output 1")).not.toHaveClass("pending"));
    });

    it("stop at the documented range", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      const up = screen.getByLabelText("Max of output 1 up");
      for (let i = 0; i < 3; i++) click(up);
      expect(screen.getByLabelText("Max of output 1")).toHaveValue("1901");
      await waitFor(() => expect(writes()).toEqual([["SERVO1_MAX", 1901]]), { timeout: 2000 });
    });

    it("repeat while held", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      const down = screen.getByLabelText("Min of output 2 down");
      fireEvent.pointerDown(down, { button: 0 });
      await wait(700); // 1 step, then a repeat every 60 ms after 400 ms
      fireEvent.pointerUp(down, { button: 0 });
      const shown = Number((screen.getByLabelText("Min of output 2") as HTMLInputElement).value);
      expect(shown).toBeLessThan(1100 - 3);
      await waitFor(() => expect(writes()).toEqual([["SERVO2_MIN", shown]]), { timeout: 2000 });
    });

    it("Up / Down keys step the typed value, written on Enter", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      const box = screen.getByLabelText("Min of output 3");
      fireEvent.focus(box);
      fireEvent.keyDown(box, { key: "ArrowUp" });
      fireEvent.keyDown(box, { key: "ArrowUp" });
      expect(box).toHaveValue("1102");
      expect(writes()).toEqual([]);
      fireEvent.keyDown(box, { key: "Enter" });
      fireEvent.blur(box);
      await waitFor(() => expect(writes()).toEqual([["SERVO3_MIN", 1102]]));
    });

    it("the mouse wheel steps a clicked-in box, written by itself after a pause", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      const box = screen.getByLabelText("Trim of output 2");
      // Not clicked in: the wheel scrolls the page, the value stays.
      fireEvent.wheel(box, { deltaY: -100 });
      expect(box).toHaveValue("1500");
      act(() => box.focus());
      const notch = (deltaY: number) => {
        const e = new WheelEvent("wheel", { deltaY, bubbles: true, cancelable: true });
        box.dispatchEvent(e);
        return e.defaultPrevented;
      };
      expect(notch(-100)).toBe(true); // the page doesn't scroll meanwhile
      act(() => void notch(-100));
      act(() => void notch(-100));
      act(() => void notch(100));
      expect(box).toHaveValue("1502");
      expect(box).toHaveClass("pending");
      expect(writes()).toEqual([]);
      await waitFor(() => expect(writes()).toEqual([["SERVO2_TRIM", 1502]]), { timeout: 2000 });
      // Still in the box: the wheel goes on from the written value.
      act(() => void notch(-100));
      expect(box).toHaveValue("1503");
      await waitFor(
        () =>
          expect(writes()).toEqual([
            ["SERVO2_TRIM", 1502],
            ["SERVO2_TRIM", 1503],
          ]),
        { timeout: 2000 },
      );
    });

    it("the multiplier amounts can be edited (✎), checked, reset or canceled", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      fireEvent.click(screen.getByRole("button", { name: "Edit arrow steps" }));
      const boxes = () => [1, 2, 3, 4].map((i) => screen.getByLabelText(`Arrow step ${i}`) as HTMLInputElement);
      expect(boxes().map((b) => b.value)).toEqual(["1", "5", "10", "100"]);
      ["2", "20", "0", "500"].forEach((v, i) => fireEvent.change(boxes()[i], { target: { value: v } }));
      expect(boxes()[2]).toHaveClass("bad");
      expect(screen.getByRole("button", { name: "Save arrow steps" })).toBeDisabled(); // 0 isn't allowed
      fireEvent.change(boxes()[2], { target: { value: "50" } });
      fireEvent.keyDown(boxes()[2], { key: "Enter" });
      expect(screen.getAllByRole("radio").map((r) => r.textContent)).toEqual(["2×", "20×", "50×", "500×"]);
      expect(JSON.parse(localStorage.getItem("mcs.setup.servoSteps.v1")!)).toEqual([2, 20, 50, 500]);
      fireEvent.click(screen.getByRole("radio", { name: "20×" }));
      click(screen.getByLabelText("Trim of output 3 up"));
      expect(screen.getByLabelText("Trim of output 3")).toHaveValue("1520");
      await waitFor(() => expect(writes()).toEqual([["SERVO3_TRIM", 1520]]), { timeout: 2000 });
      // Cancel (or Esc) keeps them; Defaults puts 1 / 5 / 10 / 100 back.
      fireEvent.click(screen.getByRole("button", { name: "Edit arrow steps" }));
      fireEvent.change(boxes()[0], { target: { value: "7" } });
      fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
      expect(screen.getAllByRole("radio").map((r) => r.textContent)).toEqual(["2×", "20×", "50×", "500×"]);
      fireEvent.click(screen.getByRole("button", { name: "Edit arrow steps" }));
      fireEvent.click(screen.getByRole("button", { name: "Defaults" }));
      fireEvent.click(screen.getByRole("button", { name: "Save arrow steps" }));
      expect(screen.getAllByRole("radio").map((r) => r.textContent)).toEqual(["1×", "5×", "10×", "100×"]);
      expect(screen.getByRole("radio", { name: "5×" })).toBeChecked(); // still the second one
    });

    it("multiply each click by the chosen 1× / 5× / 10× / 100×, kept for next time", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      expect(screen.getByRole("radio", { name: "1×" })).toBeChecked();
      fireEvent.click(screen.getByRole("radio", { name: "100×" }));
      expect(screen.getByRole("radio", { name: "100×" })).toBeChecked();
      expect(screen.getByRole("radio", { name: "1×" })).not.toBeChecked();
      click(screen.getByLabelText("Max of output 2 down"));
      expect(screen.getByLabelText("Max of output 2")).toHaveValue("1800");
      fireEvent.click(screen.getByRole("radio", { name: "5×" }));
      click(screen.getByLabelText("Max of output 2 up")); // 1800 + 5: no snapping to a grid
      expect(screen.getByLabelText("Max of output 2")).toHaveValue("1805");
      await waitFor(() => expect(writes()).toEqual([["SERVO2_MAX", 1805]]), { timeout: 2000 });
      // The Up / Down keys use it too.
      const box = screen.getByLabelText("Min of output 3");
      fireEvent.focus(box);
      fireEvent.keyDown(box, { key: "ArrowDown" });
      expect(box).toHaveValue("1095");
      expect(localStorage.getItem("mcs.setup.servoStepIdx")).toBe("1");
      await waitFor(
        () =>
          expect(writes()).toEqual([
            ["SERVO2_MAX", 1805],
            ["SERVO3_MIN", 1095],
          ]),
        { timeout: 2000 },
      );
    });

    it("are off when the vehicle isn't the parameters' source", async () => {
      const ps = await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      await act(async () => ps.paramStore.set({ ...ps.paramStore.get(), sysid: null, source: "file x.param" }));
      await waitFor(() => expect(screen.getByLabelText("Trim of output 1 up")).toBeDisabled());
    });
  });

  describe("trim slider", () => {
    const slide = (n: number, v: number) => {
      const s = screen.getByLabelText(`Trim slider of output ${n}`);
      fireEvent.change(s, { target: { value: String(v) } });
      return s;
    };
    const letGo = (el: HTMLElement) => fireEvent.pointerUp(el);

    it("moves only the trim with Equidistant off, written when let go", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      expect(screen.getByRole("button", { name: "Equidistant" })).toHaveAttribute("aria-pressed", "false");
      const s = slide(2, 1450);
      expect(screen.getByLabelText("Trim of output 2")).toHaveValue("1450"); // shown while dragging
      expect(screen.getByLabelText("Min of output 2")).toHaveValue("1100");
      expect(writes()).toEqual([]);
      letGo(s);
      await waitFor(() => expect(writes()).toEqual([["SERVO2_TRIM", 1450]]));
    });

    it("with Equidistant on, sets Min and Max the same distance either side (kept for next time)", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      fireEvent.click(screen.getByRole("button", { name: "Equidistant" }));
      expect(screen.getByRole("button", { name: "Equidistant" })).toHaveAttribute("aria-pressed", "true");
      expect(localStorage.getItem("mcs.setup.servoEquidistant")).toBe("true");
      const s = slide(2, 1450); // span 1100 … 1900: 400 either side
      expect(screen.getByLabelText("Min of output 2")).toHaveValue("1050");
      expect(screen.getByLabelText("Max of output 2")).toHaveValue("1850");
      letGo(s);
      await waitFor(() =>
        expect(writes()).toEqual([
          ["SERVO2_MIN", 1050], // moving down: the widening side first
          ["SERVO2_TRIM", 1450],
          ["SERVO2_MAX", 1850],
        ]),
      );
    });

    it("Equidistant stays within the documented ranges, both sides alike", async () => {
      await start(vehicle());
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      fireEvent.click(screen.getByRole("button", { name: "Equidistant" }));
      letGo(slide(1, 1550)); // SERVO1_MAX tops out at 1901: 351 either side
      await waitFor(() =>
        expect(writes()).toEqual([
          ["SERVO1_MAX", 1901],
          ["SERVO1_TRIM", 1550],
          ["SERVO1_MIN", 1199],
        ]),
      );
    });

    it("asks once while armed, not per parameter", async () => {
      await start(vehicle({ armed: true }));
      await waitFor(() => expect(document.querySelectorAll("tbody tr")).toHaveLength(3));
      fireEvent.click(screen.getByRole("button", { name: "Equidistant" }));
      letGo(slide(3, 1520));
      await act(() => new Promise((r) => setTimeout(r, 50)));
      expect(writes()).toEqual([]); // said no
      expect(screen.getByLabelText("Trim of output 3")).toHaveValue("1500"); // back as it was
      answer = true;
      letGo(slide(3, 1520));
      await waitFor(() => expect(writes()).toHaveLength(3));
      expect(app.calls.filter((c) => c.cmd === "plugin:dialog|message")).toHaveLength(2);
    });
  });

  it("PX4 has no servo page", async () => {
    app = await startApp();
    await app.sendTelemetry(vehicle({ firmware: "Px4" }));
    const { ServoOutput } = await import("./ServoOutput");
    render(<ServoOutput />);
    expect(await screen.findByText(/Servo Output is for ArduPilot vehicles/)).toBeInTheDocument();
  });
});
