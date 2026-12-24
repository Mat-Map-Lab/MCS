// Smoothing of what the HUD draws, as the maps smooth the vehicle (map/motion.ts): each new value
// is faded in over about BLEND_MS rather than jumped to.
// - The flight path marker (on a live link, if SETTINGS > General > Motion smoothing is on; while a
//   log plays, if "Smooth playback" is ticked): its velocity comes a few times a second and is noisy. What is smoothed is where the
//   vehicle goes against where it points (the drift, course - heading) and the flight path angle,
//   so the marker stays with the horizon and pitch ladder.
// - The attitude (roll, pitch, heading; only while a log plays, if "Smooth playback" is ticked: a
//   log, a DataFlash one most of all, has it 10 times a second, which steps). Never on a live
//   link: it would lag the real vehicle by about TAU_MS.
import type { FlightPath } from "../../core/generated";

/** About 95% of a change is shown after this long (three time constants). */
export const BLEND_MS = 300;
const TAU_MS = BLEND_MS / 3;
/** Closer than this (degrees) counts as there: no more frames needed. */
const SETTLED_DEG = 0.01;

const wrap180 = (a: number) => ((((a + 180) % 360) + 360) % 360) - 180;
const wrap360 = (a: number) => ((a % 360) + 360) % 360;

/** How much of the way to go in a frame `dt` ms long, with the vehicle's time running `rate`
 *  times as fast (a log's playback speed; paused or live: 1), so a fast replay fades as fast. */
const step = (dt: number, rate: number) => 1 - Math.exp(-(Math.max(0, dt) * Math.max(1, rate)) / TAU_MS);

export class FlightPathSmoother {
  private drift = 0;
  private angle = 0;
  private t = 0;
  private shown = false;
  /** Still moving toward the latest value: draw another frame. */
  settling = false;

  /** The next one is shown at once. */
  reset() {
    this.shown = false;
    this.settling = false;
  }

  /** The flight path to draw at `now` (ms) whose latest is `target` (null: none, and the next one
   *  is shown at once), for a vehicle at `heading` (degrees, as the target goes with). Its course
   *  is given against `drawHeading`: the heading the HUD draws, when that one is smoothed too. */
  update(target: FlightPath | null | undefined, heading: number, now: number, rate = 1, drawHeading = heading): FlightPath | null {
    if (!target) {
      this.reset();
      return null;
    }
    const drift = wrap180(target.course - heading);
    if (!this.shown) {
      this.shown = true;
      this.drift = drift;
      this.angle = target.angle;
    } else {
      const k = step(now - this.t, rate);
      this.drift = wrap180(this.drift + wrap180(drift - this.drift) * k);
      this.angle += (target.angle - this.angle) * k;
    }
    this.t = now;
    this.settling = Math.abs(wrap180(drift - this.drift)) > SETTLED_DEG || Math.abs(target.angle - this.angle) > SETTLED_DEG;
    return { ...target, course: wrap360(drawHeading + this.drift), angle: this.angle };
  }
}

export interface Attitude {
  /** degrees */
  roll: number;
  pitch: number;
  /** degrees, 0-360 */
  heading: number;
}

export class AttitudeSmoother {
  private att: Attitude | null = null;
  private t = 0;
  /** Still moving toward the latest value: draw another frame. */
  settling = false;

  /** The next one is shown at once. */
  reset() {
    this.att = null;
    this.settling = false;
  }

  /** The attitude to draw at `now` (ms) whose latest is `target`; `rate` as for the marker. */
  update(target: Attitude, now: number, rate = 1): Attitude {
    const a = this.att;
    if (!a) {
      this.att = { ...target };
    } else {
      const k = step(now - this.t, rate);
      a.roll = wrap180(a.roll + wrap180(target.roll - a.roll) * k);
      a.pitch += (target.pitch - a.pitch) * k;
      a.heading = wrap360(a.heading + wrap180(target.heading - a.heading) * k);
    }
    this.t = now;
    const s = this.att!;
    this.settling =
      Math.abs(wrap180(target.roll - s.roll)) > SETTLED_DEG ||
      Math.abs(target.pitch - s.pitch) > SETTLED_DEG ||
      Math.abs(wrap180(target.heading - s.heading)) > SETTLED_DEG;
    return { ...s };
  }
}
