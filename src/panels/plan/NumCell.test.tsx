// Component test: the mission table's number cells (every editable number in it: leg values,
// position, altitude, parameter columns, Raw P1-P4, the new-item defaults) step with the mouse
// wheel while focused, a burst of ticks being one undo step; unfocused, the wheel scrolls.
import { act, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { loadMission } from "../../mission/planStore";
import { NumCell } from "./NumCell";
import { altWheelStep } from "./WaypointTablePanel";

/** The clock NumCell reads to tell a burst of ticks (< 1 s apart) from a new edit: set by each test. */
let now = 0;
beforeEach(() => {
  now = 1000;
  vi.spyOn(performance, "now").mockImplementation(() => now);
});
afterEach(() => vi.restoreAllMocks());

const setup = (props: Partial<Parameters<typeof NumCell>[0]> = {}) => {
  const onCommit = vi.fn<(v: number, continuing?: boolean, from?: number) => boolean | void>();
  const { container } = render(<NumCell value={100} decimals={1} wheelStep={1} onCommit={onCommit} {...props} />);
  const input = container.querySelector("input")!;
  return { input, onCommit };
};

describe("NumCell: the mouse wheel", () => {
  it("does nothing until the cell has the focus", () => {
    const { input, onCommit } = setup();
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).not.toHaveBeenCalled();
  });

  it("steps up and down, Shift ×10, Ctrl ×0.1; ticks in a burst continue the same edit", () => {
    const { input, onCommit } = setup();
    act(() => input.focus());
    fireEvent.wheel(input, { deltaY: -100 });
    now += 100;
    fireEvent.wheel(input, { deltaY: -100, shiftKey: true });
    now += 100;
    fireEvent.wheel(input, { deltaY: 100, ctrlKey: true });
    expect(onCommit.mock.calls).toEqual([
      [101, false, 100],
      [110, true, 101],
      [109.9, true, 110],
    ]);
    // A second later: a new edit, from the value shown.
    now += 1000;
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(101, false, 100);
  });

  it("typing, focusing again or an undo / load ends the burst; a number typed is where the wheel goes on from", () => {
    const { input, onCommit } = setup();
    act(() => input.focus());
    fireEvent.wheel(input, { deltaY: -100 }); // 101
    fireEvent.change(input, { target: { value: "200" } });
    now += 100;
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(201, false, 200); // from the 200 typed, a new edit
    fireEvent.change(input, { target: { value: "abc" } });
    now += 100;
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(101, false, 100); // not a number: from the value shown
    act(() => input.blur());
    act(() => input.focus());
    now += 100;
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(101, false, 100);
    now += 100;
    act(() => loadMission({ home: null, items: [] } as never, false, "mission")); // the history jumps
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(101, false, 100);
  });

  it("scaled: the third significant figure a tick", () => {
    const { input, onCommit } = setup({ value: 4000, wheelScaled: true });
    act(() => input.focus());
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenCalledWith(4010, false, 4000);
  });

  it("a value refused (validate) isn't committed", () => {
    const { input, onCommit } = setup({ value: 89.99999, decimals: 7, wheelStep: 1e-5, validate: (v) => Math.abs(v) <= 90 });
    act(() => input.focus());
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(90, false, 89.99999);
    now += 100;
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenCalledTimes(1);
  });

  it("typed text takes a decimal comma", () => {
    const { input, onCommit } = setup();
    act(() => input.focus());
    fireEvent.change(input, { target: { value: "12,5" } });
    fireEvent.blur(input);
    expect(onCommit).toHaveBeenCalledWith(12.5);
  });
});

describe("NumCell: one of several cells edited together (multi)", () => {
  it("commits a number typed even when it is the cell's own value (the others may differ)", () => {
    const { input, onCommit } = setup({ multi: true });
    act(() => input.focus());
    // Typed over the selected text: "1", "10", "100".
    for (const t of ["1", "10", "100"]) fireEvent.change(input, { target: { value: t } });
    fireEvent.blur(input);
    expect(onCommit).toHaveBeenCalledWith(100);
  });

  it("but not when nothing was typed (clicking through), nor when not edited together", () => {
    const multi = setup({ multi: true });
    act(() => multi.input.focus());
    fireEvent.blur(multi.input);
    expect(multi.onCommit).not.toHaveBeenCalled();
    const single = setup();
    act(() => single.input.focus());
    for (const t of ["1", "10", "100"]) fireEvent.change(single.input, { target: { value: t } });
    fireEvent.blur(single.input);
    expect(single.onCommit).not.toHaveBeenCalled();
  });
});

describe("altWheelStep: the altitude cells' step follows the mission's altitude range", () => {
  it("about 1 % of the range, as 1, 2 or 5 × a power of ten, at least 1", () => {
    expect(altWheelStep([100, 400])).toBe(2); // 300 m range
    expect(altWheelStep([500, 3500])).toBe(20); // 3000 ft
    expect(altWheelStep([0, 60000])).toBe(500);
    expect(altWheelStep([100, 130])).toBe(1);
  });

  it("no range (one altitude, or all the same): none, the step grows with the value", () => {
    expect(altWheelStep([])).toBeNull();
    expect(altWheelStep([300])).toBeNull();
    expect(altWheelStep([300, 300])).toBeNull();
  });
});

describe("NumCell: the keyboard", () => {
  it("Enter commits what was typed; Escape drops it", () => {
    const { input, onCommit } = setup();
    act(() => input.focus());
    fireEvent.change(input, { target: { value: "250" } });
    fireEvent.keyDown(input, { key: "Escape" });
    expect(onCommit).not.toHaveBeenCalled();
    expect(input.value).toBe("100");
    act(() => input.focus());
    fireEvent.change(input, { target: { value: "250" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(onCommit).toHaveBeenCalledExactlyOnceWith(250);
  });
});
