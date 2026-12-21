// No map menu after a right-drag (it turned the map); a right-click still opens one.
import { describe, expect, it } from "vitest";
import { rightDragGuard } from "./rightDrag";

const press = (el: HTMLElement, x: number, y: number) => el.dispatchEvent(new MouseEvent("mousedown", { button: 2, clientX: x, clientY: y, bubbles: true }));
const menu = (x: number, y: number) => new MouseEvent("contextmenu", { button: 2, clientX: x, clientY: y });

describe("rightDragGuard", () => {
  it("a right-drag is not a right-click; a click, a small wobble and the menu key are", () => {
    const el = document.createElement("div");
    const g = rightDragGuard(el);
    press(el, 100, 100);
    expect(g.dragged(menu(160, 130))).toBe(true);
    press(el, 100, 100);
    expect(g.dragged(menu(102, 101))).toBe(false);
    expect(g.dragged(menu(500, 500))).toBe(false); // no press: the keyboard's menu key
    g.dispose();
    press(el, 100, 100);
    expect(g.dragged(menu(160, 130))).toBe(false);
  });
});
