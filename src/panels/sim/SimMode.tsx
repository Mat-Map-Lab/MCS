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

  useEffect(() => {
    startMarker.current?.setLngLat([opts.homeLon, opts.homeLat]);
  }, [opts.homeLat, opts.homeLon]);

  return <MapControls map={map} typeKey={typeKey} tools={chrome.tools} layersTop={chrome.layersTop} />;
}
