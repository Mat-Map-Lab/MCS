// Which vehicle the 3D Flight Map's motion and trail are of (link and system id), and which
// telemetry snapshots are that vehicle's. Another vehicle or link, or none (disconnected), starts
// over; a snapshot that arrived before a link change is the old link's and is not fed to the new
// one (the link's status can change before its first telemetry), even when the new vehicle has
// the same system id.
import type { VehicleState } from "../../core/types";

export class VehicleFeed {
  private id: string | null = null;
  /** The last snapshot seen. */
  private last: VehicleState | null = null;
  /** A snapshot from before the change: skipped until a new one comes. */
  private stale: VehicleState | null = null;

  /** The snapshot to feed now (null: none), after calling `onReset` when the vehicle or link
   *  changed from one being followed. */
  next(v: VehicleState | null, link: number, onReset: () => void): VehicleState | null {
    const id = v ? `${link}/${v.sysid}` : null;
    if (id !== this.id) {
      if (this.id !== null) {
        onReset();
        if (v && v === this.last) this.stale = v;
      }
      this.id = id;
    }
    this.last = v;
    if (!v || v === this.stale) return null;
    this.stale = null;
    return v;
  }
}
