// The simulator's start position on any map: its flag (the "Simulator start" layer of Flight and Plan
// modes, 2D and 3D), the Flight Map's Simulator start tool (the next click on the map is the start;
// the flag can be dragged meanwhile) and "Set simulator start here" on their right-click menus. One
// saved value (`sim.options`, simOptions.ts) for every map. Setting the start on a map shows its flag there.
import { useEffect, useRef } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { type Map as MlMap, Marker } from "maplibre-gl";
import { PLANNER } from "../../core/platform";
import { wrapLon } from "../../mission/greatCircle";
import { usePanelSetting } from "../instances";
import { type DataLayer, hiddenIn, toggledIn } from "../map/dataLayers";
import { IconFlag, ToolButton } from "../map/MapControls";
import { SIM_START_ID } from "../map/mapModes";
import { setSimOptions, useSimOptions } from "./simOptions";

/** A flag on a pole, its foot (the start point) at the bottom middle, on a ring. */
export const START_FLAG = `<svg width="24" height="30" viewBox="0 0 24 30" aria-hidden="true">
  <ellipse cx="12" cy="27" rx="5" ry="2" fill="none" stroke="currentColor" stroke-width="1.5"/>
  <line x1="12" y1="27" x2="12" y2="3" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
  <path d="M12 3h9l-3 4 3 4h-9z" fill="currentColor"/>
</svg>`;

/** The flag marker (not yet on a map), its foot on the start point. */
export function startFlagMarker(map: MlMap, title: string, draggable: boolean): Marker {
  const el = map.getContainer().ownerDocument.createElement("div");
  el.className = "sim-start-marker" + (draggable ? "" : " fixed");
  el.title = title;
  el.innerHTML = START_FLAG;
  return new Marker({ element: el, draggable, anchor: "bottom" });
}

/** Moves the start: a new spot takes its ground altitude from terrain. */
export function setSimStart(lat: number, lon: number) {
  setSimOptions({ homeLat: lat, homeLon: wrapLon(lon), homeAlt: null });
}

/** The layer toggle of Flight and Plan modes (off until switched on). Markers only: shown or not
 *  by useSimStartFlag, not by a hide class. */
export const SIM_START_LAYER: DataLayer = {
  id: SIM_START_ID,
  get label() {
    return t`Simulator start`;
  },
  get title() {
    return t`Where SIMULATE starts the simulated vehicle (right-click the map: Set simulator start here)`;
  },
  off: true,
};

const NONE: string[] = [];
/** Whether this tab shows the flag, and its switch: the tab's 2D map and 3D view share it.
 *  `hiddenKey`: the mode's hidden layers setting (MAP_KEYS). */
export function useSimStartLayer(hiddenKey: string): [boolean, (show: boolean) => void] {
  const [list, setList] = usePanelSetting<string[]>(hiddenKey, NONE);
  return [!hiddenIn([SIM_START_LAYER], list).has(SIM_START_ID), (show) => setList(toggledIn([SIM_START_LAYER], list, SIM_START_ID, show))];
}

/** The Simulator start tool of a Flight Map (its state is the Map panel's: 2D and 3D share it). */
export interface SimStartPlacing {
  placing: boolean;
  setPlacing: (on: boolean) => void;
}

export function SimStartTool({ placing, setPlacing }: SimStartPlacing) {
  if (PLANNER) return null; // no simulator there
  return (
    <ToolButton
      icon={<IconFlag />}
      label={t({ message: "Sim start", context: "map tool: place the simulator's start position" })}
      title={t`Simulator start: click the map, or drag the flag, to choose where SIMULATE starts the simulated vehicle (a running simulator uses it the next time it starts) · Esc cancels`}
      active={placing}
      onClick={() => setPlacing(!placing)}
    />
  );
}

/** While the tool is down: the crosshair, and Escape puts it back. */
export function useSimStartKeys(map: MlMap | null, { placing, setPlacing }: SimStartPlacing) {
  const cancel = useRef(setPlacing);
  cancel.current = setPlacing;
  useEffect(() => {
    if (!map || !placing) return;
    const el = map.getCanvasContainer();
    const win = el.ownerDocument.defaultView ?? window;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && cancel.current(false);
    el.style.cursor = "crosshair";
    win.addEventListener("keydown", onKey);
    return () => {
      el.style.cursor = "";
      win.removeEventListener("keydown", onKey);
    };
  }, [map, placing]);
}

/** The flag on `map` while `shown`, following the saved start. Dragged only with `onDrag` (the tool
 *  is down), so a drag meant for the map never moves it. `goTo`: the start moved while the flag is
 *  shown (a flying site picked in the Simulator panel): the map may go there. */
export function useSimStartFlag(
  map: MlMap | null,
  shown: boolean,
  { onDrag, goTo }: { onDrag?: (lat: number, lon: number) => void; goTo?: (lat: number, lon: number) => void } = {},
) {
  const [{ homeLat: lat, homeLon: lon }] = useSimOptions();
  const draggable = !!onDrag;
  const on = useRef({ onDrag, goTo });
  on.current = { onDrag, goTo };
  const markerRef = useRef<Marker | null>(null);
  const at = useRef<[number, number]>([lon, lat]);
  useEffect(() => {
    if (!map || !shown) return;
    const title = draggable
      ? t`Simulator start position: drag the flag, or click the map, to move it`
      : t`Simulator start position (the Simulator start tool, or a right-click on the map, moves it)`;
    const marker = startFlagMarker(map, title, draggable).setLngLat(at.current).addTo(map);
    // The 3D view turns by dragging anywhere on it: not when dragging the flag.
    const el = marker.getElement();
    if (draggable) el.addEventListener("pointerdown", (e) => e.stopPropagation());
    marker.on("dragend", () => {
      const p = marker.getLngLat();
      marker.setLngLat(at.current); // the start as saved, should the place not be taken
      on.current.onDrag?.(p.lat, p.lng);
    });
    markerRef.current = marker;
    return () => {
      marker.remove();
      markerRef.current = null;
    };
  }, [map, shown, draggable]);
  useEffect(() => {
    if (at.current[0] === lon && at.current[1] === lat) return;
    at.current = [lon, lat];
    markerRef.current?.setLngLat(at.current);
    if (markerRef.current) on.current.goTo?.(lat, lon);
  }, [lat, lon]);
}

/** The right-click menu entry, in the map tools' group. `layer`: the map's hidden layers setting
 *  (useSimStartLayer): the flag shows where it was set. */
export function SimStartMenuItem(props: { lat: number; lon: number; layer: string; done: () => void }) {
  const [, showFlag] = useSimStartLayer(props.layer);
  return (
    <button
      title={t`Start the simulated vehicle here (SIMULATE; a running simulator uses it the next time it starts)`}
      onClick={() => {
        setSimStart(props.lat, props.lon);
        showFlag(true);
        props.done();
      }}
    >
      <Trans>Set simulator start here</Trans>
    </button>
  );
}
