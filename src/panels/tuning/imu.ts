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

// ArduPilot's own pre-arm rule ("Gyros inconsistent" / "Accels inconsistent"), as in its source:
// libraries/AP_Arming/AP_Arming.cpp (ins_gyros_consistent, ins_accels_consistent, ins_checks) and
// libraries/AP_InertialSensor/AP_InertialSensor.cpp (gyros_consistent, accels_consistent),
// https://github.com/ArduPilot/ardupilot. ARMING_ACCTHRESH:
// https://ardupilot.org/plane/docs/parameters.html#arming-accthresh
// Each sample (not an average) of every IMU is compared with the primary one's as a vector:
// gyros within 5 °/s; accelerometers within ARMING_ACCTHRESH (0.75 m/s² by default), three times
// that for the third IMU, the Z part of the difference halved. A failure holds for 10 s: the check
// passes only once every sample has agreed for that long. The MAVLink IMU messages carry the
// values it compares (ins.get_gyro(i) / get_accel(i): rotated, calibrated, filtered).

/** How long every sample must agree before the check passes (AP_ARMING_IMU_CONSISTENCY_CHECK_TIME_MS). */
export const CONSISTENT_MS = 10_000;
/** ARMING_ACCTHRESH's default, m/s². */
export const ACC_THRESH_DEFAULT = 0.75;
/** The gyro limit, °/s: fixed in ArduPilot, no parameter. */
const GYRO_LIMIT = 5;

/** ArduPilot's limit for IMU `index` (0 = IMU 1). */
export function checkLimit(sensor: Sensor, index: number, accThresh: number): number {
  if (sensor === "Gyro") return GYRO_LIMIT;
  return index >= 2 ? accThresh * 3 : accThresh;
}

/** The IMU ArduPilot compares the others with: its first usable one, which this takes to be the
 *  first that sends (MAVLink doesn't say; it is IMU 1 unless that one fails or INS_USE is 0). */
export function primaryOf(axes: (Buffer | undefined)[][]): number | null {
  const i = axes[0].findIndex((b) => !!b?.t.length);
  return i < 0 ? null : i;
}

/** The index of the sample in `b` nearest `t`, starting the search at `from` (times ascend). */
function nearest(b: Buffer, t: number, from: number): number {
  let i = from;
  while (i + 1 < b.t.length && Math.abs(b.t[i + 1] - t) <= Math.abs(b.t[i] - t)) i++;
  return i;
}

/** Each IMU's difference from the primary over time, sample by sample, from `from` on, the length
 *  ArduPilot measures (Z halved for accelerometers). `axes[a][i]`: axis `a` of IMU `i`; the primary
 *  and an IMU with no samples get none. */
export function checkDifferences(axes: (Buffer | undefined)[][], sensor: Sensor, from: number): Buffer[] {
  const primary = primaryOf(axes);
  return IMUS.map((_, me) => {
    const out: Buffer = { t: [], v: [] };
    const mine = axes.map((a) => a[me]);
    if (primary === null || me === primary || mine.some((b) => !b?.t.length)) return out;
    const theirs = axes.map((a) => a[primary]!);
    const at = [0, 0, 0];
    const x = mine[0]!;
    for (let k = indexAfter(x.t, from - 1); k < x.t.length; k++) {
      const t = x.t[k];
      let sum = 0;
      let ok = true;
      for (let a = 0; a < 3; a++) {
        const own = mine[a]!;
        // The three axes come in one message, so they share their times; the primary's are its own.
        const j = own.t[k] === t ? k : nearest(own, t, Math.max(0, indexAfter(own.t, t) - 1));
        at[a] = nearest(theirs[a], t, at[a]);
        if (Math.abs(own.t[j] - t) > GAP_MS || Math.abs(theirs[a].t[at[a]] - t) > GAP_MS) ok = false;
        let d = own.v[j] - theirs[a].v[at[a]];
        if (sensor === "Acc" && a === 2) d *= 0.5;
        sum += d * d;
      }
      if (!ok) continue;
      out.t.push(t);
      out.v.push(Math.sqrt(sum));
    }
    return out;
  });
}

/** Each sample's difference from the primary on one axis, from `from` on (the primary: zero). */
export function axisFromPrimary(buffers: (Buffer | undefined)[], primary: number | null, from: number): Buffer[] {
  const theirs = primary === null ? undefined : buffers[primary];
  return buffers.map((mine) => {
    const out: Buffer = { t: [], v: [] };
    if (!mine || !theirs?.t.length) return out;
    let j = 0;
    for (let k = indexAfter(mine.t, from - 1); k < mine.t.length; k++) {
      const t = mine.t[k];
      j = nearest(theirs, t, j);
      if (Math.abs(theirs.t[j] - t) > GAP_MS) continue;
      out.t.push(t);
      out.v.push(mine.v[k] - theirs.v[j]);
    }
    return out;
  });
}

export interface CheckResult {
  /** Each IMU's largest difference in the 10 s before the moment; null: not compared. */
  peak: (number | null)[];
  /** Each IMU's limit. */
  limit: number[];
  /** ArduPilot would report this sensor inconsistent at the moment. */
  failing: boolean;
  /** While failing: ms until it passes if every sample agrees from now on. */
  passesIn: number;
}

/** What ArduPilot's check says at `at`, from `checkDifferences` (which must reach 10 s back). */
export function checkAt(diffs: Buffer[], sensor: Sensor, accThresh: number, at: number): CheckResult {
  const limit = IMUS.map((_, i) => checkLimit(sensor, i, accThresh));
  let lastFail = -Infinity;
  const peak = diffs.map((b, i) => {
    if (!b.t.length) return null;
    let most: number | null = null;
    for (let k = indexAfter(b.t, at - CONSISTENT_MS); k < b.t.length && b.t[k] <= at; k++) {
      most = Math.max(most ?? 0, b.v[k]);
      if (b.v[k] > limit[i]) lastFail = Math.max(lastFail, b.t[k]);
    }
    return most;
  });
  const failing = lastFail > -Infinity;
  return { peak, limit, failing, passesIn: failing ? CONSISTENT_MS - (at - lastFail) : 0 };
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
