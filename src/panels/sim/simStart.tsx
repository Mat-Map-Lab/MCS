// The simulator's start position on any map: its flag (the "Simulator start" layer of Flight and Plan
// modes, 2D and 3D) and "Set simulator start here" on their right-click menus; it is typed in the
// Simulator panel. One saved value (`sim.options`, simOptions.ts) for every map. Setting the start
// on a map shows its flag there.
import { useEffect, useRef } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { type Map as MlMap, Marker } from "maplibre-gl";
import { usePanelSetting } from "../instances";
import { type DataLayer, hiddenIn, toggledIn } from "../map/dataLayers";
import { SIM_START_ID } from "../map/mapModes";
import { setSimStart, useSimOptions } from "./simOptions";

/** A flag on a pole, its foot (the start point) at the bottom middle, on a ring. */
export const START_FLAG = `<svg width="24" height="30" viewBox="0 0 24 30" aria-hidden="true">
  <ellipse cx="12" cy="27" rx="5" ry="2" fill="none" stroke="currentColor" stroke-width="1.5"/>
  <line x1="12" y1="27" x2="12" y2="3" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
  <path d="M12 3h9l-3 4 3 4h-9z" fill="currentColor"/>
</svg>`;

/** The flag marker (not yet on a map), its foot on the start point. */
function startFlagMarker(map: MlMap, title: string): Marker {
  const el = map.getContainer().ownerDocument.createElement("div");
  el.className = "sim-start-marker";
  el.title = title;
  el.innerHTML = START_FLAG;
  return new Marker({ element: el, anchor: "bottom" });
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

/** The flag on `map` while `shown`, following the saved start. `goTo`: the start moved while the
 *  flag is shown (typed, or a flying site picked, in the Simulator panel): the map may go there. */
export function useSimStartFlag(map: MlMap | null, shown: boolean, goTo?: (lat: number, lon: number) => void) {
  const [{ homeLat: lat, homeLon: lon }] = useSimOptions();
  const go = useRef(goTo);
  go.current = goTo;
  const markerRef = useRef<Marker | null>(null);
  const at = useRef<[number, number]>([lon, lat]);
  useEffect(() => {
    if (!map || !shown) return;
    const title = t`Simulator start position (right-click the map, or type it in the Simulator panel, to move it)`;
    const marker = startFlagMarker(map, title).setLngLat(at.current).addTo(map);
    markerRef.current = marker;
    return () => {
      marker.remove();
      markerRef.current = null;
    };
  }, [map, shown]);
  useEffect(() => {
    if (at.current[0] === lon && at.current[1] === lat) return;
    at.current = [lon, lat];
    markerRef.current?.setLngLat(at.current);
    if (markerRef.current) go.current?.(lat, lon);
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
