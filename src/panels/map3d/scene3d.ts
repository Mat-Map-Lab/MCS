// The 3D Flight Map's own drawing (a MapLibre custom layer): the vehicle, its trail and the
// mission path at their altitudes, which a map's lines can't do (they lie on the ground).
// Altitudes are multiplied by the terrain's exaggeration, as the terrain is, so the vehicle stays
// where it is relative to the hills. Coordinates are sent relative to the vehicle (float32 holds
// world Mercator coordinates only to a few meters: the vehicle would shake up close).
import { type CustomLayerInterface, type CustomRenderMethodInput, type Map as MlMap, MercatorCoordinate } from "maplibre-gl";
import type { VehicleClass } from "../../core/types";
import { vehicleModel } from "./models3d";
import type { Pose } from "../map/motion";
import { project } from "./waypoints3d";
import { CASING_OPACITY, CASING_PX, DASHES, JUMP_DASHES } from "../map/missionColors";

/** lon, lat, m AMSL */
export type Point3 = [number, number, number];

// The vehicle model: a color per vertex (lighting worked out on the CPU), one alpha for all.
const MESH_VS = `#version 300 es
uniform mat4 u_m;
in vec3 a_pos;
in vec3 a_col;
out vec3 v_col;
void main() { v_col = a_col; gl_Position = u_m * vec4(a_pos, 1.0); }`;
const MESH_FS = `#version 300 es
precision mediump float;
uniform float u_alpha;
in vec3 v_col;
out vec4 o;
void main() { o = vec4(v_col, u_alpha); }`;
// Lines: each vertex carries its segment's two ends and is pushed sideways in screen space, so a
// line keeps its width in pixels from any angle (a flat ribbon would vanish edge-on).
const LINE_VS = `#version 300 es
uniform mat4 u_m;
uniform vec2 u_vp;     // viewport, pixels
uniform float u_width; // line width, pixels
in vec3 a_a;
in vec3 a_b;
in float a_end;  // 0: this vertex is at a, 1: at b
in float a_side; // -1 or 1
out float v_px;  // pixels from the line's middle, across it (signed)
void main() {
  vec4 a = u_m * vec4(a_a, 1.0);
  vec4 b = u_m * vec4(a_b, 1.0);
  // An end behind the camera is moved along the segment to just in front of it.
  const float NEAR = 1e-6;
  if (a.w < NEAR && b.w >= NEAR) a = mix(a, b, (NEAR - a.w) / (b.w - a.w));
  else if (b.w < NEAR && a.w >= NEAR) b = mix(b, a, (NEAR - b.w) / (a.w - b.w));
  vec4 p = a_end < 0.5 ? a : b;
  // The segment's direction in pixels, its normal, then back to clip units.
  vec2 d = (b.xy / b.w - a.xy / a.w) * u_vp;
  d = dot(d, d) > 0.0 ? normalize(d) : vec2(1.0, 0.0);
  // Half the width each side, in NDC (2 per viewport), and half a pixel more for its soft edge.
  float w = u_width + 1.0;
  vec2 off = vec2(-d.y, d.x) * w / u_vp;
  v_px = a_side * w * 0.5;
  gl_Position = p + vec4(off * a_side * p.w, 0.0, 0.0);
}`;
// Lines: antialiased, their edge faded over a pixel (from half a pixel in to half a pixel out).
const LINE_FS = `#version 300 es
precision mediump float;
uniform vec4 u_color;
uniform highp float u_width; // as the vertex shader's (a uniform in both must match precision)
in float v_px;
out vec4 o;
void main() {
  float cover = clamp(u_width * 0.5 + 0.5 - abs(v_px), 0.0, 1.0);
  o = vec4(u_color.rgb, u_color.a * cover);
}`;

/** Map data colors (not UI chrome): the same in every theme. */
/** The track (where the vehicle has flown): purple, as on the 2D maps (FlightMode.tsx TRACK_COLOR). */
export const TRAIL_CSS = "#a970ff";
const TRAIL = [0xa9 / 255, 0x70 / 255, 1.0, 0.9];
/** The expected path (expectedPath.ts). */
export const EXPECTED_CSS = "#d933bf";
const EXPECTED = [0.85, 0.2, 0.75, 0.95];
/** The 2D Flight Map's lines ahead of the vehicle and toward its target (--nav-heading, --nav-target). */
const NAV_HEADING = [1.0, 0x20 / 255, 0x20 / 255, 1.0];
const NAV_TARGET = [1.0, 0x9a / 255, 0, 1.0];
/** Their length: about this many pixels at the vehicle, as there. */
const NAV_PX = 200;
const DROP = [1.0, 0.85, 0.1, 0.6];
/** The missions' dashed orange lines (2D: missionOverlay.ts JUMP_COLOR). */
const JUMP = [1.0, 0x9f / 255, 0x43 / 255, 0.95];
const JUMP_PX = 2;
/** Waypoint stalks (down to the ground): the markers' yellow, fainter. */
const STALK = [1.0, 0.88, 0.3, 0.45];
/** Line widths, in screen pixels; the vehicle's size, in screen pixels at the vehicle. */
const LINE_PX = 3;
const DROP_PX = 1.5;
/** Antenna LOS: the colored path in place of the mission line, the line to the vehicle. */
const LOS_PX = 5;
/** A dashed line's dashes and gaps, in screen pixels at the map's center (2D: missionColors.ts DASHES). */
const DASH_PX = 9;
/** The mission lines' dark outline (2D: missionColors.ts CASING, CASING_PX). */
const CASING_RGBA = [0, 0, 0, CASING_OPACITY];
const RAY_PX = 2;
const VEHICLE_PX = 44;
/** Light for the model: from above, a little from the south-west (north, east, down; unit). */
const LIGHT = (() => {
  const [n, e, d] = [0.35, 0.3, -1];
  const l = Math.hypot(n, e, d);
  return [n / l, e / l, d / l];
})();
/** Parts behind the terrain (lines and the model) are still drawn, this much fainter. */
const HIDDEN_ALPHA = 0.35;

/** The kept lines' anchor moves once the origin is this far from it (Mercator units, ~8 km at
 *  41° N): near it, single-precision positions are good to about a millimeter. */
const ANCHOR_MOVE = 0.00025;

/** Lines whose triangles stay on the graphics card while the polylines (`of`, by reference) and the
 *  anchor do. */
interface KeptLines {
  of: Point3[][];
  anchor: { x: number; y: number };
  buf: WebGLBuffer;
  count: number;
}

/** One draw: `count` vertices from `first` in `buf`, with matrix `m`. */
interface LineDraw {
  buf: WebGLBuffer;
  first: number;
  count: number;
  m: Float32Array;
  color: number[];
  px: number;
}

/** A marked point (Scene3d.pins): at `alt` m AMSL, or with alt null `above` m over the ground. */
export interface Pin {
  lon: number;
  lat: number;
  alt: number | null;
  above: number;
}

export class Scene3d implements CustomLayerInterface {
  readonly id = "scene3d";
  readonly type = "custom" as const;
  readonly renderingMode = "3d" as const;
  pose: Pose | null = null;
  /** Where the scene is while there is no vehicle (the home the view is around). */
  place: Point3 | null = null;
  /** Which model the vehicle is drawn with. */
  vehicleClass: VehicleClass = "plane";
  /** Off in the cockpit view (the camera is inside it). */
  showVehicle = true;
  /** Level lines from the vehicle: ahead along its heading, and toward its target (degrees, or
   *  null). Drawn with the vehicle. */
  navHeading = false;
  navTarget: number | null = null;
  /** The flight track (panels/map/track.ts): one polyline per segment, never joined. */
  trail: Point3[][] = [];
  /** The mission's points (markers and their stalks). */
  mission: Point3[] = [];
  /** The mission's line: polylines, with a gap where a point's height isn't known. */
  missionPath: Point3[][] = [];
  /** The other mission, when the two differ (as on the 2D maps, panels/map/listGroups.ts): the
   *  vehicle's beside the plan being edited, or the plan, dashed, beside the vehicle's. Its color
   *  (RGBA 0..1). */
  otherPath: Point3[][] = [];
  otherColor: number[] = [1.0, 225 / 255, 77 / 255, 0.9];
  otherDashed = false;
  /** The other mission's points (its markers and stalks), placed as the mission's, to onOtherMarks. */
  otherMission: Point3[] = [];
  onOtherMarks: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** The dashed other path, cut again only for another path or dash length. */
  private dashedOf = new Map<string, { of: Point3[][]; len: number; parts: Point3[][][] }>();
  /** The missions' dashed orange lines (mission/extraLines.ts: DO_JUMPs, loiter exits, the return
   *  after a RETURN_TO_LAUNCH), and the points of their labels and arrowheads, placed as the
   *  waypoint markers, to onJumpPoints (null: the missions are hidden). */
  jumpLines: { lines: Point3[][]; color: number[] }[] = [];
  jumpPoints: Point3[] = [];
  onJumpPoints: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** The Mission Graph's crosshair, as a point on the plan's line (m AMSL), to onCursor. */
  cursor: Point3 | null = null;
  onCursor: ((xy: [number, number] | null) => void) | null = null;
  /** What the aircraft is expected to fly of it (expectedPath.ts); empty while that is off. */
  expectedPath: Point3[][] = [];
  /** The waypoint markers are shown: each mission point gets a stalk to the ground, and onMarks
   * its place on screen every frame. */
  showMarks = false;
  /** Each mission point's place on screen, CSS pixels (null: behind the camera). */
  onMarks: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** More marked points (rally points, ground stations): at `alt` m AMSL, or with alt null
   *  `above` m over the terrain as drawn; each on a stalk to the ground. */
  pins: Pin[] = [];
  /** Each pin's place on screen, CSS pixels (null: behind the camera, or its ground unknown). */
  onPins: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** The log's tracks (the Log Map in 3D: GPS, EKF), each in its color (RGBA 0..1); kept on the
   *  graphics card while the same polylines are given. */
  logPaths: { lines: Point3[][]; color: number[] }[] = [];
  /** The mission line's color (RGBA 0..1): the vehicle's or the plan's, as on the 2D maps
   *  (panels/map/missionColors.ts). */
  missionColor: number[] = [1.0, 225 / 255, 77 / 255, 0.9];
  /** The log's message dots (the Log Map in 3D): where the vehicle was at each, m AMSL; their
   *  places on screen go to onLogDots every frame (null: behind the camera). */
  logDots: Point3[] = [];
  onLogDots: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** The log's bookmarks: where the vehicle was at each, m AMSL; placed as logDots, to onLogMarks. */
  logMarks: Point3[] = [];
  onLogMarks: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** Where the log's mission items started or were reached (missionHits.ts), m AMSL; placed as
   *  logDots, to onLogHits. */
  logHits: Point3[] = [];
  onLogHits: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** More lines at altitude (KML overlays): polylines and an RGBA color (0..1). */
  extra: { lines: Point3[][]; color: number[] }[] = [];
  /** Antenna LOS (antennaLos.ts): the mission path colored by line of sight. It replaces the
   *  mission line while there is any (drawn over it, the two fought for the same pixels); a color
   *  of null: not checked, drawn as the mission line (where that is shown). */
  los: { lines: Point3[][]; color: number[] | null }[] = [];
  /** The ground stations' antennas (their tops, m AMSL; a second crew's is the second); their
   *  places on screen go to onAntennas every frame (null: behind the camera). */
  antennas: (Point3 | null)[] = [];
  onAntennas: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** The line from each antenna to the vehicle, in the color of its line of sight now (RGBA), or
   *  null (none drawn). */
  rayColors: (number[] | null)[] = [];
  /** The point of the checked path under the pointer, with a line from each antenna to it in the
   *  color of that one's line of sight there (null: none drawn), or null (nothing hovered). */
  hover: { at: Point3; colors: (number[] | null)[] } | null = null;
  /** Where the text boxes go (Antenna LOS: the middle of each obstructed stretch and overlap; the
   *  expected path: each loiter too tight to fly); their places on screen go
   *  to onLosLabels every frame (null: behind the camera). */
  losLabels: Point3[] = [];
  onLosLabels: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** A point's place on screen as the last frame drew it (CSS pixels; null: behind the camera),
   *  or null before a frame is drawn: what is under the pointer (Antenna LOS hover). */
  toScreen: ((p: Point3) => [number, number] | null) | null = null;
  /** As last drawn: where the line of sight through screen point x, y (CSS pixels) is at `alt`
   *  m AMSL, as [lon, lat] (null: it never gets there in front of the camera). Dragging a
   *  waypoint moves it over the ground at its altitude. */
  toAltitude: ((x: number, y: number, alt: number) => [number, number] | null) | null = null;
  /** The ground check's marks (groundMarks3d.ts): lon, lat and how high the path is above the
   *  ground there (m), placed that high above the terrain drawn; their places on screen go to
   *  onGroundMarks every frame (null: behind the camera, or the terrain there isn't loaded). */
  groundMarks: Point3[] = [];
  onGroundMarks: ((xy: ([number, number] | null)[]) => void) | null = null;
  /** What the Layers panel shows (the mission line, the trail, the KML at altitude). */
  showMission = true;
  showTrail = true;
  showExtra = true;
  private map: MlMap | null = null;
  private gl: WebGL2RenderingContext | null = null;
  private meshProg: WebGLProgram | null = null;
  private lineProg: WebGLProgram | null = null;
  private buf: WebGLBuffer | null = null;
  /** Where the kept lines are measured from (Mercator), and they, by what they are. */
  private anchor = { x: Infinity, y: Infinity };
  private kept = new Map<string, KeptLines>();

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
    const link = (vs: string, fs: string) => {
      const p = g.createProgram()!;
      g.attachShader(p, sh(g.VERTEX_SHADER, vs));
      g.attachShader(p, sh(g.FRAGMENT_SHADER, fs));
      g.linkProgram(p);
      return p;
    };
    this.meshProg = link(MESH_VS, MESH_FS);
    this.lineProg = link(LINE_VS, LINE_FS);
    this.buf = g.createBuffer();
  }

  onRemove() {
    if (this.gl) {
      this.gl.deleteProgram(this.meshProg);
      this.gl.deleteProgram(this.lineProg);
      this.gl.deleteBuffer(this.buf);
      for (const k of this.kept.values()) this.gl.deleteBuffer(k.buf);
    }
    this.kept.clear();
    this.gl = this.map = null;
  }

  /** The triangles of `polylines` on the graphics card, x and y from the anchor (Mercator units),
   *  z in m AMSL (the matrix scales it): made again only for other polylines or another anchor, not
   *  every frame (a long track, a mission's expected path: hundreds of kB). */
  private keep(g: WebGL2RenderingContext, id: string, polylines: Point3[][]): KeptLines {
    const was = this.kept.get(id);
    if (was && was.of === polylines && was.anchor === this.anchor) return was;
    const { anchor } = this;
    const verts = segments(
      polylines.map((l) =>
        l.map(([lon, lat, alt]): [number, number, number] => {
          const c = MercatorCoordinate.fromLngLat([lon, lat], 0);
          return [nearestCopy(c.x - anchor.x), c.y - anchor.y, alt];
        }),
      ),
    );
    const buf = was?.buf ?? g.createBuffer()!;
    g.bindBuffer(g.ARRAY_BUFFER, buf);
    g.bufferData(g.ARRAY_BUFFER, new Float32Array(verts), g.DYNAMIC_DRAW);
    const now = { of: polylines, anchor, buf, count: verts.length / 8 };
    this.kept.set(id, now);
    return now;
  }

  render(gl: WebGLRenderingContext | WebGL2RenderingContext, args: CustomRenderMethodInput) {
    const g = gl as WebGL2RenderingContext;
    const map = this.map;
    const first = this.place ?? this.mission[0] ?? this.antennas.find((a) => a !== null);
    const origin = this.pose ?? (first ? { lon: first[0], lat: first[1], alt: first[2] } : null);
    if (!map || !this.meshProg || !this.lineProg || !origin) {
      this.toScreen = null;
      this.toAltitude = null;
      this.onAntennas?.(this.antennas.map(() => null));
      this.onPins?.(this.pins.map(() => null));
      this.onLosLabels?.(this.losLabels.map(() => null));
      this.onGroundMarks?.(this.groundMarks.map(() => null));
      this.onLogDots?.(this.logDots.map(() => null));
      this.onLogMarks?.(this.logMarks.map(() => null));
      this.onLogHits?.(this.logHits.map(() => null));
      this.onJumpPoints?.(this.jumpPoints.map(() => null));
      this.onCursor?.(null);
      return;
    }
    const ex = map.getTerrain()?.exaggeration ?? 1;
    const o = MercatorCoordinate.fromLngLat([origin.lon, origin.lat], 0);
    const unit = o.meterInMercatorCoordinateUnits();
    // Mercator → relative to the origin; z (altitude) in Mercator units too. x is the copy of the
    // world nearest the origin (across the antimeridian a point is a world width away).
    const rel = (lon: number, lat: number, alt: number): [number, number, number] => {
      const c = MercatorCoordinate.fromLngLat([lon, lat], 0);
      return [nearestCopy(c.x - o.x), c.y - o.y, alt * ex * unit];
    };
    // Meters per screen pixel at the map's center (the vehicle in chase view).
    const mpp = (156543.03 * Math.cos((origin.lat * Math.PI) / 180)) / 2 ** map.getZoom();

    // Mercator (0..1) coordinates → clip space.
    const m = args.defaultProjectionData.mainMatrix as ArrayLike<number>;
    const from = (x: number, y: number, z: number) => {
      const t = new Float32Array(16);
      for (let i = 0; i < 12; i++) t[i] = i < 8 ? m[i] : m[i] * z;
      for (let r = 0; r < 4; r++) t[12 + r] = m[r] * x + m[4 + r] * y + m[12 + r];
      return t;
    };
    const mo = from(o.x, o.y, 1);
    {
      const canvas = map.getCanvas();
      const [w, h] = [canvas.clientWidth, canvas.clientHeight];
      this.toScreen = (p) => project(mo, rel(...p), w, h);
      const inv = invert4(mo);
      this.toAltitude = (x, y, alt) => {
        if (!inv) return null;
        const hit = rayAtHeight(inv, (2 * x) / w - 1, 1 - (2 * y) / h, alt * ex * unit);
        return hit ? toLonLat(new MercatorCoordinate(o.x + hit[0], o.y + hit[1], 0).toLngLat()) : null;
      };
    }
    // The kept lines': from their anchor, heights in meters.
    if (!(Math.abs(nearestCopy(o.x - this.anchor.x)) < ANCHOR_MOVE && Math.abs(o.y - this.anchor.y) < ANCHOR_MOVE)) this.anchor = { x: o.x, y: o.y };
    // The copy of the world the origin is in.
    const ma = from(o.x - nearestCopy(o.x - this.anchor.x), this.anchor.y, ex * unit);

    g.enable(g.BLEND);
    g.blendFunc(g.SRC_ALPHA, g.ONE_MINUS_SRC_ALPHA);
    g.enable(g.DEPTH_TEST);

    // Lines: always seen. The parts in front of the terrain first, then the hidden parts fainter
    // (they pass only where the terrain is nearer, so nothing is drawn twice). They are tested
    // against the terrain only, never each other (no depth written): where two run along the same
    // path (the expected path on the mission's), the later one covers the earlier one, instead of
    // the two fighting for the same pixels.
    const lp = this.lineProg;
    g.useProgram(lp);
    const attrs = (
      [
        ["a_a", 3, 0],
        ["a_b", 3, 3],
        ["a_end", 1, 6],
        ["a_side", 1, 7],
      ] as const
    ).map(([name, size, off]) => {
      const loc = g.getAttribLocation(lp, name);
      g.enableVertexAttribArray(loc);
      return { loc, size, off };
    });
    g.uniform2f(g.getUniformLocation(lp, "u_vp"), g.drawingBufferWidth, g.drawingBufferHeight);
    // In drawing order: the mission, its line of sight, the expected path, then what was flown.
    const draws: LineDraw[] = [];
    const used = new Set<string>();
    /** `cased`: a dark outline under the line (as on the 2D map, missionColors.ts CASING). */
    const addKept = (id: string, polylines: Point3[][], color: number[], px: number, cased = false) => {
      used.add(id);
      const { buf, count } = this.keep(g, id, polylines);
      if (cased) draws.push({ buf, first: 0, count, m: ma, color: CASING_RGBA, px: px + CASING_PX });
      draws.push({ buf, first: 0, count, m: ma, color, px });
    };
    /** Lines of this frame only (they move with the vehicle, or their ground may change). */
    const frameVerts: number[] = [];
    const addFrame = (polylines: [number, number, number][][], color: number[], px: number) => {
      const first = frameVerts.length / 8;
      for (const v of segments(polylines)) frameVerts.push(v);
      draws.push({ buf: this.buf!, first, count: frameVerts.length / 8 - first, m: mo, color, px });
    };
    /** The other mission (otherPath): solid under the mission, dashed over it (its gaps show
     *  the mission where the two run together). */
    // Dashes about DASH_PX on screen at the map's center (farther ones smaller, as painted on the
    // ground), the length in steps of √2 so a line isn't cut again every frame.
    const dashLen = 2 ** (Math.round(2 * Math.log2(DASH_PX * mpp)) / 2);
    /** `lines` cut by `pattern` (scaled to `len`), kept until they or the length change. */
    const cut = (id: string, lines: Point3[][], len: number, pattern: readonly number[]) => {
      const was = this.dashedOf.get(id);
      if (was && was.of === lines && was.len === len) return was.parts;
      const now = {
        of: lines,
        len,
        parts: dashPattern(
          lines,
          pattern.map((x) => x * len),
        ),
      };
      this.dashedOf.set(id, now);
      return now.parts;
    };
    const dashedOf = (id: string, lines: Point3[][], len: number) => cut(id, lines, len, [1, 1])[0];
    const addOther = () => {
      if (!this.showMission || !this.otherPath.length) return;
      const lines = this.otherDashed ? dashedOf("other", this.otherPath, dashLen) : this.otherPath;
      addKept("other", lines, this.otherColor, LINE_PX, true);
    };
    if (!this.otherDashed) addOther();
    if (this.showMission && !this.los.length) addKept("mission", this.missionPath, this.missionColor, LINE_PX, true);
    this.los.forEach((x, i) => {
      if (x.color || this.showMission) addKept(`los${i}`, x.lines, x.color ?? this.missionColor, x.color ? LOS_PX : LINE_PX, true);
    });
    if (this.otherDashed) addOther();
    // The orange lines: a dash in their mission's color, one in orange, a gap (missionColors.ts
    // JUMP_DASHES, in line widths there: here as long as the 2D map's beside the mission's dashes).
    if (this.showMission)
      this.jumpLines.forEach((j, i) => {
        const [a, b] = cut(`jumps${i}`, j.lines, dashLen / DASHES[0], JUMP_DASHES);
        addKept(`jumps${i}-casing`, [...a, ...b], CASING_RGBA, JUMP_PX + CASING_PX);
        addKept(`jumps${i}-color`, a, j.color, JUMP_PX);
        addKept(`jumps${i}`, b, JUMP, JUMP_PX);
      });
    addKept("expected", this.expectedPath, EXPECTED, LINE_PX);
    if (this.showTrail) {
      const { pose } = this;
      if (this.showVehicle || !pose) addKept("trail", this.trail, TRAIL, LINE_PX);
      // In the cockpit the newest segment's stub ahead of the camera is left out (behindCamera).
      else
        addFrame(
          this.trail.map((seg, i) => {
            const pts = seg.map((p) => rel(...p));
            return i < this.trail.length - 1 ? pts : behindCamera(pts, pose, pose.alt * ex * unit);
          }),
          TRAIL,
          LINE_PX,
        );
    }
    if (this.showExtra) this.extra.forEach((x, i) => addKept(`extra${i}`, x.lines, x.color, LINE_PX - 1));
    this.logPaths.forEach((x, i) => addKept(`log${i}`, x.lines, x.color, LINE_PX, true));
    // Lines no longer shown free their memory.
    for (const [id, k] of this.kept) {
      if (used.has(id)) continue;
      g.deleteBuffer(k.buf);
      this.kept.delete(id);
    }
    {
      const canvas = map.getCanvas();
      const xy = this.antennas.map((a, i) => {
        if (!a) return null;
        const top = rel(...a);
        const color = this.rayColors[i];
        if (color && this.pose) addFrame([[top, [0, 0, this.pose.alt * ex * unit]]], color, RAY_PX);
        const hc = this.hover?.colors[i];
        if (hc && this.hover) addFrame([[top, rel(...this.hover.at)]], hc, RAY_PX);
        return project(mo, top, canvas.clientWidth, canvas.clientHeight);
      });
      this.onAntennas?.(xy);
    }
    if (this.onLosLabels) {
      const canvas = map.getCanvas();
      this.onLosLabels(this.losLabels.map((p) => project(mo, rel(...p), canvas.clientWidth, canvas.clientHeight)));
    }
    if (this.onLogDots) {
      const canvas = map.getCanvas();
      this.onLogDots(this.logDots.map((p) => project(mo, rel(...p), canvas.clientWidth, canvas.clientHeight)));
    }
    if (this.onCursor) {
      const canvas = map.getCanvas();
      const c = this.cursor;
      this.onCursor(c && this.showMission ? project(mo, rel(...c), canvas.clientWidth, canvas.clientHeight) : null);
    }
    if (this.onJumpPoints) {
      const canvas = map.getCanvas();
      this.onJumpPoints(this.jumpPoints.map((p) => (this.showMission ? project(mo, rel(...p), canvas.clientWidth, canvas.clientHeight) : null)));
    }
    if (this.onLogMarks) {
      const canvas = map.getCanvas();
      this.onLogMarks(this.logMarks.map((p) => project(mo, rel(...p), canvas.clientWidth, canvas.clientHeight)));
    }
    if (this.onLogHits) {
      const canvas = map.getCanvas();
      this.onLogHits(this.logHits.map((p) => project(mo, rel(...p), canvas.clientWidth, canvas.clientHeight)));
    }
    if (this.onGroundMarks) {
      const canvas = map.getCanvas();
      // On the terrain as drawn (queryTerrainElevation: already exaggerated), the path's height
      // above it exaggerated too, so a mark sits on the line however tall the hills are drawn.
      this.onGroundMarks(
        this.groundMarks.map(([lon, lat, above]) => {
          const ground = map.queryTerrainElevation([lon, lat]);
          if (ground === null) return null;
          const [x, y] = rel(lon, lat, 0);
          return project(mo, [x, y, (ground + above * ex) * unit], canvas.clientWidth, canvas.clientHeight);
        }),
      );
    }
    if (this.showMarks) {
      const stalks: [number, number, number][][] = [];
      const other = this.showMission ? this.otherMission : [];
      for (const [lon, lat, alt] of [...this.mission, ...other]) {
        const ground = map.queryTerrainElevation([lon, lat]);
        if (ground !== null) stalks.push([rel(lon, lat, alt), [...rel(lon, lat, 0).slice(0, 2), ground * unit] as [number, number, number]]);
      }
      addFrame(stalks, STALK, DROP_PX);
      const canvas = map.getCanvas();
      this.onMarks?.(this.mission.map((p) => project(mo, rel(...p), canvas.clientWidth, canvas.clientHeight)));
      this.onOtherMarks?.(this.otherMission.map((p) => (other.length ? project(mo, rel(...p), canvas.clientWidth, canvas.clientHeight) : null)));
    }
    if (this.onPins) {
      const canvas = map.getCanvas();
      const stalks: [number, number, number][][] = [];
      this.onPins(
        this.pins.map(({ lon, lat, alt, above }) => {
          // The terrain as drawn: already exaggerated.
          const ground = map.queryTerrainElevation([lon, lat]);
          const [x, y] = rel(lon, lat, 0);
          const z = alt !== null ? alt * ex * unit : ground !== null ? (ground + above * ex) * unit : null;
          if (z === null) return null;
          if (ground !== null)
            stalks.push([
              [x, y, z],
              [x, y, ground * unit],
            ]);
          return project(mo, [x, y, z], canvas.clientWidth, canvas.clientHeight);
        }),
      );
      addFrame(stalks, STALK, DROP_PX);
    }
    if (this.pose) {
      const v = this.pose;
      const ground = map.queryTerrainElevation([v.lon, v.lat]);
      if (ground !== null)
        addFrame(
          [
            [
              [0, 0, v.alt * ex * unit],
              [0, 0, ground * unit],
            ],
          ],
          DROP,
          DROP_PX,
        );
      if (this.showVehicle) {
        const len = NAV_PX * mpp * unit;
        const z = v.alt * ex * unit;
        const ray = (deg: number): [number, number, number][][] => {
          const a = (deg * Math.PI) / 180;
          return [
            [
              [0, 0, z],
              [Math.sin(a) * len, -Math.cos(a) * len, z], // Mercator y grows southward
            ],
          ];
        };
        if (this.navHeading) addFrame(ray(v.yaw), NAV_HEADING, LINE_PX);
        if (this.navTarget !== null) addFrame(ray(this.navTarget), NAV_TARGET, LINE_PX);
      }
    }
    g.bindBuffer(g.ARRAY_BUFFER, this.buf);
    g.bufferData(g.ARRAY_BUFFER, new Float32Array(frameVerts), g.DYNAMIC_DRAW);
    const [uM, uWidth, uColor] = ["u_m", "u_width", "u_color"].map((n) => g.getUniformLocation(lp, n));
    g.depthMask(false);
    // Both parts of a line before the next line: a hidden part never covers a later line.
    for (const { buf, first, count, m: matrix, color, px } of draws) {
      if (!count) continue;
      g.bindBuffer(g.ARRAY_BUFFER, buf);
      for (const { loc, size, off } of attrs) g.vertexAttribPointer(loc, size, g.FLOAT, false, 32, off * 4);
      g.uniformMatrix4fv(uM, false, matrix);
      g.uniform1f(uWidth, px * devicePixelRatio);
      for (const [hidden, func] of [
        [false, g.LEQUAL],
        [true, g.GREATER],
      ] as const) {
        g.depthFunc(func);
        g.uniform4fv(uColor, hidden ? [color[0], color[1], color[2], color[3] * HIDDEN_ALPHA] : color);
        g.drawArrays(g.TRIANGLES, first, count);
      }
    }
    g.depthMask(true);
    for (const { loc } of attrs) g.disableVertexAttribArray(loc);
    g.bindBuffer(g.ARRAY_BUFFER, this.buf);

    // The vehicle: always seen, as the 2D map's icon (fainter behind the terrain).
    if (this.pose && this.showVehicle) {
      const mp = this.meshProg;
      g.useProgram(mp);
      g.uniformMatrix4fv(g.getUniformLocation(mp, "u_m"), false, mo);
      const verts = vehicleMesh(this.vehicleClass, this.pose, VEHICLE_PX * mpp, ex, unit);
      g.bufferData(g.ARRAY_BUFFER, new Float32Array(verts), g.DYNAMIC_DRAW);
      const locs = (
        [
          ["a_pos", 0],
          ["a_col", 3],
        ] as const
      ).map(([name, off]) => {
        const loc = g.getAttribLocation(mp, name);
        g.enableVertexAttribArray(loc);
        g.vertexAttribPointer(loc, 3, g.FLOAT, false, 24, off * 4);
        return loc;
      });
      // The faint pass first: against the terrain only (after the full pass the model's own far
      // side would pass too and show through it).
      for (const [hidden, func] of [
        [true, g.GREATER],
        [false, g.LEQUAL],
      ] as const) {
        g.depthFunc(func);
        g.depthMask(!hidden);
        g.uniform1f(g.getUniformLocation(mp, "u_alpha"), hidden ? HIDDEN_ALPHA : 1);
        g.drawArrays(g.TRIANGLES, 0, verts.length / 6);
      }
      g.depthMask(true);
      for (const loc of locs) g.disableVertexAttribArray(loc);
    }
    g.disable(g.BLEND);
  }
}

/** The trail in the cockpit view: its newest points come from telemetry, a little ahead of the
 * smoothed pose the camera sits at, and were drawn as a stub in front of it. Drops them from the
 * end while they are ahead of the camera (points across relative to it, heights from sea level:
 * `camZ` is the camera's, in the same units; older points ahead, as on a loiter, stay). */
export function behindCamera(pts: [number, number, number][], pose: { yaw: number; pitch: number }, camZ: number): [number, number, number][] {
  const [y, p] = [(pose.yaw * Math.PI) / 180, (pose.pitch * Math.PI) / 180];
  // Forward: x east, y south (Mercator), z up.
  const f = [Math.cos(p) * Math.sin(y), -Math.cos(p) * Math.cos(y), Math.sin(p)];
  let n = pts.length;
  while (n > 0 && pts[n - 1][0] * f[0] + pts[n - 1][1] * f[1] + (pts[n - 1][2] - camZ) * f[2] > 0) n--;
  return n === pts.length ? pts : pts.slice(0, n);
}

/** A Mercator x difference (a world is 1 wide) as the one to the nearest copy of the world. */
export function nearestCopy(dx: number): number {
  return dx - Math.round(dx);
}

/** Two triangles per segment of each polyline, widened on screen by the line shader: per vertex
 * the segment's ends a and b, which end it sits at, and its side (8 floats). */
/** `polylines` cut into dashes `len` m long with gaps as long (in 3D, with their altitudes). */
export function dashed(polylines: Point3[][], len: number): Point3[][] {
  return dashPattern(polylines, [len, len])[0];
}

/** At most this many repeats of a dash pattern in one cut. Dashes are sized for the screen (under a
 *  meter zoomed in), so a leg thousands of km long (a home left on another continent) would be cut
 *  into millions of pieces: more vertices than a JavaScript array holds ("Invalid array length"),
 *  and the page runs out of memory. Past this the pattern is stretched to fit. */
export const MAX_DASH_PERIODS = 20_000;

const M_PER_DEG = 111_320;

/** Length in m of the segment from a to b, in 3D. */
function segmentLength(a: Point3, b: Point3): number {
  const k = Math.cos((a[1] * Math.PI) / 180);
  return Math.hypot((b[0] - a[0]) * M_PER_DEG * k, (b[1] - a[1]) * M_PER_DEG, b[2] - a[2]);
}

/** `polylines` cut by a repeating pattern of lengths (m, along the line in 3D): the pieces of
 *  each part of it, the first part's at [0] (a part drawn as a gap is left out by its caller).
 *  At most MAX_DASH_PERIODS repeats: longer lines get a pattern stretched to fit. */
export function dashPattern(polylines: Point3[][], pattern: readonly number[]): Point3[][][] {
  const out: Point3[][][] = pattern.map(() => []);
  let total = 0;
  for (const pts of polylines) for (let i = 0; i + 1 < pts.length; i++) total += segmentLength(pts[i], pts[i + 1]);
  const period = pattern.reduce((s, x) => s + x, 0);
  // Not a usable pattern (zero, NaN): the lines whole, as one part.
  if (!(period > 0) || !Number.isFinite(total)) return pattern.map((_, i) => (i === 0 ? polylines.filter((l) => l.length > 1) : []));
  const stretch = Math.max(1, total / period / MAX_DASH_PERIODS);
  const lens = pattern.map((x) => x * stretch);
  for (const pts of polylines) {
    let part = 0;
    let left = lens[0]; // m to the end of this part
    let piece: Point3[] = [pts[0]];
    for (let i = 0; i + 1 < pts.length; i++) {
      const [a, b] = [pts[i], pts[i + 1]];
      const d = segmentLength(a, b);
      let at = 0; // m along this segment
      // Strictly: a part ending at the line's end leaves no empty piece after it.
      while (d - at > left) {
        at += left;
        const t = at / d;
        const p: Point3 = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
        out[part].push([...piece, p]);
        part = (part + 1) % lens.length;
        piece = [p];
        left = lens[part];
      }
      left -= d - at;
      piece.push(b);
    }
    if (piece.length > 1) out[part].push(piece);
  }
  return out;
}

export function segments(polylines: [number, number, number][][]): number[] {
  const out: number[] = [];
  for (const pts of polylines) {
    for (let i = 0; i + 1 < pts.length; i++) {
      const [a, b] = [pts[i], pts[i + 1]];
      const v = (end: number, side: number) => out.push(...a, ...b, end, side);
      v(0, 1);
      v(0, -1);
      v(1, 1);
      v(0, -1);
      v(1, -1);
      v(1, 1);
    }
  }
  return out;
}

/** The vehicle's model `size` m long, turned by the attitude and lit: per vertex x, y, z (relative to
 * the vehicle, Mercator units) and r, g, b. */
function vehicleMesh(cls: VehicleClass, v: Pose, size: number, ex: number, unit: number): number[] {
  const [r, p, y] = [v.roll, v.pitch, v.yaw].map((d) => (d * Math.PI) / 180);
  const [cr, sr, cp, sp, cy, sy] = [Math.cos(r), Math.sin(r), Math.cos(p), Math.sin(p), Math.cos(y), Math.sin(y)];
  // Body (x forward, y right, z down) → north, east, down: roll, then pitch, then yaw.
  const ned = ([bx, by, bz]: [number, number, number]): [number, number, number] => [
    cp * cy * bx + (sr * sp * cy - cr * sy) * by + (cr * sp * cy + sr * sy) * bz,
    cp * sy * bx + (sr * sp * sy + cr * cy) * by + (cr * sp * sy - sr * cy) * bz,
    -sp * bx + sr * cp * by + cr * cp * bz,
  ];
  const out: number[] = [];
  for (const t of vehicleModel(cls)) {
    const [a, b, c] = t.p.map(ned);
    // Face normal; either side may face the camera, so the light counts on both.
    const [u, w] = [
      [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
      [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
    ];
    const nrm = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
    const len = Math.hypot(nrm[0], nrm[1], nrm[2]) || 1;
    const lit = 0.45 + 0.55 * Math.abs((nrm[0] * LIGHT[0] + nrm[1] * LIGHT[1] + nrm[2] * LIGHT[2]) / len);
    for (const [n, e, d] of [a, b, c]) {
      // Mercator y grows southward; altitude is exaggerated as the terrain is.
      out.push(e * size * unit, -n * size * unit, (v.alt * ex - d * size) * unit, t.c[0] * lit, t.c[1] * lit, t.c[2] * lit);
    }
  }
  return out;
}

const toLonLat = (l: { lng: number; lat: number }): [number, number] => [l.lng, l.lat];

/** The inverse of column-major 4×4 `m` (null: it has none). */
export function invert4(m: ArrayLike<number>): number[] | null {
  const a = Array.from(m);
  const inv = new Array<number>(16);
  inv[0] = a[5] * a[10] * a[15] - a[5] * a[11] * a[14] - a[9] * a[6] * a[15] + a[9] * a[7] * a[14] + a[13] * a[6] * a[11] - a[13] * a[7] * a[10];
  inv[4] = -a[4] * a[10] * a[15] + a[4] * a[11] * a[14] + a[8] * a[6] * a[15] - a[8] * a[7] * a[14] - a[12] * a[6] * a[11] + a[12] * a[7] * a[10];
  inv[8] = a[4] * a[9] * a[15] - a[4] * a[11] * a[13] - a[8] * a[5] * a[15] + a[8] * a[7] * a[13] + a[12] * a[5] * a[11] - a[12] * a[7] * a[9];
  inv[12] = -a[4] * a[9] * a[14] + a[4] * a[10] * a[13] + a[8] * a[5] * a[14] - a[8] * a[6] * a[13] - a[12] * a[5] * a[10] + a[12] * a[6] * a[9];
  inv[1] = -a[1] * a[10] * a[15] + a[1] * a[11] * a[14] + a[9] * a[2] * a[15] - a[9] * a[3] * a[14] - a[13] * a[2] * a[11] + a[13] * a[3] * a[10];
  inv[5] = a[0] * a[10] * a[15] - a[0] * a[11] * a[14] - a[8] * a[2] * a[15] + a[8] * a[3] * a[14] + a[12] * a[2] * a[11] - a[12] * a[3] * a[10];
  inv[9] = -a[0] * a[9] * a[15] + a[0] * a[11] * a[13] + a[8] * a[1] * a[15] - a[8] * a[3] * a[13] - a[12] * a[1] * a[11] + a[12] * a[3] * a[9];
  inv[13] = a[0] * a[9] * a[14] - a[0] * a[10] * a[13] - a[8] * a[1] * a[14] + a[8] * a[2] * a[13] + a[12] * a[1] * a[10] - a[12] * a[2] * a[9];
  inv[2] = a[1] * a[6] * a[15] - a[1] * a[7] * a[14] - a[5] * a[2] * a[15] + a[5] * a[3] * a[14] + a[13] * a[2] * a[7] - a[13] * a[3] * a[6];
  inv[6] = -a[0] * a[6] * a[15] + a[0] * a[7] * a[14] + a[4] * a[2] * a[15] - a[4] * a[3] * a[14] - a[12] * a[2] * a[7] + a[12] * a[3] * a[6];
  inv[10] = a[0] * a[5] * a[15] - a[0] * a[7] * a[13] - a[4] * a[1] * a[15] + a[4] * a[3] * a[13] + a[12] * a[1] * a[7] - a[12] * a[3] * a[5];
  inv[14] = -a[0] * a[5] * a[14] + a[0] * a[6] * a[13] + a[4] * a[1] * a[14] - a[4] * a[2] * a[13] - a[12] * a[1] * a[6] + a[12] * a[2] * a[5];
  inv[3] = -a[1] * a[6] * a[11] + a[1] * a[7] * a[10] + a[5] * a[2] * a[11] - a[5] * a[3] * a[10] - a[9] * a[2] * a[7] + a[9] * a[3] * a[6];
  inv[7] = a[0] * a[6] * a[11] - a[0] * a[7] * a[10] - a[4] * a[2] * a[11] + a[4] * a[3] * a[10] + a[8] * a[2] * a[7] - a[8] * a[3] * a[6];
  inv[11] = -a[0] * a[5] * a[11] + a[0] * a[7] * a[9] + a[4] * a[1] * a[11] - a[4] * a[3] * a[9] - a[8] * a[1] * a[7] + a[8] * a[3] * a[5];
  inv[15] = a[0] * a[5] * a[10] - a[0] * a[6] * a[9] - a[4] * a[1] * a[10] + a[4] * a[2] * a[9] + a[8] * a[1] * a[6] - a[8] * a[2] * a[5];
  const det = a[0] * inv[0] + a[1] * inv[4] + a[2] * inv[8] + a[3] * inv[12];
  if (!det || !Number.isFinite(det)) return null;
  return inv.map((v) => v / det);
}

/** Through clip-space point nx, ny (−1..1), with `inv` the inverse of the view's matrix: where the
 *  line of sight reaches height z (the scene's units), as its x, y; null where it doesn't in
 *  front of the camera. */
export function rayAtHeight(inv: readonly number[], nx: number, ny: number, z: number): [number, number] | null {
  const at = (nz: number) => {
    const c = (r: number) => inv[r] * nx + inv[4 + r] * ny + inv[8 + r] * nz + inv[12 + r];
    const w = c(3);
    return [c(0) / w, c(1) / w, c(2) / w];
  };
  const [a, b] = [at(-1), at(1)];
  const dz = b[2] - a[2];
  if (Math.abs(dz) < 1e-15) return null;
  const t = (z - a[2]) / dz;
  if (!(t > 0) || !Number.isFinite(t)) return null;
  return [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
}
