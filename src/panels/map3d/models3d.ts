// Small low-poly vehicle models for the 3D Flight Map, one per vehicle class. Body frame (x forward,
// y right, z down), about 1 long: scene3d.ts scales them to a fixed size on screen and turns them by
// the attitude. Each triangle carries a base color; the lighting is worked out per frame.
import type { VehicleClass } from "../../core/types";

type V3 = [number, number, number];
/** Triangles: three corners and a color (0..1 RGB). */
export interface Tri {
  p: [V3, V3, V3];
  c: V3;
}

/** Map data colors (not UI chrome): the same in every theme. */
const BODY: V3 = [1.0, 0.82, 0.1];
const DARK: V3 = [0.25, 0.25, 0.28];
const RED: V3 = [0.9, 0.2, 0.15];

function quad(a: V3, b: V3, c: V3, d: V3, col: V3): Tri[] {
  return [{ p: [a, b, c], c: col }, { p: [a, c, d], c: col }];
}

/** A box from its center and full sizes, turned by `yaw` (radians) about z. */
function box([cx, cy, cz]: V3, [lx, ly, lz]: V3, col: V3, yaw = 0): Tri[] {
  const [c, s] = [Math.cos(yaw), Math.sin(yaw)];
  const v = (sx: number, sy: number, sz: number): V3 => {
    const [x, y] = [(sx * lx) / 2, (sy * ly) / 2];
    return [cx + c * x - s * y, cy + s * x + c * y, cz + (sz * lz) / 2];
  };
  const [a, b, cc, d] = [v(-1, -1, -1), v(1, -1, -1), v(1, 1, -1), v(-1, 1, -1)];
  const [e, f, g, h] = [v(-1, -1, 1), v(1, -1, 1), v(1, 1, 1), v(-1, 1, 1)];
  return [
    ...quad(a, b, cc, d, col), ...quad(e, f, g, h, col),
    ...quad(a, b, f, e, col), ...quad(d, cc, g, h, col),
    ...quad(a, d, h, e, col), ...quad(b, cc, g, f, col),
  ];
}

/** A pyramid from a rectangular base at x = `x0` (sizes ly, lz) to a tip at x = `x1`. */
function nose(x0: number, x1: number, ly: number, lz: number, col: V3, z = 0): Tri[] {
  const [y, h] = [ly / 2, lz / 2];
  const tip: V3 = [x1, 0, z];
  const b: V3[] = [[x0, -y, z - h], [x0, y, z - h], [x0, y, z + h], [x0, -y, z + h]];
  return b.map((p, i) => ({ p: [p, b[(i + 1) % 4], tip] as [V3, V3, V3], c: col }));
}

/** A flat disc (rotor) of radius r at (x, y, z). */
function disc([x, y, z]: V3, r: number, col: V3, n = 10): Tri[] {
  const out: Tri[] = [];
  for (let i = 0; i < n; i++) {
    const [a0, a1] = [(i / n) * 2 * Math.PI, ((i + 1) / n) * 2 * Math.PI];
    out.push({ p: [[x, y, z], [x + r * Math.cos(a0), y + r * Math.sin(a0), z], [x + r * Math.cos(a1), y + r * Math.sin(a1), z]], c: col });
  }
  return out;
}

const plane = (): Tri[] => [
  ...box([0, 0, 0], [0.7, 0.12, 0.12], BODY),
  ...nose(0.35, 0.5, 0.12, 0.12, BODY),
  ...nose(-0.35, -0.5, 0.12, 0.12, BODY),
  ...box([0.05, 0, -0.03], [0.2, 1.2, 0.025], BODY), // wing
  ...box([-0.42, 0, -0.02], [0.12, 0.42, 0.02], BODY), // tailplane
  ...box([-0.42, 0, -0.12], [0.14, 0.02, 0.2], RED), // fin
];

const vtol = (): Tri[] => [
  ...plane(),
  ...[-1, 1].flatMap((s) => [
    ...box([0.05, s * 0.3, 0.02], [0.75, 0.04, 0.04], DARK), // booms
    ...disc([0.42, s * 0.3, -0.05], 0.15, DARK),
    ...disc([-0.32, s * 0.3, -0.05], 0.15, DARK),
  ]),
];

const copter = (): Tri[] => [
  ...box([0, 0, 0], [0.32, 0.22, 0.12], BODY),
  ...box([0.2, 0, 0], [0.08, 0.12, 0.08], RED), // front marker
  ...[1, 3, 5, 7].flatMap((k) => {
    const a = (k * Math.PI) / 4;
    const [x, y] = [0.42 * Math.cos(a), 0.42 * Math.sin(a)];
    return [...box([x / 2, y / 2, -0.02], [0.42, 0.04, 0.04], DARK, a), ...disc([x, y, -0.06], 0.2, DARK)];
  }),
];

const heli = (): Tri[] => [
  ...box([0.08, 0, 0], [0.4, 0.2, 0.2], BODY),
  ...nose(0.28, 0.4, 0.2, 0.2, BODY),
  ...box([-0.3, 0, -0.04], [0.45, 0.05, 0.05], BODY), // tail boom
  ...box([-0.5, 0, -0.1], [0.08, 0.02, 0.16], RED), // fin
  ...box([0.05, 0, -0.14], [1.0, 0.05, 0.01], DARK), // main rotor
  ...box([0.05, 0, -0.14], [1.0, 0.05, 0.01], DARK, Math.PI / 2),
];

const rover = (): Tri[] => [
  ...box([0, 0, 0], [0.8, 0.45, 0.18], BODY),
  ...box([0.15, 0, -0.14], [0.25, 0.35, 0.1], RED),
  ...[[-0.28, -1], [-0.28, 1], [0.28, -1], [0.28, 1]].flatMap(([x, s]) => box([x, s * 0.27, 0.08], [0.2, 0.1, 0.2], DARK)),
];

const boat = (): Tri[] => [
  ...box([-0.1, 0, 0], [0.6, 0.36, 0.14], BODY),
  ...nose(0.2, 0.5, 0.36, 0.14, BODY),
  ...box([-0.05, 0, -0.12], [0.22, 0.2, 0.12], RED), // cabin
];

const sub = (): Tri[] => [
  ...box([0, 0, 0], [0.6, 0.2, 0.2], BODY),
  ...nose(0.3, 0.5, 0.2, 0.2, BODY),
  ...nose(-0.3, -0.45, 0.2, 0.2, BODY),
  ...box([0.05, 0, -0.15], [0.16, 0.04, 0.12], RED), // sail
  ...box([-0.4, 0, 0], [0.06, 0.3, 0.02], DARK), // stern planes
];

const BUILD: Record<VehicleClass, () => Tri[]> = { plane, vtol, copter, heli, rover, boat, sub, other: plane };
const cache = new Map<VehicleClass, Tri[]>();

/** The model for a vehicle class (built once). */
export function vehicleModel(cls: VehicleClass): Tri[] {
  let m = cache.get(cls);
  if (!m) cache.set(cls, (m = (BUILD[cls] ?? plane)()));
  return m;
}
