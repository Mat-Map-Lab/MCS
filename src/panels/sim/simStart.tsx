// The simulator's start position on any map: its flag (drawn by Simulator start mode, SimMode.tsx,
// and, as the "Simulator start" layer, by Flight and Plan modes) and "Set simulator start here" on
// their right-click menus. One saved value (`sim.options`, simOptions.ts) for every map.
import { useEffect } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { type Map as MlMap, Marker } from "maplibre-gl";
import { wrapLon } from "../../mission/greatCircle";
import type { DataLayer } from "../map/dataLayers";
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
  id: "simstart",
  get label() {
    return t`Simulator start`;
  },
  get title() {
    return t`Where SIMULATE starts the simulated vehicle (right-click the map: Set simulator start here)`;
  },
  off: true,
};

/** The flag on `map` while `shown`, following the saved start. Not draggable here: it moves only
 *  through the menu, so a drag meant for the map never moves it. */
export function useSimStartFlag(map: MlMap | null, shown: boolean) {
  const [opts] = useSimOptions();
  useEffect(() => {
    if (!map || !shown) return;
    const marker = startFlagMarker(map, t`Simulator start position (right-click the map to move it)`, false)
      .setLngLat([opts.homeLon, opts.homeLat])
      .addTo(map);
    return () => {
      marker.remove();
    };
  }, [map, shown, opts.homeLat, opts.homeLon]);
}

/** The right-click menu entry, in the map tools' group. */
export function SimStartMenuItem(props: { lat: number; lon: number; done: () => void }) {
  return (
    <button
      title={t`Start the simulated vehicle here (SIMULATE; a running simulator uses it the next time it starts)`}
      onClick={() => {
        setSimStart(props.lat, props.lon);
        props.done();
      }}
    >
      <Trans>Set simulator start here</Trans>
    </button>
  );
}
