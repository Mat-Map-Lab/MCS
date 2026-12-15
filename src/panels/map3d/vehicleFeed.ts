// Which vehicle the 3D Flight Map's motion and trail are of (link and system id), and which
// telemetry snapshots are that vehicle's. Another vehicle or link, or none (disconnected), starts
// over. A snapshot that arrived before a link change is the old link's: none of its vehicles is
// fed to the new link (the link's status can change before its first telemetry), even one with
// the same system id or one selected after the change.
import type { VehicleState } from "../../core/types";

export class VehicleFeed {
  private id: string | null = null;
  private link: number | null = null;
  /** The last telemetry snapshot seen (all vehicles). */
  private lastSnap: object | null = null;
  /** The snapshot current at a link change: skipped until a new one comes. */
  private stale: object | null = null;

  /** The vehicle state to feed now (null: none), after calling `onReset` when the vehicle or link
   *  changed from one being followed. `snap` is the telemetry snapshot `v` comes from. */
  next(v: VehicleState | null, link: number, snap: object, onReset: () => void): VehicleState | null {
    if (this.link !== null && link !== this.link && snap === this.lastSnap) this.stale = snap;
    const id = v ? `${link}/${v.sysid}` : null;
    if (id !== this.id) {
      if (this.id !== null) onReset();
      this.id = id;
    }
    this.link = link;
    this.lastSnap = snap;
    if (!v || snap === this.stale) return null;
    this.stale = null;
    return v;
  }
}
