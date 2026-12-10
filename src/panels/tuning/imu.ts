// The onboard gyros and accelerometers compared, axis by axis: which one disagrees with the others.
import { type Buffer, GAP_MS, indexAfter, meanBefore } from "./samples";

/** As many as MAVLink has messages for (RAW_IMU, SCALED_IMU2, SCALED_IMU3). */
export const IMUS = [1, 2, 3];
export const AXES = ["X", "Y", "Z"] as const;
export type Sensor = "Gyro" | "Acc";

/** A value's id in Rust's sources.rs. */
export const imuId = (imu: number, sensor: Sensor, axis: string) => `imu${imu}${sensor}${axis}`;
export const IMU_IDS = IMUS.flatMap((n) => (["Gyro", "Acc"] as const).flatMap((s) => AXES.map((a) => imuId(n, s, a))));

/** A steady difference worth a look: about what ArduPilot's pre-arm checks allow between sensors
 *  (gyros 5 °/s; accelerometers ARMING_ACCTHRESH, 0.75 m/s² by default). */
export const LIMITS: Record<Sensor, number> = { Gyro: 5, Acc: 0.75 };

/** The numbers are averages over this long: vibration shakes every sensor differently. */
export const AVERAGE_MS = 5000;
/** The Differences graph's averaging. */
const SMOOTH_MS = 1000;

export interface Compared {
  /** Each IMU's average; null when it sends none. */
  means: (number | null)[];
  /** Each IMU's difference from the middle one ([`median`]). */
  off: (number | null)[];
  /** Between the highest and the lowest; null with fewer than two. */
  spread: number | null;
  /** The one that disagrees most (an index), when it can be told: that takes three. */
  odd: number | null;
}

/** The middle value: one bad sensor of three doesn't move it, as it would an average, so the good
 *  ones show no difference. Of two, halfway between. */
function median(values: number[]): number {
  const v = [...values].sort((a, b) => a - b);
  return (v[(v.length - 1) >> 1] + v[v.length >> 1]) / 2;
}

/** The sensors of one axis compared over the time before `at`. */
export function compare(buffers: (Buffer | undefined)[], at: number): Compared {
  const means = buffers.map((b) => meanBefore(b, at, AVERAGE_MS));
  const known = means.filter((m): m is number => m !== null);
  if (known.length < 2) return { means, off: means.map(() => null), spread: null, odd: null };
  const middle = median(known);
  const off = means.map((m) => (m === null ? null : m - middle));
  const size = off.map((d) => (d === null ? -1 : Math.abs(d)));
  const odd = known.length > 2 ? size.indexOf(Math.max(...size)) : null;
  return { means, off, spread: Math.max(...known) - Math.min(...known), odd };
}

/** Each sample from `from` on, averaged with the second before it. */
function smooth(b: Buffer, from: number): Buffer {
  const out: Buffer = { t: [], v: [] };
  let first = indexAfter(b.t, from - SMOOTH_MS);
  let sum = 0;
  for (let k = first; k < b.t.length; k++) {
    sum += b.v[k];
    while (b.t[first] <= b.t[k] - SMOOTH_MS) sum -= b.v[first++];
    if (b.t[k] < from) continue;
    out.t.push(b.t[k]);
    out.v.push(sum / (k - first + 1));
  }
  return out;
}

/** Each sensor's difference from the middle one over time, from `from` on. */
export function differences(buffers: (Buffer | undefined)[], from: number): Buffer[] {
  const all = buffers.map((b) => (b ? smooth(b, from) : { t: [], v: [] }));
  return all.map((mine, me) => {
    const out: Buffer = { t: [], v: [] };
    const others = all.filter((b, i) => i !== me && b.t.length).map((b) => ({ b, i: 0 }));
    mine.t.forEach((t, k) => {
      const values = [mine.v[k]];
      for (const o of others) {
        // Its sample nearest in time.
        while (o.i + 1 < o.b.t.length && Math.abs(o.b.t[o.i + 1] - t) <= Math.abs(o.b.t[o.i] - t)) o.i++;
        if (Math.abs(o.b.t[o.i] - t) <= GAP_MS) values.push(o.b.v[o.i]);
      }
      if (values.length < 2) return;
      out.t.push(t);
      out.v.push(mine.v[k] - median(values));
    });
    return out;
  });
}
