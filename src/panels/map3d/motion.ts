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
/** Attitude is carried on only within this pitch, degrees (see carryAtt). */
const MAX_CARRY_PITCH = 80;
const D2R = Math.PI / 180;

/** `t`: when it arrived (clock ms); `vt`: the vehicle's time then (see Motion.setRate). */
interface PosSample {
  t: number;
  vt: number;
  lat: number;
  lon: number;
  alt: number;
  vn: number;
  ve: number;
  vd: number;
}
interface AttSample {
  t: number;
  vt: number;
  roll: number;
  pitch: number;
  yaw: number;
  p: number;
  q: number;
  r: number;
}

const wrap180 = (a: number) => ((a + 540) % 360) - 180;

export class Motion {
  /** How fast the vehicle's time runs against the clock: 1 live, a log's playback speed while it
   *  plays (25: 25 s of flight a second), 0 paused. Carrying on goes at this pace, and a
   *  correction fades out as fast (a sample every frame or two at 50×: a slow fade would keep
   *  the vehicle behind its track, cutting every turn). */
  private rate = 1;
  /** The vehicle's clock (ms) at clock time `t`, from when the rate last changed. */
  private clock = { t: 0, ms: 0 };
  private pos: PosSample | null = null;
  private att: AttSample | null = null;
  /** What carrying on had reached minus the new message, faded out from `t`. */
  private posErr = { t: 0, n: 0, e: 0, u: 0 };
  private attErr = { t: 0, roll: 0, pitch: 0, yaw: 0 };

  /** From `now` on, the vehicle's time runs `rate` times as fast as the clock (see `rate`). What
   *  was carried on so far stays (pausing doesn't pull the vehicle back). */
  setRate(rate: number, now: number) {
    if (rate === this.rate) return;
    this.clock = { t: now, ms: this.vehicleMs(now) };
    this.rate = Math.max(0, rate);
  }

  /** The vehicle's clock at `now` (ms). */
  private vehicleMs(now: number) {
    return this.clock.ms + (now - this.clock.t) * this.rate;
  }

  /** How far past a sample (its vehicle time `vt`) the vehicle's clock is at `now` (s), at most
   *  MAX_AHEAD_MS. */
  private ahead(vt: number, now: number) {
    return Math.min(Math.max(this.vehicleMs(now) - vt, 0), MAX_AHEAD_MS) / 1000;
  }

  /** Feed every vehicle state; only new position / velocity or attitude / rate values count as
   *  messages. */
  update(v: VehicleState, now: number) {
    const [vn, ve, vd] = v.velocityNed ?? [0, 0, 0];
    const p = this.pos;
    if (v.hasPosition && (!p || v.lat !== p.lat || v.lon !== p.lon || v.altMsl !== p.alt || vn !== p.vn || ve !== p.ve || vd !== p.vd)) {
      const next: PosSample = { t: now, vt: this.vehicleMs(now), lat: v.lat, lon: v.lon, alt: v.altMsl, vn, ve, vd };
      if (this.pos) {
        // From where the vehicle is drawn, a correction still fading included.
        const was = this.shownPos(now);
        const cos = Math.cos(next.lat * D2R);
        // East the short way round: across the antimeridian the longitudes are ~360° apart.
        this.posErr = { t: now, n: (was.lat - next.lat) * M_PER_DEG, e: wrap180(was.lon - next.lon) * M_PER_DEG * cos, u: was.alt - next.alt };
        // A jump (a new vehicle, a reposition): no fading.
        if (Math.hypot(this.posErr.n, this.posErr.e, this.posErr.u) > 500) this.posErr = { t: 0, n: 0, e: 0, u: 0 };
      }
      this.pos = next;
    }
    const a = this.att;
    if (!a || v.roll !== a.roll || v.pitch !== a.pitch || v.yaw !== a.yaw || v.rollRate !== a.p || v.pitchRate !== a.q || v.yawRate !== a.r) {
      const next: AttSample = { t: now, vt: this.vehicleMs(now), roll: v.roll, pitch: v.pitch, yaw: v.yaw, p: v.rollRate, q: v.pitchRate, r: v.yawRate };
      if (this.att) {
        const was = this.shownAtt(now);
        this.attErr = { t: now, roll: wrap180(was.roll - next.roll), pitch: was.pitch - next.pitch, yaw: wrap180(was.yaw - next.yaw) };
      }
      this.att = next;
    }
  }

  /** The pose to draw at `now`, or null before the first position. */
  at(now: number): Pose | null {
    if (!this.pos) return null;
    const a = this.att ? this.shownAtt(now) : { roll: 0, pitch: 0, yaw: 0 };
    return { ...this.shownPos(now), roll: a.roll, pitch: a.pitch, yaw: (a.yaw + 360) % 360 };
  }

  /** Where the vehicle is drawn: carried on, plus what is left of the last correction. */
  private shownPos(now: number) {
    const p = this.carryPos(now);
    const k = fade((now - this.posErr.t) * Math.max(this.rate, 1));
    const cos = Math.cos(p.lat * D2R);
    return { lat: p.lat + (this.posErr.n * k) / M_PER_DEG, lon: wrap180(p.lon + (this.posErr.e * k) / (M_PER_DEG * cos)), alt: p.alt + this.posErr.u * k };
  }

  private shownAtt(now: number) {
    const a = this.carryAtt(now);
    const k = fade((now - this.attErr.t) * Math.max(this.rate, 1));
    return { roll: a.roll + this.attErr.roll * k, pitch: a.pitch + this.attErr.pitch * k, yaw: a.yaw + this.attErr.yaw * k };
  }

  private carryPos(now: number) {
    const s = this.pos!;
    const dt = this.ahead(s.vt, now);
    const cos = Math.cos(s.lat * D2R);
    return { lat: s.lat + (s.vn * dt) / M_PER_DEG, lon: s.lon + (s.ve * dt) / (M_PER_DEG * cos), alt: s.alt - s.vd * dt };
  }

  /** Euler angles carried on with the body rates (p, q, r) turned into Euler rates. Not near
   *  straight up or down (beyond MAX_CARRY_PITCH): there roll and yaw rates grow without bound
   *  (the Euler angles' singularity), so the last message's angles are kept. */
  private carryAtt(now: number) {
    const s = this.att!;
    if (Math.abs(s.pitch) > MAX_CARRY_PITCH) return { roll: s.roll, pitch: s.pitch, yaw: s.yaw };
    const dt = this.ahead(s.vt, now);
    const phi = s.roll * D2R,
      theta = s.pitch * D2R;
    const cosT = Math.cos(theta);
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
