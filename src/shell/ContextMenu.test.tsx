// Component test: the one right-click menu (ContextMenu, MenuItem, SubMenu): drawn on the page's
// body, closed by Escape / a press elsewhere / leaving the window / its panel hidden, kept on
// screen, and driven by the arrow keys.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ContextMenu, MenuItem, SubMenu, flyoutAt, keepInWindow } from "./ContextMenu";

function Menu(props: { onClose?: () => void; container?: HTMLElement | null; x?: number; y?: number }) {
  return (
    <ContextMenu x={props.x ?? 10} y={props.y ?? 20} container={props.container} onClose={props.onClose ?? (() => {})} aria-label="Test menu">
      <div className="menu-coords">Heading</div>
      <MenuItem>One</MenuItem>
      <MenuItem disabled>Two</MenuItem>
      <hr />
      <MenuItem>Three</MenuItem>
      <SubMenu label="More">
        <MenuItem>Sub A</MenuItem>
        <MenuItem>Sub B</MenuItem>
      </SubMenu>
    </ContextMenu>
  );
}

const focused = () => document.activeElement?.textContent?.replace("▸", "").trim();
const key = (k: string, el: Element = document.activeElement ?? document.body) => fireEvent.keyDown(el, { key: k });

describe("placement", () => {
  it("keeps a menu inside the window, moved left / up as far as it needs", () => {
    expect(keepInWindow(100, 100, 200, 300, 800, 600)).toEqual({ left: 100, top: 100 });
    expect(keepInWindow(700, 500, 200, 300, 800, 600)).toEqual({ left: 596, top: 296 });
    // Larger than the window: its top-left corner stays on it.
    expect(keepInWindow(50, 50, 900, 700, 800, 600)).toEqual({ left: 4, top: 4 });
  });

  it("opens a flyout right of its entry, left of it near the right edge, up near the bottom", () => {
    const item = { left: 300, right: 500, top: 100 };
    expect(flyoutAt(item, 150, 100, 800, 600)).toEqual({ left: 500, top: 95 });
    expect(flyoutAt(item, 150, 100, 640, 600)).toEqual({ left: 150, top: 95 });
    expect(flyoutAt({ ...item, top: 550 }, 150, 100, 800, 600)).toEqual({ left: 500, top: 496 });
  });

  it("is drawn on the body, not in the (transformed) layer it was opened from, and moved onto the screen", () => {
    const size = vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(200);
    const height = vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(300);
    try {
      render(
        <div style={{ transform: "translateX(10px)" }} data-testid="layer">
          <Menu x={window.innerWidth - 10} y={window.innerHeight - 10} />
        </div>,
      );
      const menu = screen.getByRole("menu", { name: "Test menu" });
      expect(menu.parentElement).toBe(document.body);
      expect(screen.getByTestId("layer")).not.toContainElement(menu);
      expect(menu).toHaveStyle({ left: `${window.innerWidth - 204}px`, top: `${window.innerHeight - 304}px` });
    } finally {
      size.mockRestore();
      height.mockRestore();
    }
  });

  it("gives its entries the menuitem role", () => {
    render(<Menu />);
    expect(screen.getAllByRole("menuitem").map((b) => b.textContent)).toEqual(["One", "Two", "Three", "More ▸"]);
    expect(screen.getByRole("menuitem", { name: /More/ })).toHaveAttribute("aria-haspopup", "menu");
  });
});

describe("closing", () => {
  it("closes on Escape, a press outside, or leaving the window, not on a press in it or in another menu", () => {
    const onClose = vi.fn();
    render(<Menu onClose={onClose} />);
    fireEvent.mouseDown(screen.getByRole("menuitem", { name: "One" }));
    // A text field's Cut / Copy / Paste menu (shell/editMenu.ts) is a menu too.
    const other = document.createElement("div");
    other.className = "context-menu edit-menu";
    document.body.appendChild(other);
    fireEvent.mouseDown(other);
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.mouseDown(document.body);
    expect(onClose).toHaveBeenCalledTimes(1);
    key("Escape", document.body);
    expect(onClose).toHaveBeenCalledTimes(2);
    fireEvent.blur(window);
    expect(onClose).toHaveBeenCalledTimes(3);
  });

  describe("its panel hidden", () => {
    const real = globalThis.ResizeObserver;
    afterEach(() => {
      globalThis.ResizeObserver = real;
    });
    it("closes when the element it belongs to has no size (its tab put behind another)", () => {
      const observers: (() => void)[] = [];
      globalThis.ResizeObserver = class {
        constructor(private cb: () => void) {}
        observe() {
          observers.push(this.cb);
        }
        unobserve() {}
        disconnect() {}
      } as unknown as typeof ResizeObserver;
      const panel = document.createElement("div");
      document.body.appendChild(panel);
      let size = 100;
      vi.spyOn(panel, "clientWidth", "get").mockImplementation(() => size);
      vi.spyOn(panel, "clientHeight", "get").mockImplementation(() => size);
      const onClose = vi.fn();
      render(<Menu container={panel} onClose={onClose} />);
      act(() => observers.forEach((cb) => cb()));
      expect(onClose).not.toHaveBeenCalled();
      size = 0;
      act(() => observers.forEach((cb) => cb()));
      expect(onClose).toHaveBeenCalled();
    });
  });
});

describe("keys", () => {
  it("↓ / ↑ / Home / End go through the enabled entries, from wherever the focus is", () => {
    render(<Menu />);
    key("ArrowDown", document.body);
    expect(focused()).toBe("One");
    key("ArrowDown");
    expect(focused()).toBe("Three"); // Two is disabled
    key("ArrowDown");
    expect(focused()).toBe("More");
    key("ArrowDown");
    expect(focused()).toBe("One"); // around
    key("ArrowUp");
    expect(focused()).toBe("More");
    key("Home");
    expect(focused()).toBe("One");
    key("End");
    expect(focused()).toBe("More");
  });

  it("↑ from outside starts at the last entry; the page under it doesn't get the key", () => {
    const pageKeys = vi.fn();
    window.addEventListener("keydown", pageKeys);
    try {
      render(<Menu />);
      key("ArrowUp", document.body);
      expect(focused()).toBe("More");
      expect(pageKeys).not.toHaveBeenCalled();
    } finally {
      window.removeEventListener("keydown", pageKeys);
    }
  });

  it("puts the focus back where it was when it closes", () => {
    function Host() {
      const [open, setOpen] = useState(true);
      return open ? <Menu onClose={() => setOpen(false)} /> : null;
    }
    const field = document.createElement("input");
    document.body.appendChild(field);
    field.focus();
    render(<Host />);
    key("ArrowDown", field);
    expect(focused()).toBe("One");
    key("Escape");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(field);
  });
});

describe("SubMenu", () => {
  it("opens its flyout on hover and closes it on leaving", () => {
    render(<Menu />);
    const sub = screen.getByRole("menuitem", { name: /More/ }).parentElement!;
    fireEvent.mouseEnter(sub);
    expect(screen.getByRole("menuitem", { name: /More/ })).toHaveAttribute("aria-expanded", "true");
    expect(screen.getAllByRole("menu")).toHaveLength(2);
    expect(screen.getByRole("menuitem", { name: "Sub A" })).toBeInTheDocument();
    fireEvent.mouseLeave(sub);
    expect(screen.queryByRole("menuitem", { name: "Sub A" })).toBeNull();
  });

  it("→ opens it at its first entry, ↓ stays in it, ← and Escape close just it", () => {
    const onClose = vi.fn();
    render(<Menu onClose={onClose} />);
    key("ArrowUp", document.body); // into the menu, at its last entry
    expect(focused()).toBe("More");
    key("ArrowRight");
    expect(focused()).toBe("Sub A");
    key("ArrowDown");
    expect(focused()).toBe("Sub B");
    key("ArrowDown");
    expect(focused()).toBe("Sub A");
    key("ArrowLeft");
    expect(screen.queryByRole("menuitem", { name: "Sub A" })).toBeNull();
    expect(focused()).toBe("More");
    key("ArrowRight");
    key("Escape");
    expect(screen.queryByRole("menuitem", { name: "Sub A" })).toBeNull();
    expect(focused()).toBe("More");
    expect(onClose).not.toHaveBeenCalled();
    key("Escape");
    expect(onClose).toHaveBeenCalled();
  });

  it("Enter (a click without a pointer) opens it at its first entry", () => {
    render(<Menu />);
    fireEvent.click(screen.getByRole("menuitem", { name: /More/ }), { detail: 0 });
    expect(focused()).toBe("Sub A");
  });
});
