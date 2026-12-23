// DATA map: a green pin where each vehicle was sent with "Fly To Here" (its guided target) and,
// when the vehicle's loiter radius is known (WP_LOITER_RAD on planes, LOIT_RADIUS on rovers,
// from its parameter list), a dashed green circle of that radius around it: where it will circle,
// with chevrons showing which way a plane flies it.
// In the Flight Map's 3D view too, on the ground there (`under`: below the 3D drawing).
// Shown while the vehicle stays in Guided (guidedTarget.ts).
import { t } from "@lingui/core/macro";
import { type GeoJSONSource, type Map as MlMap, Marker } from "maplibre-gl";
import type { Feature } from "geojson";
import { paramStore } from "../../vehicle/paramStore";
import { formatPosition, subscribeCoordFormat } from "../../core/coords";
import { ALT_FRAMES } from "../../mission/catalog";
import { circleRing } from "../../mission/radii";
import { type GuidedTarget, guidedLoiterDirection, guidedLoiterRadius, guidedTargetStore } from "./guidedTarget";
import { addLoiterChevrons } from "./loiterChevrons";
import { onStyleReady } from "./styleReady";

/** Same green as the mission's current waypoint. */
export const GUIDED_COLOR = "#30d158";
const SOURCE = "guided-target";

const PIN_SVG =
  `<svg width="26" height="36" viewBox="0 0 26 36" aria-hidden="true">` +
  `<path d="M13 1C6.4 1 1 6.3 1 12.8 1 21.6 13 35 13 35s12-13.4 12-22.2C25 6.3 19.6 1 13 1z" fill="${GUIDED_COLOR}" stroke="#0b2e14" stroke-width="1.5"/>` +
  `<circle cx="13" cy="13" r="4.5" fill="#0b2e14"/></svg>`;

function pinTitle(target: GuidedTarget, radius: number | null): string {
  const frameId = target.frame;
  const frame = ALT_FRAMES.find((f) => f.id === frameId)?.label ?? t`frame ${frameId}`;
  const sysid = target.sysid;
  const position = formatPosition(target.lat, target.lon);
  const alt = Math.round(target.alt);
  const loiter = radius === null ? 0 : Math.round(radius);
  return radius !== null
    ? t`Guided target (system ${sysid}): ${position} at ${alt} m (${frame}); loiter radius ${loiter} m`
    : t`Guided target (system ${sysid}): ${position} at ${alt} m (${frame})`;
}

export class GuidedTargetOverlay {
  private pins = new Map<number, Marker>();
  private ready = false;
  private unsubs: (() => void)[];

  /** `under`: the layer its circles are drawn below (default: on top). */
  constructor(
    private map: MlMap,
    under?: string,
  ) {
    this.unsubs = [guidedTargetStore.subscribe(() => this.draw()), paramStore.subscribe(() => this.draw()), subscribeCoordFormat(() => this.draw())];
    this.unsubs.push(
      onStyleReady(map, () => {
        if (!map.getSource(SOURCE)) {
          map.addSource(SOURCE, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
          map.addLayer({
            id: SOURCE,
            type: "line",
            source: SOURCE,
            paint: { "line-color": GUIDED_COLOR, "line-width": 2, "line-dasharray": [3, 2], "line-opacity": 0.95 },
          });
        }
        addLoiterChevrons(map, { id: `${SOURCE}-dir`, source: SOURCE, color: GUIDED_COLOR, filter: ["has", "direction"] });
        if (under && map.getLayer(under)) for (const l of [SOURCE, `${SOURCE}-dir`]) map.moveLayer(l, under);
        this.ready = true;
        this.draw();
      }),
    );
    this.draw();
  }

  private draw() {
    const targets = guidedTargetStore.get();
    const circles: Feature[] = [];
    for (const [sysid, pin] of this.pins) {
      if (!targets.has(sysid)) {
        pin.remove();
        this.pins.delete(sysid);
      }
    }
    for (const t of targets.values()) {
      const radius = guidedLoiterRadius(t.sysid);
      let pin = this.pins.get(t.sysid);
      if (!pin) {
        const el = document.createElement("div");
        el.className = "map-guided-pin";
        el.innerHTML = PIN_SVG;
        // Position first: addTo() places the marker straight away.
        pin = new Marker({ element: el, anchor: "bottom" }).setLngLat([t.lon, t.lat]).addTo(this.map);
        this.pins.set(t.sysid, pin);
      }
      pin.setLngLat([t.lon, t.lat]);
      pin.getElement().title = pinTitle(t, radius);
      if (radius !== null) {
        const direction = guidedLoiterDirection(t.sysid);
        circles.push({
          type: "Feature",
          properties: { sysid: t.sysid, ...(direction ? { direction } : {}) },
          geometry: { type: "LineString", coordinates: circleRing(t.lat, t.lon, radius, direction ?? "cw") },
        });
      }
    }
    if (this.ready) (this.map.getSource(SOURCE) as GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features: circles });
  }

  remove() {
    this.unsubs.forEach((u) => u());
    this.pins.forEach((p) => p.remove());
    this.pins.clear();
    if (this.map.getLayer(`${SOURCE}-dir`)) this.map.removeLayer(`${SOURCE}-dir`);
    if (this.map.getLayer(SOURCE)) this.map.removeLayer(SOURCE);
    if (this.map.getSource(SOURCE)) this.map.removeSource(SOURCE);
  }
}
