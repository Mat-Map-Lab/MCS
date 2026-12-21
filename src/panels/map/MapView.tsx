// One map for every job (mapModes.ts). MapView makes the MapLibre map once and runs the mode it is
// in on it: Flight (FlightMode.tsx), Plan (plan/PlanMode.tsx) or Start position (sim/SimMode.tsx).
// A mode adds its own layers, markers and controls and takes them off again when the map leaves
// it, so switching keeps the map, its view, map type and overlay.
//  - Each Map tab opens in its own mode (its tab settings: the tab's right-click menu,
//    MapTabSettings); in Flight, "Edit plan" switches to Plan until Done (not saved: a restart
//    opens in Flight). A map in Plan mode is framed, so a planning map is never taken for a flying one.
//  - In Plan mode with the vehicle armed, a warning stays on the map.
import { type ReactNode, useEffect, useRef, useState } from "react";
import type { Map as MlMap } from "maplibre-gl";
import { lazyRetry } from "../../core/lazyRetry";
import { useStoreValue } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { usePanelKey, usePanelSetting } from "../instances";
import { createBaseMap, useMapTypeSync } from "./baseMap";
import { FlightMode } from "./FlightMode";
import { IconWaypoint, ToolButton } from "./MapControls";
import { markPlanning } from "../../shell/planShortcuts";
import { MAP_KEYS, type MapMode } from "./mapModes";
import "./mapView.css";

// Plan and Start position load when a map first shows them (the Flight Map is on the first screen).
const PlanMode = lazyRetry(() => import("../plan/PlanMode").then((m) => m.PlanMode)).component;
const SimMode = lazyRetry(() => import("../sim/SimMode").then((m) => m.SimMode)).component;

/** What the map adds to a mode's controls: tools first in its Tools column, and a section at the
 *  top of its Layers panel. */
export interface ModeChrome {
  tools?: ReactNode;
  layersTop?: ReactNode;
}

/** The Map panel: the mode its tab opens in (mapModes.ts). */
export function MapPanel() {
  const containerRef = useRef<HTMLDivElement>(null);
  const [map, setMap] = useState<MlMap | null>(null);
  // Every setting per tab (each Map tab is a copy: panels/instances).
  const viewKey = usePanelKey(MAP_KEYS.view);
  const typeKey = usePanelKey(MAP_KEYS.type);

  // The mode the tab opens in, or Plan while "Edit plan" is on.
  const [openMode] = usePanelSetting<MapMode>(MAP_KEYS.mode, "flight");
  const [editing, setEditing] = useState(false);
  // A new mode from the tab settings ends an Edit plan.
  useEffect(() => setEditing(false), [openMode]);
  const mode: MapMode = editing && openMode === "flight" ? "plan" : openMode;
  const armed = useStoreValue(vehicleStore, (v) => !!v?.armed);

  useMapTypeSync(map, typeKey);

  // The map, once; it starts at its saved view (a new copy where the first one is).
  useEffect(() => {
    const m = createBaseMap(containerRef.current!, viewKey, { typeKey, startViewKey: MAP_KEYS.view });
    setMap(m);
    return () => m.remove();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Planning shortcuts (Ctrl+Z, Delete…) while a map in Plan mode is shown.
  useEffect(() => {
    const el = containerRef.current;
    if (mode !== "plan" || !el) return;
    return markPlanning(el);
  }, [mode]);

  // Framed while a Flight map is switched to Plan (Edit plan); a tab that opens in Plan is plainly a
  // planning map.
  const planningFrame = editing && mode === "plan";
  const chrome: ModeChrome = {
    tools:
      mode === "flight" ? (
        <ToolButton
          icon={<IconWaypoint />}
          label="Edit plan"
          title="Edit plan: switch this map to Plan mode to change the mission, geofence and rally points (Done switches back)"
          onClick={() => setEditing(true)}
        />
      ) : undefined,
  };

  return (
    <div className={`map-panel${planningFrame ? " map-planning" : ""}`}>
      <div ref={containerRef} className="map-canvas" />
      {map && mode === "flight" && <FlightMode map={map} followKey={MAP_KEYS.follow} hiddenKey={MAP_KEYS.flightHidden} typeKey={typeKey} chrome={chrome} />}
      {map && mode === "plan" && <PlanMode map={map} hiddenKey={MAP_KEYS.planHidden} typeKey={typeKey} chrome={chrome} />}
      {map && mode === "sim" && <SimMode map={map} typeKey={typeKey} chrome={chrome} />}
      {(planningFrame || (mode === "plan" && armed)) && (
        <div className={`map-plan-banner${armed ? " armed" : ""}`} role="status">
          <span>{armed ? "⚠ Vehicle armed: you are editing the plan. Write sends it to the vehicle." : "Editing the plan"}</span>
          {editing && (
            <button type="button" onClick={() => setEditing(false)} title="Back to Flight mode">
              Done
            </button>
          )}
        </div>
      )}
    </div>
  );
}
