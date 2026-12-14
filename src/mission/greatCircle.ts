// Great-circle paths for drawing on the (Mercator) map. No imports, so it stays easy to test.
export type LonLat = [number, number];

const RAD = Math.PI / 180;
const STEP_DEG = 0.1; // ~11 km: the chord is within a few meters of the arc
const MAX_STEPS = 512;

/** Longitude in -180..180. In-range values are returned unchanged (no rounding). */
/** `lon` moved by whole turns to within 180° of `ref` (continuous with it across the antimeridian). */
export const unwrapLon = (ref: number, lon: number): number => ref + ((((lon - ref + 180) % 360) + 360) % 360) - 180;

export function wrapLon(lon: number): number {
  if (!Number.isFinite(lon) || (lon >= -180 && lon <= 180)) return lon;
  return ((((lon + 180) % 360) + 360) % 360) - 180;
}

/** `lon` shifted by whole turns to be within 180° of `ref`. */
const nearLon = (lon: number, ref: number) => lon + 360 * Math.round((ref - lon) / 360);

const toVec = ([lon, lat]: LonLat): [number, number, number] => {
  const c = Math.cos(lat * RAD);
  return [c * Math.cos(lon * RAD), c * Math.sin(lon * RAD), Math.sin(lat * RAD)];
};

const angle = (a: number[], b: number[]) => {
  const cross = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  return Math.atan2(Math.hypot(...cross), a[0] * b[0] + a[1] * b[1] + a[2] * b[2]);
};

/**
 * Great-circle path through `pts`, with intermediate points on long legs. Longitudes are continuous
 * (they run past ±180 where the path crosses the antimeridian).
 */
export function greatCirclePath(pts: LonLat[]): LonLat[] {
  const out: LonLat[] = [];
  pts.forEach((p, i) => {
    if (i === 0) {
      out.push([wrapLon(p[0]), p[1]]);
      return;
    }
    const a = toVec(pts[i - 1]);
    let b = toVec(p);
    let d = angle(a, b);
    if (Math.PI - d < 1e-9) {
      // Exactly opposite points: every direction is equally short, so nudge the end to pick one.
      b = toVec([p[0], p[1] > 0 ? p[1] - 1e-5 : p[1] + 1e-5]);
      d = angle(a, b);
    }
    const steps = Math.min(MAX_STEPS, Math.max(1, Math.ceil(d / RAD / STEP_DEG)));
    for (let k = 1; k < steps; k++) {
      const wa = Math.sin((1 - k / steps) * d) / Math.sin(d);
      const wb = Math.sin((k / steps) * d) / Math.sin(d);
      const [x, y, z] = [0, 1, 2].map((n) => wa * a[n] + wb * b[n]);
      const lon = Math.atan2(y, x) / RAD;
      out.push([nearLon(lon, out[out.length - 1][0]), Math.atan2(z, Math.hypot(x, y)) / RAD]);
    }
    out.push([nearLon(p[0], out[out.length - 1][0]), p[1]]);
  });
  return out;
}

/** The point a fraction `t` (0..1) of the way along the great circle from `a` to `b`, as
 *  greatCirclePath draws it (longitude in -180..180). The two ends come back as given. */
export function greatCirclePoint(a: LonLat, b: LonLat, t: number): LonLat {
  if (t <= 0) return [wrapLon(a[0]), a[1]];
  if (t >= 1) return [wrapLon(b[0]), b[1]];
  const va = toVec(a);
  let vb = toVec(b);
  let d = angle(va, vb);
  if (Math.PI - d < 1e-9) {
    // Exactly opposite points: nudge the end as greatCirclePath does, so both pick the same way.
    vb = toVec([b[0], b[1] > 0 ? b[1] - 1e-5 : b[1] + 1e-5]);
    d = angle(va, vb);
  }
  if (d < 1e-12) return [wrapLon(a[0]), a[1]];
  const wa = Math.sin((1 - t) * d) / Math.sin(d);
  const wb = Math.sin(t * d) / Math.sin(d);
  const [x, y, z] = [0, 1, 2].map((n) => wa * va[n] + wb * vb[n]);
  return [Math.atan2(y, x) / RAD, Math.atan2(z, Math.hypot(x, y)) / RAD];
}

/** Halfway along the great circle from `a` to `b` (longitude in -180..180), e.g. for a leg's label. */
export function greatCircleMidpoint(a: LonLat, b: LonLat): LonLat {
  const path = greatCirclePath([a, b]);
  if (path.length > 2) {
    // Long leg: the path's points are evenly spaced, so the middle one (or the middle of the two).
    const n = path.length - 1;
    const m = n % 2 === 0 ? path[n / 2] : midChord(path[(n - 1) / 2], path[(n + 1) / 2]);
    return [wrapLon(m[0]), m[1]];
  }
  return midChord(path[0], path[path.length - 1]);
}

const midChord = (a: LonLat, b: LonLat): LonLat => {
  const [x, y, z] = [0, 1, 2].map((n) => toVec(a)[n] + toVec(b)[n]);
  return [Math.atan2(y, x) / RAD, Math.atan2(z, Math.hypot(x, y)) / RAD];
};

/** Cut a continuous path at the antimeridian into lines whose longitudes are all in -180..180. */
export function splitAntimeridian(path: LonLat[]): LonLat[][] {
  const lines: LonLat[][] = [];
  let line: LonLat[] = [];
  let world = 0;
  path.forEach(([lon, lat], i) => {
    const w = Math.floor((lon + 180) / 360);
    if (i > 0 && w !== world) {
      const [plon, plat] = path[i - 1];
      const edge = 360 * Math.max(w, world) - 180;
      const latAt = plat + ((lat - plat) * (edge - plon)) / (lon - plon);
      line.push([w > world ? 180 : -180, latAt]);
      lines.push(line);
      line = [[w > world ? -180 : 180, latAt]];
    }
    world = w;
    line.push([lon - 360 * w, lat]);
  });
  lines.push(line);
  return lines.filter((l) => l.length > 1);
}

/** The point a fraction `f` of the way along a drawn line (its length, in degrees, longitude
 *  scaled by latitude: fine for placing a label), and the line's heading there (degrees clockwise
 *  from north). Between the line's points too, so a line of just its two ends (a short leg) gets
 *  a point along it, not an end. Null when the line has no length (a jump back to where it is). */
export function alongLine(pts: readonly LonLat[], f: number): { at: LonLat; heading: number } | null {
  const seg = (k: number) => {
    const [a, b] = [pts[k], pts[k + 1]];
    return Math.hypot((b[0] - a[0]) * Math.cos(((a[1] + b[1]) / 2) * RAD), b[1] - a[1]);
  };
  const lens = pts.slice(1).map((_, k) => seg(k));
  const total = lens.reduce((s, l) => s + l, 0);
  if (!(total > 0)) return null;
  let left = Math.min(1, Math.max(0, f)) * total;
  for (let k = 0; k < lens.length; k++) {
    if (lens[k] === 0 || (left > lens[k] && k + 1 < lens.length)) {
      left -= lens[k];
      continue;
    }
    const [a, b] = [pts[k], pts[k + 1]];
    const t = Math.min(1, left / lens[k]);
    const dx = (b[0] - a[0]) * Math.cos(((a[1] + b[1]) / 2) * RAD);
    const heading = ((Math.atan2(dx, b[1] - a[1]) / RAD) + 360) % 360;
    return { at: [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], heading };
  }
  return null;
}
