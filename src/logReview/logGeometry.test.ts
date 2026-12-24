// The Log Map's right-click: each pass of the tracks near the point, to pick one where a track
// loops (a loiter circle passes the same spot every lap).
import { describe, expect, it } from "vitest";
import { passesNear, poseAt } from "./logGeometry";
import { messageDots } from "./messageDots";
import { bookmarkMarks } from "./bookmarkMarks";
import type { ReviewSummary } from "../core/types";
import type { ThemeVar } from "../core/theme";

/** A circle of radius 100 px round (0, 0), one point a second, `laps` times (60 s a lap). */
const circle = (laps: number) => {
  const time = Array.from({ length: laps * 60 }, (_, i) => i);
  return { time, x: time.map((t) => 100 * Math.cos((t / 60) * 2 * Math.PI)), y: time.map((t) => 100 * Math.sin((t / 60) * 2 * Math.PI)) };
};

describe("passesNear", () => {
  it("one moment where the track passes once", () => {
    expect(passesNear([circle(1)], { x: 0, y: 100 }, 12)).toEqual([15]);
  });

  it("each lap of a loiter circle, in time order", () => {
    expect(passesNear([circle(3)], { x: 0, y: 100 }, 12)).toEqual([15, 75, 135]);
  });

  it("the EKF and the GPS flying the same pass are one moment", () => {
    const ekf = circle(2);
    const gps = { ...ekf, time: ekf.time.map((t) => t + 0.4) };
    expect(passesNear([ekf, gps], { x: 0, y: 100 }, 12)).toEqual([15, 75]);
  });

  it("none away from the track", () => {
    expect(passesNear([circle(2)], { x: 0, y: 0 }, 12)).toEqual([]);
  });
});

describe("poseAt", () => {
  /** Flying north 10 m/s, climbing 1 m/s, from 100 m, a point a second. */
  const north = {
    name: "POS",
    label: "EKF position",
    time: [0, 1, 2, 3],
    lat: [0, 1, 2, 3].map((i) => (i * 10) / 111_320),
    lon: [0, 0, 0, 0],
    alt: [100, 101, 102, 103],
  };

  it("between two points: where it was, heading and climb along the track", () => {
    const p = poseAt(north, 1.5)!;
    expect(p.lat).toBeCloseTo(15 / 111_320, 9);
    expect(p.alt).toBeCloseTo(101.5);
    expect(p.yaw).toBeCloseTo(0);
    expect(p.pitch).toBeCloseTo((Math.atan2(1, 10) * 180) / Math.PI);
    expect(p.roll).toBe(0);
  });

  it("before the first point and after the last: there", () => {
    expect(poseAt(north, -5)!.alt).toBe(100);
    expect(poseAt(north, 99)!.alt).toBe(103);
  });

  it("flying east: heading 90", () => {
    const east = { ...north, lat: [0, 0, 0, 0], lon: north.lat };
    expect(poseAt(east, 1)!.yaw).toBeCloseTo(90);
  });

  it("no track: null", () => {
    expect(poseAt(null, 0)).toBeNull();
    expect(poseAt({ ...north, time: [], lat: [], lon: [], alt: [] }, 0)).toBeNull();
  });
});

describe("messageDots", () => {
  const path = { name: "POS", label: "EKF position", time: [10, 20], lat: [1, 2], lon: [3, 4], alt: [100, 200] };
  const summary = {
    paths: [path],
    texts: [
      { time: 5, text: "before any position", severity: 6 },
      { time: 15, text: "PreArm: GPS", severity: 4 },
      { time: 18, text: "Mission: 1 WP", severity: 6 },
      { time: 20, text: "Crash", severity: 2 },
    ],
  } as unknown as ReviewSummary;
  const colors = { danger: "#f00", warn: "#ff0", "text-muted": "#888" } as unknown as Record<ThemeVar, string>;

  it("each message of a level shown, where the vehicle was then (at its altitude), in its level's color", () => {
    const dots = messageDots(summary, { error: true, warn: true, info: false }, colors);
    expect(dots.map((d) => [d.text, d.level, d.color, d.severity])).toEqual([
      ["PreArm: GPS", "warn", "#ff0", "WARN"],
      ["Crash", "error", "#f00", "CRIT"],
    ]);
    expect(dots[0].alt).toBeCloseTo(150);
    expect(dots[0].lat).toBeCloseTo(1.5);
  });

  it("none before the vehicle's first position", () => {
    expect(messageDots(summary, { error: true, warn: true, info: true }, colors).map((d) => d.time)).toEqual([15, 18, 20]);
  });
});

describe("bookmarkMarks", () => {
  const path = { name: "POS", label: "EKF position", time: [10, 20], lat: [1, 2], lon: [3, 4], alt: [100, 200] };
  const summary = { paths: [path], texts: [] } as unknown as ReviewSummary;

  it("each bookmark where the vehicle was then, at its altitude, numbered as it is; none before the first position", () => {
    const marks = bookmarkMarks(summary, [
      { n: 2, time: 5 },
      { n: 1, time: 15 },
    ]);
    expect(marks.map((m) => [m.n, m.time])).toEqual([[1, 15]]);
    expect(marks[0].lat).toBeCloseTo(1.5);
    expect(marks[0].alt).toBeCloseTo(150);
  });

  it("no positions: none", () => {
    expect(bookmarkMarks({ paths: [] } as unknown as ReviewSummary, [{ n: 1, time: 15 }])).toEqual([]);
  });
});

describe("mainPath", () => {
  it("is the EKF's in a PX4 log with several estimates, not the GPS's", async () => {
    const { mainPath } = await import("./logGeometry");
    const paths = ["sensor_gps", "vehicle_global_position[0]"].map((name) => ({ name, label: name, time: [], lat: [], lon: [], alt: [] }));
    expect(mainPath({ paths } as unknown as Parameters<typeof mainPath>[0])?.name).toBe("vehicle_global_position[0]");
  });
});
