// The live graphs' samples in the web demo (DATA > Data Graph, Gyro / Accel): what Rust's graphs.rs
// does, from the pretend plane's 10 snapshots a second, with sensor values made up round how it flies.
import type { GraphRequest, GraphSamples, VehicleState } from "../core/types";
import type { DemoPlane } from "./vehicle";

const HISTORY_MS = 10 * 60_000;
const G = 9.81;
const noise = (size: number) => (Math.random() - 0.5) * 2 * size;

/** What each made-up IMU reads wrong: the third one's X gyro is off, for something to see. */
const IMUS = [
  { gyro: [0.1, -0.05, 0.08], acc: [0.02, -0.03, 0.05] },
  { gyro: [-0.08, 0.1, -0.04], acc: [-0.04, 0.02, -0.06] },
  { gyro: [6, 0.15, 0.1], acc: [0.05, 0.06, 0.1] },
];

/** The sensor and control values the snapshot doesn't have, by source id. */
export class DemoSensors {
  private last: { roll: number; pitch: number; yaw: number } | null = null;

  values(p: DemoPlane, v: VehicleState, dt: number): Record<string, number> {
    const now = { roll: p.roll, pitch: p.pitch, yaw: p.heading };
    const was = this.last ?? now;
    this.last = now;
    const rate = (to: number, from: number) => (dt > 0 ? (((to - from + 540) % 360) - 180) / dt : 0);
    const gyro = [rate(now.roll, was.roll), rate(now.pitch, was.pitch), rate(now.yaw, was.yaw)];
    const rad = Math.PI / 180;
    const acc = [G * Math.sin(p.pitch * rad), 0, (-G * Math.cos(p.pitch * rad)) / Math.cos(p.roll * rad)];
    const shake = p.throttle / 100;
    const out: Record<string, number> = {
      navRoll: p.demanded.roll,
      navPitch: p.demanded.pitch,
      rollRate: gyro[0] + noise(0.3),
      pitchRate: gyro[1] + noise(0.3),
      yawRate: gyro[2] + noise(0.3),
      vibeX: v.vibration?.x ?? 0,
      vibeY: v.vibration?.y ?? 0,
      vibeZ: v.vibration?.z ?? 0,
    };
    if (p.commanded) Object.assign(out, { targetAlt: p.commanded.alt - p.home.alt, targetAirspeed: p.commanded.speed });
    v.servoOutputs.forEach((pwm, i) => {
      if (pwm) out[`servo${i + 1}`] = pwm;
    });
    IMUS.forEach((imu, n) =>
      ["X", "Y", "Z"].forEach((axis, i) => {
        out[`imu${n + 1}Gyro${axis}`] = gyro[i] + imu.gyro[i] + noise(0.2 + 0.4 * shake);
        out[`imu${n + 1}Acc${axis}`] = acc[i] + imu.acc[i] + noise(0.05 + 0.4 * shake);
      }),
    );
    return out;
  }
}

/** Each value's samples from the first time it is asked for. */
export class DemoGraphs {
  private series = new Map<string, { n: number; t: number; v: number }[]>();
  private n = 0;
  private epoch = 1;

  record(now: number, values: Record<string, unknown>) {
    this.n++;
    for (const [id, samples] of this.series) {
      const v = values[id];
      if (typeof v === "number") samples.push({ n: this.n, t: now, v });
      if (samples.length && samples[0].t < now - HISTORY_MS) samples.shift();
    }
  }

  read(now: number, { ids, after }: GraphRequest): GraphSamples {
    const series = ids.map((id) => {
      if (!this.series.has(id)) this.series.set(id, []);
      const fresh = this.series.get(id)!.filter((s) => s.n > after);
      return { t: fresh.map((s) => s.t), v: fresh.map((s) => s.v) };
    });
    return { epoch: this.epoch, now, next: this.n, series };
  }

  /** Another connection: what came before is gone. */
  clear() {
    this.series.clear();
    this.epoch++;
  }
}
