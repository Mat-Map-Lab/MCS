// Smooth vehicle motion for the 3D views. Telemetry arrives a few times a second (position ~4 Hz,
// attitude ~10 Hz) and the views draw every frame: between messages the pose is carried on with
// the last ground velocity (position) and body rates (attitude), at most MAX_AHEAD_MS. When a
// message arrives, the difference between what was carried on and what it says is not applied
// at once (a visible jump) but faded out over BLEND_MS.
import type { VehicleState } from "../../core/types";

export interface Pose {
  lat: number;
  lon: number;
  /** m AMSL */
  alt: number;
  /** degrees */
  roll: number;
  pitch: number;
  /** degrees, 0 = north, clockwise */
  yaw: number;
}

const BLEND_MS = 300;
/** Carry on no further than this past a message (a stalled link stops the vehicle). */
const MAX_AHEAD_MS = 1000;
const M_PER_DEG = 111_320;
const D2R = Math.PI / 180;

interface PosSample { t: number; lat: number; lon: number; alt: number; vn: number; ve: number; vd: number }
interface AttSample { t: number; roll: number; pitch: number; yaw: number; p: number; q: number; r: number }

const wrap180 = (a: number) => ((a + 540) % 360) - 180;

export class Motion {
  private pos: PosSample | null = null;
  private att: AttSample | null = null;
  /** What carrying on had reached minus the new message, faded out from `t`. */
  private posErr = { t: 0, n: 0, e: 0, u: 0 };
  private attErr = { t: 0, roll: 0, pitch: 0, yaw: 0 };

  /** Feed every vehicle state; only new position / attitude values count as messages. */
  update(v: VehicleState, now: number) {
    if (v.hasPosition && (!this.pos || v.lat !== this.pos.lat || v.lon !== this.pos.lon || v.altMsl !== this.pos.alt)) {
      const [vn, ve, vd] = v.velocityNed ?? [0, 0, 0];
      const next: PosSample = { t: now, lat: v.lat, lon: v.lon, alt: v.altMsl, vn, ve, vd };
      if (this.pos) {
        const was = this.carryPos(now);
        const cos = Math.cos(next.lat * D2R);
        this.posErr = { t: now, n: (was.lat - next.lat) * M_PER_DEG, e: (was.lon - next.lon) * M_PER_DEG * cos, u: was.alt - next.alt };
        // A jump (a new vehicle, a reposition): no fading.
        if (Math.hypot(this.posErr.n, this.posErr.e, this.posErr.u) > 500) this.posErr = { t: 0, n: 0, e: 0, u: 0 };
      }
      this.pos = next;
    }
    if (!this.att || v.roll !== this.att.roll || v.pitch !== this.att.pitch || v.yaw !== this.att.yaw) {
      const next: AttSample = { t: now, roll: v.roll, pitch: v.pitch, yaw: v.yaw, p: v.rollRate, q: v.pitchRate, r: v.yawRate };
      if (this.att) {
        const was = this.carryAtt(now);
        this.attErr = { t: now, roll: wrap180(was.roll - next.roll), pitch: was.pitch - next.pitch, yaw: wrap180(was.yaw - next.yaw) };
      }
      this.att = next;
    }
  }

  /** The pose to draw at `now`, or null before the first position. */
  at(now: number): Pose | null {
    if (!this.pos) return null;
    const p = this.carryPos(now);
    const a = this.att ? this.carryAtt(now) : { roll: 0, pitch: 0, yaw: 0 };
    const kp = fade(now - this.posErr.t), ka = fade(now - this.attErr.t);
    const cos = Math.cos(p.lat * D2R);
    return {
      lat: p.lat + (this.posErr.n * kp) / M_PER_DEG,
      lon: p.lon + (this.posErr.e * kp) / (M_PER_DEG * cos),
      alt: p.alt + this.posErr.u * kp,
      roll: a.roll + this.attErr.roll * ka,
      pitch: a.pitch + this.attErr.pitch * ka,
      yaw: (a.yaw + this.attErr.yaw * ka + 360) % 360,
    };
  }

  private carryPos(now: number) {
    const s = this.pos!;
    const dt = Math.min(Math.max(now - s.t, 0), MAX_AHEAD_MS) / 1000;
    const cos = Math.cos(s.lat * D2R);
    return { lat: s.lat + (s.vn * dt) / M_PER_DEG, lon: s.lon + (s.ve * dt) / (M_PER_DEG * cos), alt: s.alt - s.vd * dt };
  }

  /** Euler angles carried on with the body rates (p, q, r) turned into Euler rates. */
  private carryAtt(now: number) {
    const s = this.att!;
    const dt = Math.min(Math.max(now - s.t, 0), MAX_AHEAD_MS) / 1000;
    const phi = s.roll * D2R, theta = s.pitch * D2R;
    const cosT = Math.max(Math.cos(theta), 0.1);
    const qs = s.q * Math.sin(phi) + s.r * Math.cos(phi);
    return {
      roll: s.roll + (s.p + qs * Math.tan(theta)) * dt,
      pitch: s.pitch + (s.q * Math.cos(phi) - s.r * Math.sin(phi)) * dt,
      yaw: s.yaw + (qs / cosT) * dt,
    };
  }
}

/** 1 → 0 over BLEND_MS (smoothstep). */
function fade(ms: number): number {
  if (ms >= BLEND_MS || ms < 0) return 0;
  const x = ms / BLEND_MS;
  return 1 - x * x * (3 - 2 * x);
}
