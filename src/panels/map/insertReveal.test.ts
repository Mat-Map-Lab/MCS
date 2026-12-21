// The ⊕ insert markers: on the map only near the mouse (or all of them for touch), placed from the
// map's projection, never from the DOM.
import type { LngLat, Map as MlMap } from "maplibre-gl";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ATTACH_PX, REVEAL_PX, type RevealMarker, revealNearMouse } from "./insertReveal";

/** A map whose projection is 1 px per degree (x = lng, y = lat), its container at the page's origin. */
function fakeMap() {
  const container = document.createElement("div");
  document.body.append(container);
  const canvas = document.createElement("div");
  container.append(canvas);
  const handlers = new Map<string, () => void>();
  const map = {
    getContainer: () => container,
    project: ([lng, lat]: [number, number]) => ({ x: lng, y: lat }),
    on: (ev: string, f: () => void) => handlers.set(ev, f),
    off: (ev: string) => handlers.delete(ev),
  };
  return { map: map as unknown as MlMap, container, canvas, move: () => handlers.get("move")?.() };
}

/** A marker that puts its element in `canvas` when added to the map, as MapLibre's does. */
function fakeMarker(canvas: HTMLElement, lng: number, lat: number): RevealMarker & { added: number } {
  const el = document.createElement("div");
  el.className = "wp-insert";
  const m = {
    added: 0,
    getElement: () => el,
    getLngLat: () => ({ lng, lat }) as LngLat,
    addTo: () => {
      m.added++;
      canvas.append(el);
      return m;
    },
    remove: () => {
      el.remove();
      return m;
    },
  };
  return m;
}

const mouse = (container: HTMLElement, x: number, y: number, pointerType = "mouse") => {
  const e = new MouseEvent("pointermove", { clientX: x, clientY: y, bubbles: true });
  Object.defineProperty(e, "pointerType", { value: pointerType });
  container.dispatchEvent(e);
};

describe("revealNearMouse", () => {
  let frames: FrameRequestCallback[] = [];
  const flush = () => {
    // A frame may ask for the next one (a ⊕ just put on the map shows the frame after).
    for (let i = 0; i < 3 && frames.length; i++) {
      const f = frames;
      frames = [];
      f.forEach((cb) => cb(0));
    }
  };
  beforeEach(() => {
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    document.body.innerHTML = "";
    frames = [];
  });

  it("puts on the map only the ⊕s near the mouse, shows the nearest, and takes them off again", () => {
    const { map, container, canvas } = fakeMap();
    const near = fakeMarker(canvas, 100, 100);
    const close = fakeMarker(canvas, 100 + REVEAL_PX + 10, 100); // on the map, still invisible
    const far = fakeMarker(canvas, 100 + ATTACH_PX + 50, 100);
    const r = revealNearMouse(map, () => [near, close, far]);
    flush();
    for (const m of [near, close, far]) expect(m.getElement().isConnected).toBe(false);

    mouse(container, 100, 100);
    flush();
    expect(near.getElement().isConnected).toBe(true);
    expect(near.getElement().classList.contains("near")).toBe(true);
    expect(close.getElement().isConnected).toBe(true);
    expect(close.getElement().classList.contains("near")).toBe(false);
    expect(far.getElement().isConnected).toBe(false);

    container.dispatchEvent(Object.assign(new MouseEvent("pointerleave"), { pointerType: "mouse" }));
    flush();
    for (const m of [near, close, far]) expect(m.getElement().isConnected).toBe(false);
    r.stop();
  });

  it("never measures a ⊕ in the DOM (that lays the page out again on every frame of a pan)", () => {
    const { map, container, canvas, move } = fakeMap();
    const ms = [fakeMarker(canvas, 10, 10), fakeMarker(canvas, 30, 10)];
    for (const m of ms)
      m.getElement().getBoundingClientRect = () => {
        throw new Error("measured a ⊕");
      };
    revealNearMouse(map, () => ms);
    mouse(container, 20, 10);
    flush();
    move();
    flush();
    expect(ms.every((m) => m.getElement().classList.contains("near"))).toBe(true);
  });

  it("finds a ⊕ a world away (a marker off the map isn't wrapped next to the view)", () => {
    const { map, container, canvas } = fakeMap();
    const m = fakeMarker(canvas, 50 - 360, 50);
    revealNearMouse(map, () => [m]);
    mouse(container, 50, 50);
    flush();
    expect(m.getElement().classList.contains("near")).toBe(true);
  });

  it("keeps hidden (short leg) and inactive ⊕s off the map, and puts back one made usable on refresh", () => {
    const { map, container, canvas } = fakeMap();
    const hidden = fakeMarker(canvas, 10, 10);
    hidden.getElement().style.display = "none";
    const inactive = fakeMarker(canvas, 12, 10);
    inactive.getElement().classList.add("inactive");
    const r = revealNearMouse(map, () => [hidden, inactive]);
    mouse(container, 10, 10);
    flush();
    expect(hidden.getElement().isConnected).toBe(false);
    expect(inactive.getElement().isConnected).toBe(false);
    inactive.getElement().classList.remove("inactive");
    r.refresh();
    flush();
    expect(inactive.getElement().isConnected).toBe(true);
  });

  it("puts every ⊕ on the map for touch or pen, new ones too", () => {
    const { map, container, canvas } = fakeMap();
    const ms = [fakeMarker(canvas, 10, 10), fakeMarker(canvas, 900, 900)];
    const r = revealNearMouse(map, () => ms);
    mouse(container, 10, 10, "touch");
    flush();
    expect(container.classList.contains("inserts-all")).toBe(true);
    expect(ms.every((m) => m.getElement().isConnected)).toBe(true);
    ms.push(fakeMarker(canvas, 500, 500));
    r.refresh();
    flush();
    expect(ms[2].getElement().isConnected).toBe(true);
    // A mouse again: only those near it.
    mouse(container, 10, 10);
    flush();
    expect(ms.map((m) => m.getElement().isConnected)).toEqual([true, false, false]);
  });

  it("keeps the ⊕ being dragged on the map until the button is let go (removing it ends the drag)", () => {
    const { map, container, canvas } = fakeMap();
    const m = fakeMarker(canvas, 10, 10);
    const r = revealNearMouse(map, () => [m]);
    mouse(container, 10, 10);
    flush();
    const down = new MouseEvent("pointerdown", { clientX: 10, clientY: 10, bubbles: true });
    Object.defineProperty(down, "pointerType", { value: "mouse" });
    m.getElement().dispatchEvent(down);
    mouse(container, 10 + ATTACH_PX + 100, 10);
    container.dispatchEvent(Object.assign(new MouseEvent("pointerleave"), { pointerType: "mouse" }));
    flush();
    expect(m.getElement().isConnected).toBe(true);

    window.dispatchEvent(new MouseEvent("pointerup"));
    flush();
    expect(m.getElement().isConnected).toBe(false);
    r.stop();
  });

  it("adds a ⊕ once, however many frames it stays near", () => {
    const { map, container, canvas, move } = fakeMap();
    const m = fakeMarker(canvas, 10, 10);
    revealNearMouse(map, () => [m]);
    mouse(container, 10, 10);
    flush();
    move();
    flush();
    mouse(container, 12, 10);
    flush();
    expect(m.added).toBe(1);
  });
});
