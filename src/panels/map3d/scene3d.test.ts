import { describe, expect, it } from "vitest";
import { type Point3, Scene3d, behindCamera } from "./scene3d";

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
    expect(depthAtDraw.length).toBe(4); // each in front of the terrain, then behind it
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
