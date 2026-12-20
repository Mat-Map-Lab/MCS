// The ground check's (CFIT) marks on the 3D Flight Map: which marks get a place, how high, the
// hover text, red on top, and a badge at a waypoint.
import { describe, expect, it } from "vitest";
import type { GroundMark } from "../../mission/groundCheck";
import { GroundMarks3d, groundPoints } from "./groundMarks3d";

const items = [
  { x: 40, y: -87 },
  { x: 40.01, y: -87 },
];
const row = (i: number) => String(i + 1);

describe("groundPoints", () => {
  it("places yellow marks on the path, red ones on the ground, red last; leaves out marks with no place", () => {
    const marks = new Map<number, GroundMark[]>([
      [
        1,
        [
          { level: "danger", kind: "leg", text: "goes into it", lat: 40.004, lon: -87, above: 0 },
          { level: "warn", kind: "leg", text: "no terrain data" },
        ],
      ],
      [0, [{ level: "warn", kind: "loiter", text: "comes within 20 m", lat: 40.002, lon: -87, above: 20 }]],
    ]);
    const pts = groundPoints(marks, items, row);
    expect(pts.map((p) => [p.level, p.above, p.title])).toEqual([
      ["warn", 20, "Item 1: comes within 20 m"],
      ["danger", 0, "Item 2: goes into it"],
    ]);
    expect(pts.every((p) => !p.badge)).toBe(true);
  });

  it("is a badge at a waypoint (the leg's lowest point at its end)", () => {
    const marks = new Map<number, GroundMark[]>([[1, [{ level: "warn", kind: "leg", text: "low", lat: 40.01, lon: -87.0001, above: 5 }]]]);
    expect(groundPoints(marks, items, row)[0].badge).toBe(true);
  });
});

describe("GroundMarks3d", () => {
  it("draws a ! per point with its hover text, moves it on screen, hides it behind the camera", () => {
    const box = document.createElement("div");
    const g = new GroundMarks3d(box);
    g.set([
      { lon: -87, lat: 40, above: 3, level: "warn", title: "Item 1: low", badge: false },
      { lon: -87, lat: 40.01, above: 0, level: "danger", title: "Item 2: into it", badge: true },
    ]);
    const els = [...box.children] as HTMLElement[];
    expect(els.map((e) => [e.className, e.textContent, e.title])).toEqual([
      ["ground-mark ground-mark-3d warn", "!", "Item 1: low"],
      ["ground-mark ground-mark-3d danger", "!", "Item 2: into it"],
    ]);
    g.place([[100, 50], null]);
    expect(els[0].style.display).toBe("");
    expect(els[0].style.transform).toContain("translate(100px, 50px)");
    expect(els[1].style.display).toBe("none");
    g.place([null, [100, 50]]);
    // The badge sits on the waypoint marker's corner.
    expect(els[1].style.transform).toContain("translate(113px, 37px)");
    g.set([]);
    expect(box.children.length).toBe(0);
  });
});
