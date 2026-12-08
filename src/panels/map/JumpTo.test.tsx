// Component test: the maps' "Jump to…" window (DATA Flight Map and PLAN Planner Map share it).
// A position in any format MCS reads moves the map; nothing is sent anywhere.
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { startApp, type App } from "../../test/harness";

let app: App;

async function open() {
  cleanup();
  app = await startApp();
  const { JumpToDialog } = await import("./JumpTo");
  const onJump = vi.fn();
  const onClose = vi.fn();
  render(<JumpToDialog doc={document} onJump={onJump} onClose={onClose} />);
  const box = screen.getByRole("textbox", { name: "Coordinates" });
  const type = (text: string) => {
    fireEvent.change(box, { target: { value: text } });
    fireEvent.keyDown(box, { key: "Enter" });
  };
  return { onJump, onClose, type, box, JumpToDialog };
}

describe("Jump to (map right-click menu)", () => {
  it.each([
    ["decimal degrees", "41.858, -87.6085"],
    ["degrees, minutes, seconds", `41°51'28.8"N 87°36'30.6"W`],
    ["UTM", "16T 449493 4634189"],
    ["MGRS", "16TDM4949334189"],
  ])("jumps to a position in %s", async (_name, text) => {
    const { onJump, onClose, type } = await open();
    type(text);
    expect(onJump).toHaveBeenCalledTimes(1);
    const t = onJump.mock.calls[0][0];
    expect(t.lat).toBeCloseTo(41.858, 3);
    expect(t.lon).toBeCloseTo(-87.6085, 3);
    expect(onClose).toHaveBeenCalled();
    expect(app.commands()).toEqual([]); // nothing asked of Rust or the internet
  });

  it("says when the text isn't a position, until it is changed", async () => {
    const { onJump, onClose, type, box } = await open();
    fireEvent.click(screen.getByRole("button", { name: "Go" })); // nothing typed: nothing happens
    expect(screen.queryByText("Not a position MCS reads.")).toBeNull();
    type("Chicago");
    expect(screen.getByText("Not a position MCS reads.")).toBeInTheDocument();
    expect(onJump).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.change(box, { target: { value: "41.858 -87.6085" } });
    expect(screen.queryByText("Not a position MCS reads.")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Go" }));
    expect(onJump).toHaveBeenCalledWith({ lat: 41.858, lon: -87.6085 });
  });

  it("keeps its keys from the map's own listeners (fence drawing, measuring)", async () => {
    const { box, type } = await open();
    const heard = vi.fn();
    window.addEventListener("keydown", heard);
    try {
      type("Chicago"); // Enter, not a position: the window stays open
      fireEvent.keyDown(box, { key: "Escape" });
      expect(heard).not.toHaveBeenCalled();
      // A click on the window's background doesn't take the focus out of it (default prevented);
      // a click in the box does.
      expect(fireEvent.mouseDown(screen.getByText("Jump to"))).toBe(false);
      expect(fireEvent.mouseDown(box)).toBe(true);
    } finally {
      window.removeEventListener("keydown", heard);
    }
  });

  it("is a modal window whose Tab order goes round inside it", async () => {
    const { box } = await open();
    expect(screen.getByRole("dialog")).toHaveAttribute("aria-modal", "true");
    fireEvent.change(box, { target: { value: "1 2" } }); // Go enabled
    const go = screen.getByRole("button", { name: "Go" });
    const cancel = screen.getByRole("button", { name: "Cancel" });
    cancel.focus();
    expect(fireEvent.keyDown(cancel, { key: "Tab" })).toBe(false);
    expect(document.activeElement).toBe(box);
    expect(fireEvent.keyDown(box, { key: "Tab", shiftKey: true })).toBe(false);
    expect(document.activeElement).toBe(cancel);
    fireEvent.keyDown(box, { key: "Tab" });
    expect(document.activeElement).toBe(go);
  });

  it("ties the error to the box for screen readers", async () => {
    const { box, type } = await open();
    expect(box).toHaveAttribute("aria-invalid", "false");
    type("Chicago");
    expect(box).toHaveAttribute("aria-invalid", "true");
    expect(box).toHaveAccessibleDescription("Not a position MCS reads.");
  });

  it("gives the focus back on closing: where it was, else to the map", async () => {
    await open();
    cleanup();
    const { JumpToDialog } = await import("./JumpTo");
    const map = document.body.appendChild(document.createElement("button"));
    map.textContent = "map";
    // Opened from the right-click menu, whose button is gone by the time it closes.
    const menuItem = document.body.appendChild(document.createElement("button"));
    menuItem.focus();
    const first = render(<JumpToDialog doc={document} onJump={() => {}} onClose={() => {}} returnFocus={() => map} />);
    menuItem.remove();
    first.unmount();
    expect(document.activeElement).toBe(map);
    // Opened while something still on the page had the focus: back to it.
    const other = document.body.appendChild(document.createElement("button"));
    other.focus();
    const second = render(<JumpToDialog doc={document} onJump={() => {}} onClose={() => {}} returnFocus={() => map} />);
    expect(document.activeElement).not.toBe(other);
    second.unmount();
    expect(document.activeElement).toBe(other);
    map.remove();
    other.remove();
  });

  it("ignores the Enter that confirms an input method's candidate", async () => {
    const { onJump, box } = await open();
    fireEvent.change(box, { target: { value: "41.858, -87.6085" } });
    fireEvent.keyDown(box, { key: "Enter", isComposing: true });
    expect(onJump).not.toHaveBeenCalled();
    fireEvent.keyDown(box, { key: "Enter" });
    expect(onJump).toHaveBeenCalled();
  });

  it("opens again with what was typed last; Esc closes", async () => {
    const { type, JumpToDialog } = await open();
    type("41.858, -87.6085");
    cleanup();
    const onClose = vi.fn();
    render(<JumpToDialog doc={document} onJump={() => {}} onClose={onClose} />);
    const box = screen.getByRole("textbox", { name: "Coordinates" });
    expect(box).toHaveValue("41.858, -87.6085");
    fireEvent.keyDown(box, { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });
});

describe("jumpMap", () => {
  it("centers the position no farther out than level 15, keeping a closer view", async () => {
    const { jumpMap, JUMP_ZOOM } = await import("./JumpTo");
    const far = { getZoom: () => 5, easeTo: vi.fn() };
    jumpMap(far as never, { lat: 1, lon: 2 });
    expect(far.easeTo).toHaveBeenCalledWith(expect.objectContaining({ center: [2, 1], zoom: JUMP_ZOOM }));
    const close = { getZoom: () => 18, easeTo: vi.fn() };
    jumpMap(close as never, { lat: 1, lon: 2 });
    expect(close.easeTo).toHaveBeenCalledWith(expect.objectContaining({ zoom: 18 }));
  });
});
