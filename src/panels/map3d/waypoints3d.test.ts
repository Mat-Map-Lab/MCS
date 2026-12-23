import { describe, expect, it, vi } from "vitest";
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

describe("WaypointMarks editable (a map in 3D editing the plan)", () => {
  it("a press on a marker goes to onDown, read-only lets it through; the selected are highlighted", () => {
    const box = document.createElement("div");
    const marks = new WaypointMarks(box);
    marks.set([
      { p: [0, 0, 0], label: "H", index: -1 },
      { p: [1, 1, 10], label: "1", index: 0 },
    ]);
    const els = [...box.children] as HTMLElement[];
    const down = (el: HTMLElement) => el.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    const onDown = vi.fn();
    down(els[1]);
    marks.setEditable(onDown);
    expect(els[1].classList.contains("editable")).toBe(true);
    down(els[1]);
    expect(onDown).toHaveBeenCalledTimes(1);
    expect(onDown.mock.calls[0][0]).toMatchObject({ label: "1", index: 0 });
    marks.setSelected(new Set([0]));
    expect(els.map((e) => e.classList.contains("selected"))).toEqual([false, true]);
    marks.setEditable(null);
    down(els[1]);
    expect(onDown).toHaveBeenCalledTimes(1);
    expect(els[1].classList.contains("editable")).toBe(false);
    marks.dispose();
  });
});

describe("WaypointMarks for rally points and ground stations", () => {
  it("takes their classes and color, and a ground station's tag stands on its point", () => {
    const box = document.createElement("div");
    const marks = new WaypointMarks(box);
    marks.set([
      { p: [0, 0, 0], label: "R1", index: 0, cls: "rally-marker" },
      { p: [0, 0, 0], label: "GCS 2", index: 7, cls: "gcs-plan-marker", color: "#ff0000", bottom: true },
    ]);
    const els = [...box.children] as HTMLElement[];
    expect(els[0].className).toBe("rally-marker");
    expect(els[1].style.borderColor).toBe("rgb(255, 0, 0)");
    marks.place(
      [
        [10, 20],
        [30, 40],
      ],
      null,
    );
    expect(els[0].style.transform).toContain("translate(-50%, -50%)");
    expect(els[1].style.transform).toContain("translate(-50%, -100%)");
    marks.dispose();
  });
});

describe("WaypointMarks while editing", () => {
  const setup = () => {
    const box = document.createElement("div");
    const marks = new WaypointMarks(box);
    marks.set([
      { p: [0, 0, 0], label: "H", index: -1 },
      { p: [0, 0, 0], label: "1", index: 0, uid: 7 },
      { p: [0, 0, 0], label: "2", index: 1, uid: 8 },
    ]);
    return { box, marks };
  };

  it("finds the markers seen inside an outline, not those off the view", () => {
    const { marks } = setup();
    expect(marks.inside(() => true)).toEqual([]); // not placed yet
    marks.place([[10, 10], [20, 20], null], null);
    expect(marks.inside(() => true).map((m) => m.uid)).toEqual([undefined, 7]);
    expect(marks.inside(([x]) => x < 15).map((m) => m.label)).toEqual(["H"]);
  });

  it("a hidden mark (a survey's waypoint) has no marker, but the box finds it, and the next marker keeps its own place", () => {
    const box = document.createElement("div");
    const marks = new WaypointMarks(box);
    marks.set([
      { p: [0, 0, 0], label: "1", index: 0, uid: 1 },
      { p: [0, 0, 0], label: "2", index: 1, uid: 2, hidden: true },
      { p: [0, 0, 0], label: "3", index: 2, uid: 3 },
    ]);
    const down = vi.fn();
    marks.setEditable(down);
    marks.setSelected(new Set([2]));
    marks.place(
      [
        [10, 10],
        [20, 20],
        [30, 30],
      ],
      2,
    );
    const els = [...box.children] as HTMLElement[];
    expect(els.map((e) => e.textContent)).toEqual(["1", "3"]);
    expect(els[1].style.transform).toContain("translate(30px, 30px)");
    expect(els.map((e) => [e.classList.contains("selected"), e.classList.contains("current")])).toEqual([
      [false, false],
      [true, true],
    ]);
    els[1].dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    expect(down.mock.calls[0][0].uid).toBe(3);
    expect(marks.inside(([x]) => x > 15).map((m) => m.uid)).toEqual([2, 3]);
  });

  it("a right-click opens the marker's menu only while editable", () => {
    const { box, marks } = setup();
    const menu = vi.fn();
    const click = () => {
      const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
      box.children[1].dispatchEvent(e);
      return e.defaultPrevented;
    };
    expect(click()).toBe(false);
    marks.setEditable(() => {}, menu);
    expect(click()).toBe(true);
    expect(menu).toHaveBeenCalledWith(expect.objectContaining({ uid: 7 }), expect.anything());
    marks.setEditable(null);
    click();
    expect(menu).toHaveBeenCalledTimes(1);
  });
});
