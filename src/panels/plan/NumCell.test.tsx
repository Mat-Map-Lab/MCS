// Component test: the mission table's number cells (every editable number in it: leg values,
// position, altitude, parameter columns, Raw P1-P4, the new-item defaults) step with the mouse
// wheel while focused, a burst of ticks being one undo step; unfocused, the wheel scrolls.
import { act, fireEvent, render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { NumCell } from "./WaypointTablePanel";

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
    fireEvent.wheel(input, { deltaY: -100, shiftKey: true });
    fireEvent.wheel(input, { deltaY: 100, ctrlKey: true });
    expect(onCommit.mock.calls).toEqual([[101, false], [110, true], [109.9, true]]);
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
