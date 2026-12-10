// The mission's ground check on the PLAN map (mission/groundCheck.ts): a "!" at the lowest point of
// each leg or loiter circle that comes within the caution distance of the ground (yellow) or goes
// into it (red), the same marks the mission table puts on the waypoint's Alt. Hover: why; click:
// selects the waypoint it was drawn for (by its uid, so an edit since doesn't move the click to
// another row). Rebuilt when the marks change (a handful at most).
import { type Map as MlMap, Marker } from "maplibre-gl";
import type { GroundMark } from "../../mission/groundCheck";

export class GroundMarkers {
  private markers: Marker[] = [];
  private key = "";

  constructor(private map: MlMap, private onSelect: (uid: number) => void) {}

  /** Shows `marks` (by item index, in `uids`' mission: the uid of each item, from the same
   *  snapshot); `row` names an item as the table numbers it. */
  set(marks: ReadonlyMap<number, readonly GroundMark[]>, uids: readonly number[], row: (index: number) => string) {
    const shown = [...marks].flatMap(([index, ms]) =>
      ms.filter((m) => m.lat !== undefined && m.lon !== undefined).map((m) => ({ index, uid: uids[index], ...m, lat: m.lat!, lon: m.lon! })),
    );
    const key = JSON.stringify(shown.map((m) => [m.index, m.uid, m.level, m.lat, m.lon, m.text, row(m.index)]));
    if (key === this.key) return;
    this.key = key;
    this.clear();
    for (const m of shown) {
      const el = document.createElement("div");
      el.className = `ground-mark ${m.level}`;
      el.textContent = "!";
      el.title = `Item ${row(m.index)}: ${m.text}`;
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        if (m.uid !== undefined) this.onSelect(m.uid);
      });
      this.markers.push(new Marker({ element: el }).setLngLat([m.lon, m.lat]).addTo(this.map));
    }
  }

  clear() {
    this.markers.forEach((m) => m.remove());
    this.markers = [];
  }

  remove() {
    this.clear();
    this.key = "";
  }
}
