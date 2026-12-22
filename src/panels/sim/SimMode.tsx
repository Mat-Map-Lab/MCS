// The map's Simulator start mode (panels/map/MapView.tsx; SIMULATE's Start Position panel is a
// map locked to it): the start flag; click the map or drag the marker to choose where the simulated
// vehicle starts (a new spot takes its ground altitude from terrain).
import { useEffect, useRef } from "react";
import { t } from "@lingui/core/macro";
import { type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import { MapControls } from "../map/MapControls";
import type { ModeChrome } from "../map/MapView";
import { useSimOptions } from "./simOptions";
import { setSimStart, startFlagMarker } from "./simStart";

export function SimMode({ map, typeKey, chrome }: { map: MlMap; typeKey: string; chrome: ModeChrome }) {
  const [opts] = useSimOptions();
  const startMarker = useRef<Marker | null>(null);
  const optsRef = useRef(opts);
  optsRef.current = opts;

  useEffect(() => {
    // A flag standing on the start point, not the "H" of a vehicle's home: this is where the
    // simulator puts the vehicle, which then sets its own home.
    const marker = startFlagMarker(map, t`Simulator start position: drag the flag, or click the map, to move it`, true)
      .setLngLat([optsRef.current.homeLon, optsRef.current.homeLat])
      .addTo(map);
    marker.on("dragend", () => {
      const p = marker.getLngLat();
      setSimStart(p.lat, p.lng);
    });
    startMarker.current = marker;
    const click = map.on("click", (e: MapMouseEvent) => {
      if ((e.originalEvent.target as HTMLElement).closest(".maplibregl-marker")) return;
      setSimStart(e.lngLat.lat, e.lngLat.lng);
    });
    return () => {
      click.unsubscribe();
      marker.remove();
      startMarker.current = null;
    };
  }, [map]);

  // The start moved: the flag follows. Moved out of view (a flying site picked in the Simulator
  // panel; a click or a drag here is always in view), this map goes there. Not when it opens.
  const shownStart = useRef([opts.homeLon, opts.homeLat]);
  useEffect(() => {
    const at: [number, number] = [opts.homeLon, opts.homeLat];
    startMarker.current?.setLngLat(at);
    const moved = shownStart.current[0] !== at[0] || shownStart.current[1] !== at[1];
    shownStart.current = at;
    if (moved && !map.getBounds().contains(at)) map.jumpTo({ center: at });
  }, [map, opts.homeLat, opts.homeLon]);

  return <MapControls map={map} typeKey={typeKey} tools={chrome.tools} layersTop={chrome.layersTop} />;
}
