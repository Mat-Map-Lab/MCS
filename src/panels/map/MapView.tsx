// One map for every job (mapModes.ts). MapView makes the MapLibre map once and runs the mode it is
// in on it: Flight (FlightMode.tsx), Plan (plan/PlanMode.tsx) or
// Review (logReview/ReviewMode.tsx: the log open, the top bar's LOG).
// A mode adds its own layers, markers and controls and takes them off again when the map leaves
// it, so switching keeps the map, its view, map type and overlay.
//  - Each Map tab opens in its own mode (its tab settings: the tab's right-click menu,
//    MapTabSettings); in Flight, "Edit plan" switches to Plan until Done (not saved: a restart
//    opens in Flight). A map in Plan mode is framed, so a planning map is never taken for a flying one.
//  - In Plan mode with the vehicle armed, a warning stays on the map.
//  - Flight, Plan and Review can be shown in 3D (the 3D button, first of the View buttons, saved
//    per tab): the 3D view (map3d/Map3dPanel.tsx Map3dView) covers the 2D map, which waits hidden.
//    In Plan mode it edits the plan's waypoints (Edit plan from 3D stays in 3D); in Review it
//    shows the log's tracks and its vehicle at the moment.
//    2D and 3D look at the same place, at the same scale (map3d/viewLink.ts): a switch never moves you.
//  - The Simulator start tool (sim/simStart.tsx) of a map in Flight mode, 2D or 3D, is down until the
//    next click on the map.
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import type { Map as MlMap } from "maplibre-gl";
import { lazyRetry } from "../../core/lazyRetry";
import { useStoreValue } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { usePanelInstance, usePanelKey, usePanelSetting } from "../instances";
import { createBaseMap, useMapTypeSync } from "./baseMap";
import type { ViewLink } from "../map3d/viewLink";
import { FlightMode } from "./FlightMode";
import { Icon3d, IconWaypoint, ToolButton, ViewButton } from "./MapControls";
import type { SimStartPlacing } from "../sim/simStart";
import { markPlanning } from "../../shell/planShortcuts";
import { asMapMode, MAP_KEYS, MAP_MODULE, type MapMode } from "./mapModes";
import "./mapView.css";

// Plan and Review load when a map first shows them (the Flight Map is on the first screen).
const PlanMode = lazyRetry(() => import("../plan/PlanMode").then((m) => m.PlanMode)).component;
const ReviewMode = lazyRetry(() => import("../../logReview/ReviewMode").then((m) => m.ReviewMode)).component;
const Map3dView = lazyRetry(() => import("../map3d/Map3dPanel").then((m) => m.Map3dView)).component;

/** What the map adds to a mode's controls: tools first in its Tools column, and a section at the
 *  top of its Layers panel. */
export interface ModeChrome {
  tools?: ReactNode;
  /** Buttons first in its View buttons (the 3D button). */
  view?: ReactNode;
  layersTop?: ReactNode;
  /** Flight: switches the map to Plan mode (the Edit plan tool and menu entry). */
  onEditPlan?: () => void;
  /** Flight: its Simulator start tool. */
  simStart: SimStartPlacing;
}

/** The Map panel: the mode its tab opens in (mapModes.ts). */
export function MapPanel() {
  const containerRef = useRef<HTMLDivElement>(null);
  const [map, setMap] = useState<MlMap | null>(null);
  // Every setting per tab (each Map tab is a copy: panels/instances).
  const viewKey = usePanelKey(MAP_KEYS.view);
  const typeKey = usePanelKey(MAP_KEYS.type);

  // The mode the tab opens in, or Plan while "Edit plan" is on.
  const [storedMode] = usePanelSetting<MapMode>(MAP_KEYS.mode, "flight");
  const openMode = asMapMode(storedMode);
  const [editing, setEditing] = useState(false);
  // A new mode from the tab settings ends an Edit plan.
  useEffect(() => setEditing(false), [openMode]);
  const mode: MapMode = editing && openMode === "flight" ? "plan" : openMode;
  const armed = useStoreValue(vehicleStore, (v) => !!v?.armed);
  const panelId = usePanelInstance() ?? MAP_MODULE;
  const [show3d, setShow3d] = usePanelSetting<boolean>(MAP_KEYS.threeD, false);
  const [placing, setPlacing] = useState(false);
  useEffect(() => setPlacing(false), [mode]);
  const simStart: SimStartPlacing = { placing, setPlacing };

  useMapTypeSync(map, typeKey);

  const alive = useRef(false);
  const followKey = usePanelKey(MAP_KEYS.follow);
  const link = useMemo<ViewLink | null>(() => map && { map, alive: () => alive.current, followKey }, [map, followKey]);

  // The map, once; it starts at its saved view (a new copy where the first one is).
  useEffect(() => {
    const m = createBaseMap(containerRef.current!, viewKey, { typeKey, startViewKey: MAP_KEYS.view });
    setMap(m);
    alive.current = true;
    return () => {
      alive.current = false;
      m.remove();
    };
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
  const onEditPlan = mode === "flight" ? () => setEditing(true) : undefined;
  const chrome: ModeChrome = {
    onEditPlan,
    simStart,
    tools: onEditPlan ? (
      <ToolButton
        icon={<IconWaypoint />}
        label={t`Edit plan`}
        title={t`Edit plan: switch this map to Plan mode to change the mission, geofence and rally points (Done switches back)`}
        onClick={onEditPlan}
      />
    ) : undefined,
    view: (
      <ViewButton
        label="3D"
        title={
          show3d
            ? t`3D: back to the 2D map`
            : mode === "plan"
              ? t`3D: edit the mission's waypoints over the terrain, at their altitudes`
              : mode === "review"
                ? t`3D: the terrain, and the log's tracks and vehicle at their altitudes`
                : t`3D: the terrain, the vehicle, its track and mission at their altitudes`
        }
        icon={<Icon3d />}
        active={show3d}
        onClick={() => setShow3d(!show3d)}
      />
    ),
  };

  return (
    <div className={`map-panel${planningFrame ? " map-planning" : ""}`}>
      <div ref={containerRef} className="map-canvas" style={show3d ? { visibility: "hidden" } : undefined} />
      {show3d && link && (
        <div className="map-3d-host">
          <Map3dView
            link={link}
            typeKey={typeKey}
            tools={chrome.tools}
            view={chrome.view}
            hostPanel={panelId}
            onEditPlan={onEditPlan}
            simStart={simStart}
            editing={mode === "plan"}
            review={mode === "review"}
          />
        </div>
      )}
      {map && mode === "flight" && !show3d && (
        <FlightMode map={map} followKey={MAP_KEYS.follow} hiddenKey={MAP_KEYS.flightHidden} typeKey={typeKey} chrome={chrome} />
      )}
      {map && mode === "plan" && !show3d && <PlanMode map={map} hiddenKey={MAP_KEYS.planHidden} typeKey={typeKey} chrome={chrome} />}
      {map && mode === "review" && !show3d && <ReviewMode map={map} typeKey={typeKey} chrome={chrome} />}
      {(planningFrame || (mode === "plan" && armed)) && (
        <div className={`map-plan-banner${armed ? " armed" : ""}`} role="status">
          <span>{armed ? t`⚠ Vehicle armed: you are editing the plan. Write sends it to the vehicle.` : t`Editing the plan`}</span>
          {editing && (
            <button type="button" onClick={() => setEditing(false)} title={t`Back to Flight mode`}>
              <Trans context="button: stop editing the plan">Done</Trans>
            </button>
          )}
        </div>
      )}
    </div>
  );
}
