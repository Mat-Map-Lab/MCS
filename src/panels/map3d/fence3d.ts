// The selected vehicle's geofence on the 3D views (3D Flight Map, Synthetic Vision): its inclusion
// and exclusion polygons and circles as read from the vehicle (the DATA map's), draped on the
// terrain in the 2D maps' colors (fenceOverlay.ts). Flat on the ground: the fence's altitude
// limits are vehicle parameters, not part of these shapes.
import type { GeoJSONSource, Map as MlMap } from "maplibre-gl";
import { selectedSysidStore } from "../../core/telemetry";
import { fenceShapes } from "../../mission/fence";
import { vehicleListStore } from "../../mission/vehicleMission";
import { FENCE_FILL_PAINT, FENCE_LINE_PAINT, fenceFeatures } from "../map/fenceOverlay";

const SOURCE = "fence3d";
const LAYERS = [`${SOURCE}-fill`, `${SOURCE}-line`];

/** The fence items to draw: the selected vehicle's, else none. */
export function selectedFence() {
  const f = vehicleListStore("fence").get();
  return f && f.sysid === selectedSysidStore.get() ? f.mission.items : [];
}

export class Fence3d {
  private shown = true;
  private unsubs: (() => void)[] = [];

  constructor(private map: MlMap) {}

  /** Puts the layers on the map (above the terrain's, below what is added after) and follows the
   *  vehicle's fence from then on. */
  add() {
    const map = this.map;
    if (map.getSource(SOURCE)) return;
    map.addSource(SOURCE, { type: "geojson", data: fenceFeatures(fenceShapes(selectedFence())) });
    const visibility = this.shown ? "visible" : "none";
    map.addLayer({ id: LAYERS[0], type: "fill", source: SOURCE, layout: { visibility }, paint: FENCE_FILL_PAINT as never });
    map.addLayer({ id: LAYERS[1], type: "line", source: SOURCE, layout: { visibility }, paint: FENCE_LINE_PAINT as never });
    const redraw = () => (map.getSource(SOURCE) as GeoJSONSource | undefined)?.setData(fenceFeatures(fenceShapes(selectedFence())));
    this.unsubs = [vehicleListStore("fence").subscribe(redraw), selectedSysidStore.subscribe(redraw)];
  }

  setShown(on: boolean) {
    this.shown = on;
    for (const id of LAYERS) if (this.map.getLayer(id)) this.map.setLayoutProperty(id, "visibility", on ? "visible" : "none");
  }

  dispose() {
    for (const u of this.unsubs) u();
    this.unsubs = [];
  }
}
