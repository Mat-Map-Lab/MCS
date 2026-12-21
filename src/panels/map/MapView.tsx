// One map for every job (mapModes.ts). MapView makes the MapLibre map once and runs the mode it is
// in on it: Flight (FlightMode.tsx), Plan (plan/PlanMode.tsx) or Start position (sim/SimMode.tsx).
// A mode adds its own layers, markers and controls and takes them off again when the map leaves
// it, so switching keeps the map, its view, map type and overlay.
//  - The Map panel (MapPanel) can be in any mode: its Layers panel's "Mode" picks the mode it
//    opens in; in Flight, "Edit plan" switches to Plan until Done (not saved: a restart opens in
//    Flight). A Map in Plan mode is framed, so a planning map is never taken for a flying one.
//  - The classic panels (Flight Map, Planner Map, Start Position) are the map locked to one mode,
//    with the settings keys they always had; "Unlock: switch to Map" in their Layers panel turns
//    one into a Map panel in place.
//  - In Plan mode with the vehicle armed, a warning stays on the map.
import { type ReactNode, useEffect, useRef, useState } from "react";
import type { Map as MlMap } from "maplibre-gl";
import { lazyRetry } from "../../core/lazyRetry";
import { useStoreValue } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { useUiLocked } from "../../shell/uiLock";
import { usePanelInstance, usePanelKey, usePanelSetting, useReplacePanel } from "../instances";
import { createBaseMap, useMapTypeSync } from "./baseMap";
import { FlightMode } from "./FlightMode";
import { IconWaypoint, LayersSection, ToolButton } from "./MapControls";
import { markPlanning } from "../../shell/planShortcuts";
import { CLASSIC_MAPS, MAP_KEYS, MAP_MODES, MAP_MODULE, type MapMode, modeLabel, unlockSettings } from "./mapModes";
import "./mapView.css";

// Plan and Start position load when a map first shows them (the Flight Map is on the first screen).
const PlanMode = lazyRetry(() => import("../plan/PlanMode").then((m) => m.PlanMode)).component;
const SimMode = lazyRetry(() => import("../sim/SimMode").then((m) => m.SimMode)).component;

/** What the map adds to a mode's controls: tools first in its Tools column, and the "Mode"
 *  section at the top of its Layers panel. */
export interface ModeChrome {
  tools?: ReactNode;
  layersTop?: ReactNode;
}

/** The Map panel: any mode. */
export function MapPanel() {
  return <MapView />;
}
/** The classic Flight Map: Flight mode only. */
export function FlightMapPanel() {
  return <MapView classic="map" />;
}
/** The classic Planner Map: Plan mode only. */
export function PlannerMapPanel() {
  return <MapView classic="planMap" />;
}
/** The classic Start Position (SIMULATION): Start position mode only. */
export function StartPositionPanel() {
  return <MapView classic="simMap" />;
}

/** `classic`: the module id of the classic panel this is (locked to its mode), else the Map panel. */
function MapView({ classic }: { classic?: keyof typeof CLASSIC_MAPS }) {
  const c = classic ? CLASSIC_MAPS[classic] : null;
  const instance = usePanelInstance();
  const containerRef = useRef<HTMLDivElement>(null);
  const [map, setMap] = useState<MlMap | null>(null);
  // Settings keys: a classic panel's own (per copy where it had them), else the Map panel's.
  const perCopyView = usePanelKey(c?.view ?? MAP_KEYS.view);
  const perCopyType = usePanelKey(c?.type ?? MAP_KEYS.type);
  const viewKey = c && !c.perCopy ? c.view : perCopyView;
  const typeKey = c && !c.perCopy ? c.type : perCopyType;
  const followKey = c?.follow ?? MAP_KEYS.follow;
  const flightHidden = c?.hidden ?? MAP_KEYS.flightHidden;
  const planHidden = c?.hidden ?? MAP_KEYS.planHidden;

  // The mode: a classic panel's, else the one the Map panel opens in, or Plan while "Edit plan" is on.
  const [openMode, setOpenMode] = usePanelSetting<MapMode>(MAP_KEYS.mode, "flight");
  const [editing, setEditing] = useState(false);
  const mode: MapMode = c ? c.mode : editing && openMode === "flight" ? "plan" : openMode;
  const armed = useStoreValue(vehicleStore, (v) => !!v?.armed);
  const locked = useUiLocked();
  const replace = useReplacePanel();

  useMapTypeSync(map, typeKey);

  // The map, once; it starts at its saved view (a new copy where the first one is).
  useEffect(() => {
    const m = createBaseMap(containerRef.current!, viewKey, { typeKey, startViewKey: c?.view ?? "map.view" });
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

  const planningFrame = !c && mode === "plan";
  const chrome: ModeChrome = {
    tools:
      !c && mode === "flight" ? (
        <ToolButton
          icon={<IconWaypoint />}
          label="Edit plan"
          title="Edit plan: switch this map to Plan mode to change the mission, geofence and rally points (Done switches back)"
          onClick={() => setEditing(true)}
        />
      ) : undefined,
    layersTop: (
      <LayersSection title="Mode">
        {c ? (
          <div className="layers-fields map-mode-fields">
            <span className="map-mode-locked" title="This classic panel is always in this mode; the Map panel can switch modes">
              {modeLabel(c.mode)} only
            </span>
            <button
              type="button"
              disabled={locked || !replace}
              title={
                locked
                  ? "The layout is locked (🔒 in the top bar)"
                  : "Turn this panel into a Map panel, which can switch between Flight, Plan and Start position; it keeps this map's view, map type and layers"
              }
              onClick={() => classic && instance && replace?.(MAP_MODULE, unlockSettings(classic, instance))}
            >
              Unlock: switch to Map
            </button>
          </div>
        ) : (
          <div className="layers-fields">
            <span className="layers-field-label">Opens in</span>
            <select
              value={openMode}
              aria-label="Map mode"
              title={MAP_MODES.find((m) => m.id === openMode)?.title}
              onChange={(e) => {
                setEditing(false);
                setOpenMode(e.target.value as MapMode);
              }}
            >
              {MAP_MODES.map((m) => (
                <option key={m.id} value={m.id} title={m.title}>
                  {m.label}
                </option>
              ))}
            </select>
          </div>
        )}
      </LayersSection>
    ),
  };

  return (
    <div className={`map-panel${planningFrame ? " map-planning" : ""}`}>
      <div ref={containerRef} className="map-canvas" />
      {map && mode === "flight" && <FlightMode map={map} followKey={followKey} hiddenKey={flightHidden} typeKey={typeKey} chrome={chrome} />}
      {map && mode === "plan" && <PlanMode map={map} hiddenKey={planHidden} typeKey={typeKey} chrome={chrome} />}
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
