import { describe, expect, it } from "vitest";
import { markMapReady, type ReadyEvents } from "./readyMarker";

function fakeMap() {
  const handlers: Record<string, (() => void)[]> = {};
  const map: ReadyEvents = { on: (type, fn) => (handlers[type] ??= []).push(fn) };
  return { map, fire: (type: string) => handlers[type]?.forEach((fn) => fn()) };
}

describe("map readiness marker", () => {
  it("is set when the map is idle and removed while it loads again", () => {
    const { map, fire } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    expect(el.hasAttribute("data-ready")).toBe(false);
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("true");
    fire("dataloading");
    expect(el.hasAttribute("data-ready")).toBe(false);
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("true");
  });

  it("says error when a source failed before the map went idle, until the next clean load", () => {
    const { map, fire } = fakeMap();
    const el = document.createElement("div");
    markMapReady(map, el);
    fire("dataloading");
    fire("error");
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("error");
    fire("dataloading");
    fire("idle");
    expect(el.getAttribute("data-ready")).toBe("true");
  });
});
