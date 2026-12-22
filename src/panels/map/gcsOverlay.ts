// The plan's ground stations (mission/gcs.ts) on the PLAN map: a tag per placed point, in its
// color, dragged to move it while PLAN is in GCS mode. Home's station is home's marker.
// Framework-free.
import { t } from "@lingui/core/macro";
import { type Map as MlMap, Marker } from "maplibre-gl";
import type { GcsPoint } from "../../mission/gcs";

export class GcsOverlay {
  private markers = new Map<number, { marker: Marker; el: HTMLDivElement }>();
  private editable: boolean;

  constructor(
    private map: MlMap,
    private opts: { editable: boolean; onMove: (id: number, lat: number, lon: number) => void },
  ) {
    this.editable = opts.editable;
  }

  setEditable(on: boolean) {
    this.editable = on;
    for (const { marker, el } of this.markers.values()) {
      marker.setDraggable(on);
      el.classList.toggle("inactive", !on);
    }
  }

  update(points: readonly GcsPoint[]) {
    const ids = new Set(points.map((p) => p.id));
    for (const [id, m] of this.markers) {
      if (ids.has(id)) continue;
      m.marker.remove();
      this.markers.delete(id);
    }
    for (const p of points) {
      let m = this.markers.get(p.id);
      if (!m) {
        const el = document.createElement("div");
        el.classList.add("gcs-plan-marker");
        const marker = new Marker({ element: el, draggable: this.editable, anchor: "bottom" }).setLngLat([p.lon, p.lat]).addTo(this.map);
        // Moved once, where it was let go (the 3D map's check waits for the plan to settle anyway).
        marker.on("dragend", () => {
          const at = marker.getLngLat();
          this.opts.onMove(p.id, at.lat, at.lng);
        });
        m = { marker, el };
        this.markers.set(p.id, m);
      }
      // Toggled, never set whole: MapLibre's own classes (maplibregl-marker) place the marker.
      m.el.classList.toggle("inactive", !this.editable);
      m.el.classList.toggle("off", !p.enabled);
      m.el.textContent = p.name;
      m.el.style.borderColor = p.color;
      const name = p.name;
      m.el.title = p.enabled
        ? this.editable
          ? t`${name}: a ground station (Antenna LOS); drag to move it`
          : t`${name}: a ground station (Antenna LOS); MISSION > GCS edits it`
        : this.editable
          ? t`${name}: a ground station (Antenna LOS), not checked; drag to move it`
          : t`${name}: a ground station (Antenna LOS), not checked; MISSION > GCS edits it`;
      m.marker.setLngLat([p.lon, p.lat]);
    }
  }

  remove() {
    this.markers.forEach((m) => m.marker.remove());
    this.markers.clear();
  }
}
