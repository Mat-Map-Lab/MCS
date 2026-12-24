// The Expected path on the 2D map, Flight and Plan modes: what an ArduPlane aircraft will fly of
// the mission, estimated from its parameters (map3d/expectedPath.ts, the 3D view's; one switch per
// Map tab for both). Flight: the selected vehicle's mission. Plan: the plan, followed as it is
// edited.
import { useEffect, useMemo, useRef, useState } from "react";
import { type GeoJSONSource, type Map as MlMap, Marker } from "maplibre-gl";
import { useStore } from "../../core/store";
import { selectedSysidStore } from "../../core/telemetry";
import { type Units, useUnits } from "../../core/units";
import { catalogStore } from "../../mission/catalog";
import { useFallbackValues } from "../../mission/fallbacks";
import { type LonLat, splitAntimeridian } from "../../mission/greatCircle";
import { usePlanFamily } from "../../mission/planStore";
import { vehicleListStore, vehicleMissionStore } from "../../mission/vehicleMission";
import { LOS_CSS } from "../map3d/antennaLos";
import { type TightLoiter, useExpectedPath, useExpectedPathOff } from "../map3d/expectedPath";
import { EXPECTED_CSS, EXPECTED_KEY, ExpectedPathToggle, tightLabel } from "../map3d/expectedPathUi";
import { missionRoute, useVehicleHome } from "../map3d/missionRoute";
import { PLAN_MS, usePlanShown } from "../map3d/planView";
import type { Point3 } from "../map3d/scene3d";
import { usePanelSetting } from "../instances";
import { CASING, CASING_OPACITY, CASING_PX } from "./missionColors";
import { onStyleReady } from "./styleReady";

const ID = "expected-path";
const LINE_PX = 2.5;

/** The path's line and the labels of the loiters too tight to fly. */
export class ExpectedPathOverlay {
  private markers: Marker[] = [];
  private lines: Point3[][] = [];
  private ready = false;
  private cancelReady: () => void;

  constructor(private map: MlMap) {
    this.cancelReady = onStyleReady(map, () => {
      if (!map.getSource(ID)) {
        map.addSource(ID, { type: "geojson", data: { type: "FeatureCollection", features: [] } });
        // Under what was flown, as in 3D.
        const under = map.getLayer("track") ? "track" : undefined;
        const line = (id: string, color: string, width: number, opacity: number) =>
          map.addLayer(
            {
              id,
              type: "line",
              source: ID,
              paint: { "line-color": color, "line-width": width, "line-opacity": opacity },
              layout: { "line-join": "round", "line-cap": "round" },
            },
            under,
          );
        line(`${ID}-casing`, CASING, LINE_PX + CASING_PX, CASING_OPACITY);
        line(ID, EXPECTED_CSS, LINE_PX, 0.95);
      }
      this.ready = true;
      this.draw();
    });
  }

  setLines(lines: Point3[][]) {
    this.lines = lines;
    this.draw();
  }

  setTight(tight: readonly TightLoiter[], units: Units) {
    this.markers.forEach((m) => m.remove());
    this.markers = tight.map((l) => {
      const { text, title } = tightLabel(l, units);
      const el = this.map.getContainer().ownerDocument.createElement("div");
      el.className = "wp-marker los-time";
      el.style.borderColor = LOS_CSS.blocked; // as in 3D
      el.textContent = text;
      el.title = title;
      // Above the loiter's own numbered marker.
      return new Marker({ element: el, anchor: "bottom", offset: [0, -15] }).setLngLat([l.at[0], l.at[1]]).addTo(this.map);
    });
  }

  private draw() {
    if (!this.ready) return;
    (this.map.getSource(ID) as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: this.lines.map((l) => ({
        type: "Feature",
        properties: {},
        geometry: { type: "MultiLineString", coordinates: splitAntimeridian(l.map(([lon, lat]): LonLat => [lon, lat])) },
      })),
    });
  }

  remove() {
    this.cancelReady();
    this.ready = false;
    this.markers.forEach((m) => m.remove());
    this.markers = [];
    for (const id of [ID, `${ID}-casing`]) if (this.map.getLayer(id)) this.map.removeLayer(id);
    if (this.map.getSource(ID)) this.map.removeSource(ID);
  }
}

/** Draws it on `map` while the tab's switch is on. */
export function ExpectedPathLayer({ map, mode }: { map: MlMap; mode: "flight" | "plan" }) {
  const [on] = usePanelSetting<boolean>(EXPECTED_KEY, false);
  // One render later: a child's effects run before its parent's, and the mode's own layers (the
  // mission, the track) must be on the map first, for this line to go over the mission's.
  const [modeDrawn, setModeDrawn] = useState(false);
  useEffect(() => setModeDrawn(true), []);
  return on && modeDrawn ? <Shown map={map} mode={mode} /> : null;
}

function Shown({ map, mode }: { map: MlMap; mode: "flight" | "plan" }) {
  const units = useUnits();
  const { family } = usePlanFamily();
  const fallbacks = useFallbackValues(family);
  const catalog = useStore(catalogStore);
  const vehicleHome = useVehicleHome();
  const selected = useStore(selectedSysidStore);
  const vm = useStore(vehicleMissionStore);
  const vr = useStore(vehicleListStore("rally"));
  const plan = usePlanShown(mode === "plan", PLAN_MS);
  const mission = mode === "plan" ? (plan?.mission ?? null) : vm && vm.sysid === selected ? vm.mission : null;
  const rally = mode === "plan" ? (plan?.rally ?? null) : vr && vr.sysid === selected ? vr.mission.items : null;
  const route = useMemo(
    () => missionRoute(mission, vehicleHome, family, fallbacks, rally),
    // `catalog`: the columns missionRadii reads.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [mission, vehicleHome, family, fallbacks, rally, catalog],
  );
  const { lines, tight } = useExpectedPath(true, family, selected, route);

  const overlay = useRef<ExpectedPathOverlay | null>(null);
  useEffect(() => {
    const o = new ExpectedPathOverlay(map);
    overlay.current = o;
    return () => {
      o.remove();
      overlay.current = null;
    };
  }, [map]);
  useEffect(() => overlay.current?.setLines(lines), [map, lines]);
  useEffect(() => overlay.current?.setTight(tight, units), [map, tight, units]);
  return null;
}

/** Its switch in the 2D map's Layers. */
export function ExpectedPathSwitch() {
  const [on, setOn] = usePanelSetting<boolean>(EXPECTED_KEY, false);
  const { family } = usePlanFamily();
  const off = useExpectedPathOff(family, useStore(selectedSysidStore));
  return <ExpectedPathToggle on={on} onChange={setOn} off={off} />;
}
