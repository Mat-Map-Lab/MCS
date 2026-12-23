// The 3D Flight Map's Orbit camera: it turns around a real point in 3D (the vehicle, followed as it
// flies, or a ground point the user double-clicks), not around MapLibre's center at sea level,
// which with terrain lies far below what is seen. Input sets a goal; the camera eases toward it,
// and a drag released while moving keeps turning for a moment (inertia).

/** lon, lat (degrees), and height, m AMSL (not × the terrain's exaggeration: `step` applies the
 *  current one, so a pivot stays on its point when the exaggeration changes). */
export type Pivot = [number, number, number];

const D2R = Math.PI / 180;
const M_PER_DEG = 111_320;
export const PITCH_MIN = 5;
export const PITCH_MAX = 88;
export const DIST_MIN = 40;
export const DIST_MAX = 60_000;
/** How fast the camera eases toward its goal (1/s). */
const EASE = 14;
/** Inertia: turning speed decays by this factor per second. */
const SPIN_DECAY = 0.02;
/** Moving the pivot to a new point takes this long, ms. */
const GLIDE_MS = 700;
/** The home the view is around moved (a drag let go, a home typed): a slow glide there, ms. */
export const HOME_GLIDE_MS = 2500;
/** Fit: at least this radius is shown (a plan of one point), with this much room round it. */
const FIT_MIN_M = 100;
const FIT_MARGIN = 1.1;
/** Degrees of turn per pixel dragged. */
const DEG_PER_PX = 0.3;

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
const wrap180 = (a: number) => ((((a + 180) % 360) + 360) % 360) - 180;
const easeInOut = (t: number) => (t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2);

/** Where the camera is for a pivot, a bearing (the direction it looks, degrees from north), a
 *  pitch (0 straight down, 90 level) and a distance (m). */
export function orbitCamera(pivot: Pivot, bearing: number, pitch: number, dist: number): Pivot {
  const [b, p] = [bearing * D2R, pitch * D2R];
  const back = dist * Math.sin(p);
  const north = -back * Math.cos(b),
    east = -back * Math.sin(b);
  return [pivot[0] + east / (M_PER_DEG * Math.cos(pivot[1] * D2R)), pivot[1] + north / M_PER_DEG, pivot[2] + dist * Math.cos(p)];
}

/** Ground point → a pivot offset (m) north and east, turned to the camera's bearing: a drag of
 *  (right, forward) meters on screen. */
export function panOffset(pivot: Pivot, bearing: number, right: number, forward: number): Pivot {
  const b = bearing * D2R;
  const north = forward * Math.cos(b) - right * Math.sin(b);
  const east = forward * Math.sin(b) + right * Math.cos(b);
  return [pivot[0] + east / (M_PER_DEG * Math.cos(pivot[1] * D2R)), pivot[1] + north / M_PER_DEG, pivot[2]];
}

/** A drag of (dx, dy) pixels as meters (right, forward) on the ground at the pivot, seen from
 *  `dist` m at `pitch` (0 down, 90 level) in a view `heightPx` tall and `fovDeg` high. Forward
 *  covers more ground as the view tilts (up to 5× the sideways, near level). */
export function panMeters(dx: number, dy: number, dist: number, pitch: number, heightPx: number, fovDeg: number): [number, number] {
  const mPerPx = (2 * dist * Math.tan((fovDeg * D2R) / 2)) / Math.max(heightPx, 1);
  return [-dx * mPerPx, (dy * mPerPx) / Math.max(Math.cos(pitch * D2R), 0.2)];
}

/** Where to look, and from how far (m), to see all of `points` (lon, lat, m AMSL) in a view `fovDeg`
 *  high and `aspect` wide per height, from any side: the sphere round them fits. The terrain is
 *  drawn `exaggeration` times as tall. Null: no points. */
export function fitView(points: readonly Pivot[], fovDeg: number, aspect: number, exaggeration = 1): { pivot: Pivot; dist: number } | null {
  if (!points.length) return null;
  // Longitudes near the first point's (a plan across the antimeridian stays small).
  const lon0 = points[0][0];
  const p = points.map(([lon, lat, alt]): Pivot => [lon0 + wrap180(lon - lon0), lat, alt]);
  const mid = (i: 0 | 1 | 2) => {
    let [lo, hi] = [Infinity, -Infinity];
    for (const q of p) [lo, hi] = [Math.min(lo, q[i]), Math.max(hi, q[i])];
    return (lo + hi) / 2;
  };
  const [lon, lat, alt] = [mid(0), mid(1), mid(2)];
  const mPerLon = M_PER_DEG * Math.cos(lat * D2R);
  let r = 0;
  for (const q of p) r = Math.max(r, Math.hypot((q[0] - lon) * mPerLon, (q[1] - lat) * M_PER_DEG, (q[2] - alt) * exaggeration));
  const half = (fovDeg * D2R) / 2;
  const narrow = Math.min(half, Math.atan(Math.tan(half) * aspect));
  return { pivot: [wrap180(lon), lat, alt], dist: clamp((Math.max(r, FIT_MIN_M) * FIT_MARGIN) / Math.sin(narrow), DIST_MIN, DIST_MAX) };
}

export class Orbit {
  bearing = 0;
  pitch = 60;
  dist = 1500;
  /** null: follow the vehicle. */
  fixed: Pivot | null = null;
  private goal = { bearing: 0, pitch: 60, dist: 1500 };
  private spin = { bearing: 0, pitch: 0 };
  /** A drag is on: the turn follows the pointer, and inertia waits for the release. */
  private held = false;
  private glide: { from: Pivot; start: number; ms: number } | null = null;
  private last: Pivot | null = null;
  private started = false;

  get following() {
    return this.fixed === null;
  }

  /** The first time there is something to look at: behind the vehicle, along its heading. */
  start(yaw: number) {
    if (this.started) return;
    this.started = true;
    this.bearing = this.goal.bearing = yaw;
  }

  /** At once at this place, distance and turn (the 2D map's view: viewLink.ts); what is left out
   *  stays as it is. `fixed` null: the vehicle. */
  place(to: { fixed: Pivot | null; dist: number; bearing?: number; pitch?: number }) {
    this.fixed = to.fixed;
    this.glide = null;
    this.dist = this.goal.dist = clamp(to.dist, DIST_MIN, DIST_MAX);
    if (to.bearing !== undefined) {
      this.started = true;
      this.bearing = this.goal.bearing = to.bearing;
    }
    if (to.pitch !== undefined) this.pitch = this.goal.pitch = clamp(to.pitch, PITCH_MIN, PITCH_MAX);
  }

  /** The distance the camera is going to. */
  get goalDist() {
    return this.goal.dist;
  }

  /** A drag of (dx, dy) pixels turns the view. */
  rotate(dx: number, dy: number, dtMs: number) {
    const db = dx * DEG_PER_PX,
      dp = -dy * DEG_PER_PX;
    this.goal.bearing += db;
    this.goal.pitch = clamp(this.goal.pitch + dp, PITCH_MIN, PITCH_MAX);
    // Turning speed for the inertia, smoothed over the last moves.
    const s = 1000 / Math.max(dtMs, 8);
    this.spin.bearing = this.spin.bearing * 0.5 + db * s * 0.5;
    this.spin.pitch = this.spin.pitch * 0.5 + dp * s * 0.5;
  }

  /** The button went down: no inertia from an earlier drag, none while it is held. */
  grab() {
    this.held = true;
    this.stop();
  }

  /** The button came up after `idleMs` without moving: then it was a stop, not a flick. */
  release(idleMs: number) {
    this.held = false;
    if (idleMs > 80) this.stop();
  }

  /** No inertia (a key's turn: it eases to its goal and stops there). */
  stop() {
    this.spin = { bearing: 0, pitch: 0 };
  }

  /** Wheel: `steps` > 0 moves away. */
  zoom(steps: number) {
    this.goal.dist = clamp(this.goal.dist * Math.exp(steps), DIST_MIN, DIST_MAX);
  }

  /** A drag of (dx, dy) pixels with the right button (or Shift) moves the pivot along the ground,
   *  which follows the pointer at the pivot: the view is `viewHeightPx` tall and `fovDeg` high.
   *  `current`: the vehicle's pivot, when following it. During a glide, from where the pivot is
   *  shown (the glide stops there). */
  pan(dx: number, dy: number, viewHeightPx: number, fovDeg: number, current: Pivot) {
    const [right, forward] = panMeters(dx, dy, this.dist, this.pitch, viewHeightPx, fovDeg);
    const from = this.glide && this.last ? this.last : (this.fixed ?? current);
    this.fixed = panOffset(from, this.bearing, right, forward);
    this.glide = null;
  }

  /** Orbit this point (null: the vehicle again), gliding there from where the pivot is now, over
   *  `ms`. */
  moveTo(p: Pivot | null, now: number, ms = GLIDE_MS) {
    if (this.last) this.glide = { from: this.last, start: now, ms };
    this.fixed = p;
  }

  /** Orbit `p` from `dist` m away (Fit, Jump to), gliding there. */
  frame(p: Pivot, dist: number, now: number) {
    this.moveTo(p, now);
    this.goal.dist = clamp(dist, DIST_MIN, DIST_MAX);
  }

  /** Back to the vehicle (or the home shown instead of one) at once, without gliding: it is
   *  somewhere else. */
  recenter() {
    this.fixed = null;
    this.glide = null;
  }

  /** The pivot and camera for this frame, in scene heights (× `exaggeration`, as the terrain).
   *  `vehicle`: where the vehicle is. */
  step(dtMs: number, now: number, vehicle: Pivot | null, exaggeration = 1): { pivot: Pivot; camera: Pivot } | null {
    const dt = Math.min(dtMs, 100) / 1000;
    // Inertia, then ease toward the goal.
    if (!this.held && Math.abs(this.spin.bearing) + Math.abs(this.spin.pitch) > 0.5) {
      this.goal.bearing += this.spin.bearing * dt;
      this.goal.pitch = clamp(this.goal.pitch + this.spin.pitch * dt, PITCH_MIN, PITCH_MAX);
      const decay = SPIN_DECAY ** dt;
      this.spin.bearing *= decay;
      this.spin.pitch *= decay;
    }
    const k = 1 - Math.exp(-EASE * dt);
    this.bearing += wrap180(this.goal.bearing - this.bearing) * k;
    this.pitch += (this.goal.pitch - this.pitch) * k;
    this.dist *= Math.exp(Math.log(this.goal.dist / this.dist) * k);

    let pivot = this.fixed ?? vehicle;
    if (!pivot) return null;
    if (this.glide) {
      const t = (now - this.glide.start) / this.glide.ms;
      if (t >= 1) this.glide = null;
      else {
        const e = easeInOut(Math.max(t, 0)),
          f = this.glide.from;
        // The short way round across the antimeridian.
        const lon = f[0] + wrap180(pivot[0] - f[0]) * e;
        pivot = [wrap180(lon), f[1] + (pivot[1] - f[1]) * e, f[2] + (pivot[2] - f[2]) * e];
      }
    }
    this.last = pivot;
    const shown: Pivot = [pivot[0], pivot[1], pivot[2] * exaggeration];
    return { pivot: shown, camera: orbitCamera(shown, this.bearing, this.pitch, this.dist) };
  }
}
