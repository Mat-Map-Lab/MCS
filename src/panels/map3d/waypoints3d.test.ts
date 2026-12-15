import { describe, expect, it } from "vitest";
import { WaypointMarks, project } from "./waypoints3d";

describe("project", () => {
  // Scales x and y by 2 and keeps w = 1 (column-major).
  const flat = [2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];

  it("maps clip space to CSS pixels, y down", () => {
    expect(project(flat, [0, 0, 0], 200, 100)).toEqual([100, 50]);
    expect(project(flat, [0.5, 0.5, 0], 200, 100)).toEqual([200, 0]);
    expect(project(flat, [-0.5, -0.5, 0], 200, 100)).toEqual([0, 100]);
  });

  it("hides a point behind the camera", () => {
    // w = -z: a point at z = 1 is behind.
    const persp = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, -1, 0, 0, 0, 0];
    expect(project(persp, [0, 0, 1], 200, 100)).toBeNull();
    expect(project(persp, [0, 0, -1], 200, 100)).toEqual([100, 50]);
  });
});

describe("WaypointMarks", () => {
  it("labels, places, hides and marks the current item", () => {
    const box = document.createElement("div");
    const marks = new WaypointMarks(box);
    marks.set([
      { p: [0, 0, 0], label: "H", index: -1 },
      { p: [0, 0, 0], label: "2", index: 1 },
      { p: [0, 0, 0], label: "4", index: 3 },
    ]);
    const els = [...box.children] as HTMLElement[];
    expect(els.map((e) => e.textContent)).toEqual(["H", "2", "4"]);
    expect(els[0].classList.contains("home")).toBe(true);

    marks.place([[10, 20], null, [5, 5]], 3);
    expect(els[0].style.display).toBe("");
    expect(els[0].style.transform).toMatch(/translate\(10(\.0)?px, 20(\.0)?px\)/);
    expect(els[1].style.display).toBe("none");
    expect(els.map((e) => e.classList.contains("current"))).toEqual([false, false, true]);

    marks.place([[10, 20], null, [5, 5]], -1);
    expect(els[0].classList.contains("current")).toBe(false);

    marks.set([{ p: [0, 0, 0], label: "1", index: 0 }]);
    expect(box.children.length).toBe(1);
    marks.dispose();
    expect(box.children.length).toBe(0);
  });
});
