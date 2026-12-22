// The mission's ground check on the PLAN map (mission/groundCheck.ts): a "!" at the lowest point of
// each leg or loiter circle that comes within the caution distance of the ground (yellow) or goes
// into it (red), the same marks the mission table puts on the waypoint's Alt. Hover: why; click:
// selects the waypoint it was drawn for (by its uid, so an edit since doesn't move the click to
// another row). Rebuilt when the marks change (a handful at most).
import { t } from "@lingui/core/macro";
import { type Map as MlMap, Marker } from "maplibre-gl";
import type { GroundMark } from "../../mission/groundCheck";
import { type LayerGroup, groupClass } from "./layerGroups";

/** A mark this close (m) to a waypoint is at it (the leg's lowest point is its end): shown as a
 *  badge on the waypoint's corner, above it, so the waypoint neither hides it nor stops being
 *  draggable by its middle. */
const AT_WAYPOINT_M = 25;
/** Where the badge sits from the waypoint's center (px): its top-right corner. */
export const BADGE_OFFSET: [number, number] = [13, -13];

/** `lat`, `lon` is at one of `items`' waypoints (AT_WAYPOINT_M; 0, 0: no position). */
export function atWaypoint(lat: number, lon: number, items: readonly { x: number; y: number }[]): boolean {
  const cos = Math.cos((lat * Math.PI) / 180);
  return items.some((it) => (it.x !== 0 || it.y !== 0) && Math.hypot(it.x - lat, (it.y - lon) * cos) * 111_320 <= AT_WAYPOINT_M);
}

export class GroundMarkers {
  private markers: Marker[] = [];
  private key = "";
  private active = true;

  /** `group`: the mission's group (layerGroups.ts), for hiding the marks with it. */
  constructor(
    private map: MlMap,
    private onSelect: (uid: number) => void,
    private group?: LayerGroup,
  ) {}

  /** Off while the PLAN map edits another list (fence, rally): shown faded, clicks pass through to
   *  the map, as the mission's own markers (MissionOverlay.setEditable). */
  setActive(active: boolean) {
    if (active === this.active) return;
    this.active = active;
    this.markers.forEach((m) => m.getElement().classList.toggle("inactive", !active));
  }

  /** Shows `marks` (by item index, in `items`' mission: its items, from the same snapshot, for
   *  their uids and where the waypoints are); `row` names an item as the table numbers it. */
  set(marks: ReadonlyMap<number, readonly GroundMark[]>, items: readonly { uid: number; x: number; y: number }[], row: (index: number) => string) {
    const shown = [...marks].flatMap(([index, ms]) =>
      ms
        .filter((m) => m.lat !== undefined && m.lon !== undefined)
        .map((m) => ({ index, uid: items[index]?.uid, ...m, lat: m.lat!, lon: m.lon!, badge: atWaypoint(m.lat!, m.lon!, items) })),
    );
    const key = JSON.stringify(shown.map((m) => [m.index, m.uid, m.level, m.lat, m.lon, m.badge, m.text, row(m.index)]));
    if (key === this.key) return;
    this.key = key;
    this.clear();
    for (const m of shown) {
      const el = document.createElement("div");
      el.className = `ground-mark ${m.level}${m.badge ? " at-waypoint" : ""}${this.active ? "" : " inactive"}${groupClass(this.group)}`;
      el.textContent = "!";
      const item = row(m.index);
      const why = m.text;
      el.title = t`Item ${item}: ${why}`;
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        if (m.uid !== undefined) this.onSelect(m.uid);
      });
      this.markers.push(new Marker({ element: el, ...(m.badge ? { offset: BADGE_OFFSET } : {}) }).setLngLat([m.lon, m.lat]).addTo(this.map));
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
