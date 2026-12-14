// The 3D Flight Map's own drawing (a MapLibre custom layer): the vehicle, its trail and the
// mission path at their altitudes, which a map's lines can't do (they lie on the ground).
// Altitudes are multiplied by the terrain's exaggeration, as the terrain is, so the vehicle stays
// where it is relative to the hills. Coordinates are sent relative to the vehicle (float32 holds
// world Mercator coordinates only to a few meters: the vehicle would shake up close).
import { type CustomLayerInterface, type CustomRenderMethodInput, type Map as MlMap, MercatorCoordinate } from "maplibre-gl";
import type { Pose } from "./motion";

/** lon, lat, m AMSL */
export type Point3 = [number, number, number];

const VS = `#version 300 es
uniform mat4 u_m;
in vec3 a_pos;
void main() { gl_Position = u_m * vec4(a_pos, 1.0); }`;
const FS = `#version 300 es
precision mediump float;
uniform vec4 u_color;
out vec4 o;
void main() { o = u_color; }`;

/** Map data colors (not UI chrome): the same in every theme. */
const VEHICLE = [1.0, 0.85, 0.1, 1];
const TRAIL = [0.85, 0.2, 0.75, 0.9];
const MISSION = [1.0, 1.0, 1.0, 0.9];
const DROP = [1.0, 0.85, 0.1, 0.6];
/** Ribbon widths and the vehicle's size, in screen pixels at the vehicle. */
const RIBBON_PX = 3;
const VEHICLE_PX = 28;

export class Scene3d implements CustomLayerInterface {
  readonly id = "scene3d";
  readonly type = "custom" as const;
  readonly renderingMode = "3d" as const;
  pose: Pose | null = null;
  trail: Point3[] = [];
  mission: Point3[] = [];
  private map: MlMap | null = null;
  private gl: WebGL2RenderingContext | null = null;
  private prog: WebGLProgram | null = null;
  private buf: WebGLBuffer | null = null;

  onAdd(map: MlMap, gl: WebGLRenderingContext | WebGL2RenderingContext) {
    this.map = map;
    const g = gl as WebGL2RenderingContext;
    this.gl = g;
    const sh = (type: number, src: string) => {
      const s = g.createShader(type)!;
      g.shaderSource(s, src);
      g.compileShader(s);
      return s;
    };
    const p = g.createProgram()!;
    g.attachShader(p, sh(g.VERTEX_SHADER, VS));
    g.attachShader(p, sh(g.FRAGMENT_SHADER, FS));
    g.linkProgram(p);
    this.prog = p;
    this.buf = g.createBuffer();
  }

  onRemove() {
    if (this.gl) {
      this.gl.deleteProgram(this.prog);
      this.gl.deleteBuffer(this.buf);
    }
    this.gl = this.map = null;
  }

  render(gl: WebGLRenderingContext | WebGL2RenderingContext, args: CustomRenderMethodInput) {
    const g = gl as WebGL2RenderingContext;
    const map = this.map;
    const origin = this.pose ?? (this.mission[0] ? { lon: this.mission[0][0], lat: this.mission[0][1], alt: this.mission[0][2] } : null);
    if (!map || !this.prog || !origin) return;
    const ex = map.getTerrain()?.exaggeration ?? 1;
    const o = MercatorCoordinate.fromLngLat([origin.lon, origin.lat], 0);
    const unit = o.meterInMercatorCoordinateUnits();
    // Mercator → relative to the origin; z (altitude) in Mercator units too.
    const rel = (lon: number, lat: number, alt: number): [number, number, number] => {
      const c = MercatorCoordinate.fromLngLat([lon, lat], 0);
      return [c.x - o.x, c.y - o.y, alt * ex * unit];
    };
    // Meters per screen pixel at the map's center (the vehicle in chase view).
    const mpp = (156543.03 * Math.cos((origin.lat * Math.PI) / 180)) / 2 ** map.getZoom();

    // Mercator (0..1) coordinates → clip space.
    const m = args.defaultProjectionData.mainMatrix as ArrayLike<number>;
    const mo = new Float32Array(16);
    for (let i = 0; i < 12; i++) mo[i] = m[i];
    for (let r = 0; r < 4; r++) mo[12 + r] = m[r] * o.x + m[4 + r] * o.y + m[12 + r];

    g.useProgram(this.prog);
    g.uniformMatrix4fv(g.getUniformLocation(this.prog, "u_m"), false, mo);
    g.bindBuffer(g.ARRAY_BUFFER, this.buf);
    const loc = g.getAttribLocation(this.prog, "a_pos");
    g.enableVertexAttribArray(loc);
    g.vertexAttribPointer(loc, 3, g.FLOAT, false, 0, 0);
    g.enable(g.DEPTH_TEST);
    g.depthFunc(g.LEQUAL);
    g.enable(g.BLEND);
    g.blendFunc(g.SRC_ALPHA, g.ONE_MINUS_SRC_ALPHA);
    const draw = (verts: number[], color: number[], mode: number) => {
      if (verts.length < 6) return;
      g.bufferData(g.ARRAY_BUFFER, new Float32Array(verts), g.DYNAMIC_DRAW);
      g.uniform4fv(g.getUniformLocation(this.prog!, "u_color"), color);
      g.drawArrays(mode, 0, verts.length / 3);
    };
    const halfW = (RIBBON_PX / 2) * mpp * unit;
    draw(ribbon(this.mission.map((p) => rel(...p)), halfW), MISSION, g.TRIANGLES);
    draw(ribbon(this.trail.map((p) => rel(...p)), halfW), TRAIL, g.TRIANGLES);
    if (this.pose) {
      const v = this.pose;
      const ground = map.queryTerrainElevation([v.lon, v.lat]);
      if (ground !== null) draw([0, 0, v.alt * ex * unit, 0, 0, ground * unit], DROP, g.LINES);
      g.disable(g.DEPTH_TEST); // always seen, as the 2D map's icon
      draw(vehicleShape(v, VEHICLE_PX * mpp, ex, unit), VEHICLE, g.TRIANGLES);
    }
    g.disable(g.BLEND);
  }
}

/** Flat ribbons (triangles) along a line: half width `w`, Mercator units. */
function ribbon(pts: [number, number, number][], w: number): number[] {
  const out: number[] = [];
  for (let i = 0; i + 1 < pts.length; i++) {
    const [a, b] = [pts[i], pts[i + 1]];
    const dx = b[0] - a[0], dy = b[1] - a[1];
    const len = Math.hypot(dx, dy) || 1;
    const nx = (-dy / len) * w, ny = (dx / len) * w;
    const q = [a[0] + nx, a[1] + ny, a[2], a[0] - nx, a[1] - ny, a[2], b[0] + nx, b[1] + ny, b[2], b[0] - nx, b[1] - ny, b[2]];
    out.push(...q.slice(0, 9), ...q.slice(3, 12));
  }
  return out;
}

/** An arrowhead `size` m long, turned by the attitude; relative to the vehicle, Mercator units. */
function vehicleShape(v: Pose, size: number, ex: number, unit: number): number[] {
  const L = size / 2, W = size * 0.42;
  // Body frame: x forward, y right, z down.
  const body = [[L, 0, 0], [-L * 0.7, -W, 0], [-L * 0.35, 0, 0], [L, 0, 0], [-L * 0.35, 0, 0], [-L * 0.7, W, 0]];
  const [r, p, y] = [v.roll, v.pitch, v.yaw].map((d) => (d * Math.PI) / 180);
  const [cr, sr, cp, sp, cy, sy] = [Math.cos(r), Math.sin(r), Math.cos(p), Math.sin(p), Math.cos(y), Math.sin(y)];
  const out: number[] = [];
  for (const [bx, by, bz] of body) {
    // Body → north, east, down (roll, then pitch, then yaw).
    const n = cp * cy * bx + (sr * sp * cy - cr * sy) * by + (cr * sp * cy + sr * sy) * bz;
    const e = cp * sy * bx + (sr * sp * sy + cr * cy) * by + (cr * sp * sy - sr * cy) * bz;
    const d = -sp * bx + sr * cp * by + cr * cp * bz;
    // Mercator y grows southward; altitude is exaggerated as the terrain is.
    out.push(e * unit, -n * unit, (v.alt * ex - d) * unit);
  }
  return out;
}
