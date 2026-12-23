import { describe, expect, it } from "vitest";
import { MAX_DASH_PERIODS, type Point3, Scene3d, behindCamera, dashPattern, dashed, invert4, rayAtHeight } from "./scene3d";
import { project } from "./waypoints3d";

// Points: x east, y south, z up (height from sea level); the camera at x = y = 0, height 100.
describe("behindCamera", () => {
  const north = { yaw: 0, pitch: 0 };

  it("drops the newest points ahead of the camera", () => {
    const pts: [number, number, number][] = [
      [0, 30, 100],
      [0, 10, 100],
      [0, -2, 100],
    ];
    expect(behindCamera(pts, north, 100)).toEqual([
      [0, 30, 100],
      [0, 10, 100],
    ]);
  });

  it("keeps older points ahead once a newer one is behind (a loiter)", () => {
    const pts: [number, number, number][] = [
      [0, -50, 100],
      [20, 0, 100],
      [0, 5, 100],
    ];
    expect(behindCamera(pts, north, 100)).toEqual(pts);
  });

  it("measures heights from the camera, not from sea level", () => {
    // Pitched down 45°: a point level with the camera just behind it stays, one below ahead goes.
    const down = { yaw: 0, pitch: -45 };
    expect(behindCamera([[0, 1, 100]], down, 100)).toEqual([[0, 1, 100]]);
    expect(behindCamera([[0, 0, 90]], down, 100)).toEqual([]);
  });
});

/** A WebGL that counts what is uploaded and whether a line is drawn writing depth. */
function scene() {
  const uploads: number[] = [];
  const depthAtDraw: boolean[] = [];
  const colors: number[][] = [];
  let depth = true;
  const gl = new Proxy({} as Record<string, unknown>, {
    get: (_, name: string) => {
      if (name === "bufferData") return (_t: number, data: Float32Array) => uploads.push(data.length);
      if (name === "uniform4fv") return (_l: unknown, c: number[]) => colors.push(c);
      if (name === "depthMask") return (on: boolean) => (depth = on);
      if (name === "drawArrays") return () => depthAtDraw.push(depth);
      if (/^[A-Z_]+$/.test(name)) return 1;
      return () => ({});
    },
  }) as unknown as WebGL2RenderingContext;
  const map = {
    getTerrain: () => ({ exaggeration: 2 }),
    getZoom: () => 12,
    getCanvas: () => ({ clientWidth: 100, clientHeight: 100 }),
    queryTerrainElevation: () => 0,
  };
  const s = new Scene3d();
  s.onAdd(map as never, gl);
  const mainMatrix = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
  const draw = () => {
    uploads.length = depthAtDraw.length = colors.length = 0;
    s.render(gl, { defaultProjectionData: { mainMatrix } } as never);
    return { verts: uploads.reduce((a, b) => a + b, 0) / 8, depthAtDraw: [...depthAtDraw], colors: [...colors] };
  };
  return { s, draw };
}

describe("the lines", () => {
  const line = (n: number): Point3[][] => [Array.from({ length: n }, (_, i): Point3 => [-87.6 + i / 1e4, 41.86, 300])];

  it("are uploaded once, not every frame: again for another path, or once the scene is far away", () => {
    const { s, draw } = scene();
    s.place = [-87.6, 41.86, 180];
    s.missionPath = line(11);
    s.expectedPath = line(101);
    expect(draw().verts).toBe(110 * 6);
    expect(draw().verts).toBe(0);
    s.place = [-87.599, 41.861, 180]; // the vehicle or home a little farther on
    expect(draw().verts).toBe(0);
    s.expectedPath = line(51);
    expect(draw().verts).toBe(50 * 6);
    s.place = [-80, 41.86, 180];
    expect(draw().verts).toBe(60 * 6);
  });

  it("write no depth, so two on the same path don't fight for its pixels", () => {
    const { s, draw } = scene();
    s.place = [-87.6, 41.86, 180];
    s.missionPath = s.expectedPath = line(3);
    const { depthAtDraw } = draw();
    expect(depthAtDraw.length).toBe(6); // the mission's outline, the mission, the expected path: each in front of the terrain, then behind it
    expect(depthAtDraw).not.toContain(true);
  });

  it("finish both parts of a line before the next: a mission hidden by terrain isn't drawn over the expected path", () => {
    const { s, draw } = scene();
    s.place = [-87.6, 41.86, 180];
    s.missionPath = line(3);
    s.expectedPath = line(3);
    const { colors } = draw();
    const rgb = colors.map((c) => c.slice(0, 3).join());
    expect(rgb[0]).toBe(rgb[1]); // the mission, then its hidden part (fainter)
    expect(colors[1][3]).toBeLessThan(colors[0][3]);
    expect(rgb[2]).toBe(rgb[3]);
    expect(rgb[2]).not.toBe(rgb[0]);
  });
});

describe("the vehicle's heading and target-bearing lines", () => {
  it("are drawn while switched on, and never in the cockpit", () => {
    const { s, draw } = scene();
    s.pose = { lon: -87.6, lat: 41.86, alt: 300, roll: 0, pitch: 0, yaw: 90 };
    const reds = () => draw().colors.filter((c) => c[0] === 1 && c[1] === 0x20 / 255).length;
    const oranges = () => draw().colors.filter((c) => c[0] === 1 && c[1] === 0x9a / 255).length;
    expect([reds(), oranges()]).toEqual([0, 0]);
    s.navHeading = true;
    s.navTarget = 0;
    expect([reds(), oranges()]).toEqual([2, 2]); // before the terrain, then behind it
    s.showVehicle = false;
    expect([reds(), oranges()]).toEqual([0, 0]);
  });
});

// Dragging a waypoint in 3D: the line of sight through the pointer, where it is at the waypoint's height.
describe("rayAtHeight", () => {
  // A camera at height 10 looking straight down (perspective: 90° field of view, near 1, far 100).
  const m = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, -101 / 99, -1, 0, 0, 810 / 99, 10];

  it("finds the point under the pointer at a height, and projects back to the pointer", () => {
    const inv = invert4(m)!;
    expect(rayAtHeight(inv, 0, 0, 0)).toEqual([expect.closeTo(0, 9), expect.closeTo(0, 9)]);
    const [x0, y0] = rayAtHeight(inv, 0.5, 0, 0)!;
    expect(x0).toBeCloseTo(5, 6);
    expect(y0).toBeCloseTo(0, 6);
    // Higher up, nearer the camera: the same pointer is over a point nearer the middle.
    expect(rayAtHeight(inv, 0.5, 0, 2)![0]).toBeCloseTo(4, 6);
    const back = project(m, [4, 0, 2], 200, 100)!;
    expect(back[0]).toBeCloseTo(150, 6);
    expect(back[1]).toBeCloseTo(50, 6);
  });

  it("none behind the camera, and no inverse for a flat matrix", () => {
    expect(rayAtHeight(invert4(m)!, 0, 0, 20)).toBeNull();
    expect(invert4(new Array(16).fill(0))).toBeNull();
  });
});

describe("dashed", () => {
  // Along the equator: 1e-3° of longitude is 111.32 m.
  const east = (m: number): Point3 => [m / 111_320, 0, 100];

  it("cuts a line into dashes and gaps of the same length", () => {
    const d = dashed([[east(0), east(100)]], 20);
    expect(d.length).toBe(3); // 0–20, 40–60, 80–100
    expect(d.map((l) => l.map((p) => Math.round(p[0] * 111_320)))).toEqual([
      [0, 20],
      [40, 60],
      [80, 100],
    ]);
  });

  it("carries a dash on across the line's points", () => {
    const d = dashed([[east(0), east(15), east(30), east(100)]], 20);
    expect(d[0].map((p) => Math.round(p[0] * 111_320))).toEqual([0, 15, 20]);
    expect(d[1].map((p) => Math.round(p[0] * 111_320))).toEqual([40, 60]);
  });

  it("keeps the altitude along the dash", () => {
    const d = dashed([[east(0), [100 / 111_320, 0, 200]]], 20);
    expect(d[0][1][2]).toBeGreaterThan(100);
  });
});

describe("dashPattern", () => {
  const east = (m: number): Point3 => [m / 111_320, 0, 100];
  const meters = (l: Point3[]) => l.map((p) => Math.round(p[0] * 111_320));

  it("cuts a line into each part of the pattern in turn", () => {
    const [a, b, gap] = dashPattern([[east(0), east(80)]], [30, 30, 20]);
    expect(a.map(meters)).toEqual([[0, 30]]);
    expect(b.map(meters)).toEqual([[30, 60]]);
    expect(gap.map(meters)).toEqual([[60, 80]]);
  });

  // A home left about 3,000 km away (Pennsylvania) from a first waypoint in Arizona, drawn zoomed in
  // on the field: dashes of 0.35 m would be millions of pieces, past what an array holds.
  it("stretches the pattern on a leg thousands of km long", () => {
    const leg: Point3[] = [
      [-76.6776, 39.8785, 300],
      [-111.5888, 33.4431, 600],
    ];
    const [a, b] = dashPattern([leg], [0.35, 0.35]);
    expect(a.length + b.length).toBeLessThanOrEqual(2 * MAX_DASH_PERIODS + 2);
    expect(a.length).toBeGreaterThan(MAX_DASH_PERIODS / 2);
    // The whole leg is still covered, from end to end.
    expect(a[0][0]).toEqual(leg[0]);
    const ends = [...a, ...b].map((l) => l.at(-1)!);
    expect(ends.some((p) => Math.abs(p[0] - leg[1][0]) < 1e-9 && Math.abs(p[1] - leg[1][1]) < 1e-9)).toBe(true);
  });

  it("gives the lines whole for a pattern of no length", () => {
    const [a] = dashPattern([[east(0), east(80)]], [0, 0]);
    expect(a.map(meters)).toEqual([[0, 80]]);
  });
});
