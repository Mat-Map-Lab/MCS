// Component test: the mission table's number cells (every editable number in it: leg values,
// position, altitude, parameter columns, Raw P1-P4, the new-item defaults) step with the mouse
// wheel while focused, a burst of ticks being one undo step; unfocused, the wheel scrolls.
import { act, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { loadMission } from "../../mission/planStore";
import { NumCell, altWheelStep } from "./WaypointTablePanel";

/** The clock NumCell reads to tell a burst of ticks (< 1 s apart) from a new edit: set by each test. */
let now = 0;
beforeEach(() => {
  now = 1000;
  vi.spyOn(performance, "now").mockImplementation(() => now);
});
afterEach(() => vi.restoreAllMocks());

const setup = (props: Partial<Parameters<typeof NumCell>[0]> = {}) => {
  const onCommit = vi.fn<(v: number, continuing?: boolean) => boolean | void>();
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
    expect(onCommit.mock.calls).toEqual([[101, false], [110, true], [109.9, true]]);
    // A second later: a new edit, from the value shown.
    now += 1000;
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(101, false);
  });

  it("typing, focusing again or an undo / load ends the burst; a number typed is where the wheel goes on from", () => {
    const { input, onCommit } = setup();
    act(() => input.focus());
    fireEvent.wheel(input, { deltaY: -100 }); // 101
    fireEvent.change(input, { target: { value: "200" } });
    now += 100;
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(201, false); // from the 200 typed, a new edit
    fireEvent.change(input, { target: { value: "abc" } });
    now += 100;
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(101, false); // not a number: from the value shown
    act(() => input.blur());
    act(() => input.focus());
    now += 100;
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(101, false);
    now += 100;
    act(() => loadMission({ home: null, items: [] } as never, false, "mission")); // the history jumps
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(101, false);
  });

  it("scaled: the third significant figure a tick", () => {
    const { input, onCommit } = setup({ value: 4000, wheelScaled: true });
    act(() => input.focus());
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenCalledWith(4010, false);
  });

  it("a value refused (validate) isn't committed", () => {
    const { input, onCommit } = setup({ value: 89.99999, decimals: 7, wheelStep: 1e-5, validate: (v) => Math.abs(v) <= 90 });
    act(() => input.focus());
    fireEvent.wheel(input, { deltaY: -100 });
    expect(onCommit).toHaveBeenLastCalledWith(90, false);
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
