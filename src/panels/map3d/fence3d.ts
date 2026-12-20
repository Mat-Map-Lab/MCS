// The selected vehicle's geofence on the 3D views (3D Flight Map, Synthetic Vision), or the plan's
// on a 3D Flight Map with no vehicle: its inclusion
// and exclusion polygons and circles as read from the vehicle (the DATA map's), draped on the
// terrain in the 2D maps' colors (fenceOverlay.ts). Flat on the ground: the fence's altitude
// limits are vehicle parameters, not part of these shapes.
import type { GeoJSONSource, Map as MlMap } from "maplibre-gl";
import { linkStore, selectedSysidStore } from "../../core/telemetry";
import { fenceShapes } from "../../mission/fence";
import { fenceStore } from "../../mission/planStore";
import { vehicleListStore } from "../../mission/vehicleMission";
import { FENCE_FILL_PAINT, FENCE_LINE_PAINT, fenceFeatures } from "../map/fenceOverlay";

const SOURCE = "fence3d";
const LAYERS = [`${SOURCE}-fill`, `${SOURCE}-line`];

/** No vehicle is shown (nor a log that plays): a 3D Flight Map shows the plan. */
export const noVehicle = () => selectedSysidStore.get() === null && !linkStore.get().playback;

/** The fence items to draw: the selected vehicle's, else none; with `plan`, the plan's while there
 *  is no vehicle. */
export function selectedFence(plan = false) {
  if (plan && noVehicle()) return fenceStore.get().items;
  const f = vehicleListStore("fence").get();
  return f && f.sysid === selectedSysidStore.get() ? f.mission.items : [];
}

export class Fence3d {
  private shown = true;
  private unsubs: (() => void)[] = [];

  /** `plan`: the plan's fence while there is no vehicle. */
  constructor(
    private map: MlMap,
    private plan = false,
  ) {}

  /** Puts the layers on the map (above the terrain's, below what is added after) and follows the
   *  vehicle's fence from then on. */
  add() {
    const map = this.map;
    if (map.getSource(SOURCE)) return;
    map.addSource(SOURCE, { type: "geojson", data: fenceFeatures(fenceShapes(selectedFence(this.plan))) });
    const visibility = this.shown ? "visible" : "none";
    map.addLayer({ id: LAYERS[0], type: "fill", source: SOURCE, layout: { visibility }, paint: FENCE_FILL_PAINT as never });
    map.addLayer({ id: LAYERS[1], type: "line", source: SOURCE, layout: { visibility }, paint: FENCE_LINE_PAINT as never });
    const redraw = () => (map.getSource(SOURCE) as GeoJSONSource | undefined)?.setData(fenceFeatures(fenceShapes(selectedFence(this.plan))));
    this.unsubs = [vehicleListStore("fence").subscribe(redraw), selectedSysidStore.subscribe(redraw)];
    if (this.plan)
      this.unsubs.push(
        fenceStore.subscribe(() => noVehicle() && redraw()),
        linkStore.subscribe(redraw),
      );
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
