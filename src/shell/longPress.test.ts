// Long-press opens the right-click menu on touch screens (web planner): a finger held still sends
// one contextmenu to what it pressed, a moving finger or a mouse sends none, the browser's own
// long-press menu isn't doubled, and lifting the finger doesn't also click.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LONG_PRESS_MS, installLongPress } from "./longPress";

// jsdom has no PointerEvent: a MouseEvent with the pointer fields is enough for the listeners.
function pointer(type: string, target: Element, init: { x?: number; y?: number; pointerType?: string; id?: number; primary?: boolean } = {}) {
  const e = new MouseEvent(type, { bubbles: true, cancelable: true, clientX: init.x ?? 100, clientY: init.y ?? 100 });
  Object.assign(e, { pointerType: init.pointerType ?? "touch", pointerId: init.id ?? 1, isPrimary: init.primary ?? true });
  target.dispatchEvent(e);
}

describe("long press", () => {
  let el: HTMLDivElement;
  let menus: MouseEvent[];
  let clicks: number;
  let uninstall: () => void;

  beforeEach(() => {
    vi.useFakeTimers();
    el = document.createElement("div");
    document.body.append(el);
    menus = [];
    clicks = 0;
    el.addEventListener("contextmenu", (e) => menus.push(e));
    el.addEventListener("click", () => clicks++);
    uninstall = installLongPress(document);
  });
  afterEach(() => {
    uninstall();
    el.remove();
    vi.useRealTimers();
  });

  it("a finger held still opens the menu where it pressed", () => {
    pointer("pointerdown", el, { x: 40, y: 60 });
    vi.advanceTimersByTime(LONG_PRESS_MS - 1);
    expect(menus).toHaveLength(0);
    vi.advanceTimersByTime(1);
    expect(menus).toHaveLength(1);
    expect([menus[0].clientX, menus[0].clientY]).toEqual([40, 60]);
  });

  it("a short tap, a moving finger or a mouse opens nothing", () => {
    pointer("pointerdown", el);
    pointer("pointerup", el);
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    pointer("pointerdown", el);
    pointer("pointermove", el, { x: 130 });
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    pointer("pointerdown", el, { pointerType: "mouse" });
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    expect(menus).toHaveLength(0);
  });

  it("a second finger landing (pinch) cancels the press", () => {
    pointer("pointerdown", el);
    vi.advanceTimersByTime(LONG_PRESS_MS / 2);
    pointer("pointerdown", el, { id: 2, primary: false });
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    expect(menus).toHaveLength(0);
  });

  it("lifting the finger after the menu opened doesn't click; the next tap does", () => {
    pointer("pointerdown", el);
    vi.advanceTimersByTime(LONG_PRESS_MS);
    pointer("pointerup", el);
    el.click();
    expect(clicks).toBe(0);
    pointer("pointerdown", el);
    pointer("pointerup", el);
    el.click();
    expect(clicks).toBe(1);
  });

  it("a hold-to-confirm button is held, not long-pressed: its release click goes through", () => {
    const hold = document.createElement("button");
    hold.className = "confirm-holdable";
    el.append(hold);
    pointer("pointerdown", hold);
    vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    pointer("pointerup", hold);
    hold.click();
    expect(menus).toHaveLength(0);
    expect(clicks).toBe(1);
  });

  it("a press that ends with no click doesn't swallow a later keyboard click", () => {
    pointer("pointerdown", el);
    vi.advanceTimersByTime(LONG_PRESS_MS);
    pointer("pointercancel", el);
    vi.advanceTimersByTime(1000);
    el.click(); // Enter on a button
    expect(clicks).toBe(1);
  });

  it("the last press's guard doesn't end during the next press: its lift is still dropped", () => {
    pointer("pointerdown", el);
    vi.advanceTimersByTime(LONG_PRESS_MS);
    pointer("pointerup", el);
    el.click(); // the first lift
    pointer("pointerdown", el); // soon after: held until its own menu opens
    vi.advanceTimersByTime(LONG_PRESS_MS);
    vi.advanceTimersByTime(400); // past the first press's guard
    pointer("pointerup", el);
    el.click();
    expect(menus).toHaveLength(2);
    expect(clicks).toBe(0);
  });
});
