// SIMULATION "Start Position" panel: a map with the H marker; click the map or drag the marker to
// choose where the simulated vehicle starts (a new spot takes its ground altitude from terrain).
import { useEffect, useRef, useState } from "react";
import { type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import { wrapLon } from "../../mission/greatCircle";
import { MapTypeControls, createBaseMap, useMapTypeSync } from "../map/baseMap";
import { setSimOptions, useSimOptions } from "./simOptions";

export function SimMapPanel() {
  const [opts] = useSimOptions();
  const containerRef = useRef<HTMLDivElement>(null);
  const [map, setMap] = useState<MlMap | null>(null);
  const homeMarker = useRef<Marker | null>(null);
  const optsRef = useRef(opts);
  optsRef.current = opts;
  useMapTypeSync(map);

  useEffect(() => {
    const container = containerRef.current!;
    const m = createBaseMap(container, "sim.view");
    setMap(m);
    const el = container.ownerDocument.createElement("div");
    el.className = "wp-marker home";
    el.textContent = "H";
    const marker = new Marker({ element: el, draggable: true })
      .setLngLat([optsRef.current.homeLon, optsRef.current.homeLat])
      .addTo(m);
    marker.on("dragend", () => {
      const p = marker.getLngLat();
      setSimOptions({ homeLat: p.lat, homeLon: wrapLon(p.lng), homeAlt: null }); // new spot: ground from terrain
    });
    homeMarker.current = marker;
    m.on("click", (e: MapMouseEvent) => {
      if ((e.originalEvent.target as HTMLElement).closest(".maplibregl-marker")) return;
      setSimOptions({ homeLat: e.lngLat.lat, homeLon: wrapLon(e.lngLat.lng), homeAlt: null });
    });
    return () => m.remove();
  }, []);

  useEffect(() => {
    homeMarker.current?.setLngLat([opts.homeLon, opts.homeLat]);
  }, [opts.homeLat, opts.homeLon]);

  return (
    <div className="map-panel">
      <div ref={containerRef} className="map-canvas" />
      <div className="map-toolbar"><MapTypeControls /></div>
    </div>
  );
}
