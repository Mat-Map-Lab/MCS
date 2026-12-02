// Bottom-left readout on the Flight Map and Planner Map: the ground elevation (AMSL, from the
// terrain data folder's SRTM tiles) above the GPS coordinates under the mouse.
// Elevation lookups go to the Rust side; while one is running, only the newest position waits
// for the next, so moving the mouse quickly never queues up requests. A missing 1° terrain
// square is downloaded only when zoomed in (as Mission Planner: see mcs_core::srtm); while it
// downloads the readout asks again every second.
import { useEffect, useRef, useState } from "react";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { useStore } from "../../core/store";
import type { TerrainAt } from "../../core/types";
import { formatQ, useUnits } from "../../core/units";
import { tileZoom } from "./baseMap";

export interface CursorPos {
  lat: number;
  lon: number;
  /** The map's (MapLibre) zoom when the mouse was there. */
  zoom: number;
}

/** Download missing terrain only from this zoom level up (tile levels, as shown under the map's
 *  +/- buttons; user choice, Mission Planner uses 7). Further out the mouse crosses a new 1°
 *  square (a 4-25 MB download) every few hundred pixels or less. */
export const TERRAIN_FETCH_MIN_ZOOM = 9;
const RETRY_MS = 1000;

export function CursorReadout({ pos, decimals }: { pos: CursorPos | null; decimals: number }) {
  const units = useUnits();
  const dataDir = useStore(dataDirStore).info?.dir; // look again when the data folder changes
  const [ground, setGround] = useState<TerrainAt | null>(null);
  const busy = useRef(false);
  const next = useRef<CursorPos | null>(null);
  const latest = useRef<CursorPos | null>(null);
  const retry = useRef<number | undefined>(undefined);
  const lookup = useRef(() => {});

  lookup.current = () => {
    const p = next.current;
    if (!p || busy.current) return;
    next.current = null;
    busy.current = true;
    window.clearTimeout(retry.current);
    api
      .terrainAt(p.lat, p.lon, tileZoom(p.zoom) >= TERRAIN_FETCH_MIN_ZOOM)
      .then((t) => {
        setGround(t);
        if (t.status === "downloading") {
          // Ask again where the mouse is by then (unless a newer lookup is waiting anyway).
          retry.current = window.setTimeout(() => {
            next.current ??= latest.current;
            lookup.current();
          }, RETRY_MS);
        }
      })
      .catch(() => setGround(null))
      .finally(() => {
        busy.current = false;
        lookup.current(); // the mouse moved on meanwhile: look up where it is now
      });
  };

  useEffect(() => {
    if (!pos) return;
    latest.current = pos;
    next.current = pos;
    lookup.current();
  }, [pos, dataDir]);

  useEffect(() => () => window.clearTimeout(retry.current), []);

  if (!pos) return null;
  return (
    <div className="map-cursor">
      <div className="map-cursor-box" title={groundTitle(ground, pos.zoom)}>
        Ground {groundText(ground, pos.zoom, units)}
      </div>
      <div className="map-cursor-box">
        {pos.lat.toFixed(decimals)}, {pos.lon.toFixed(decimals)}
      </div>
    </div>
  );
}

function groundText(g: TerrainAt | null, zoom: number, units: ReturnType<typeof useUnits>): string {
  if (!g) return "…";
  switch (g.status) {
    case "ok":
      return `${formatQ("alt", g.elevation ?? 0, 0, units)} AMSL`;
    case "ocean":
      return `${formatQ("alt", 0, 0, units)} AMSL (sea)`;
    case "downloading":
      return "downloading terrain…";
    case "offline":
      return "no terrain data (offline)";
    case "missing":
      return tileZoom(zoom) < TERRAIN_FETCH_MIN_ZOOM ? "zoom in for terrain" : "no terrain data";
  }
}

function groundTitle(g: TerrainAt | null, zoom: number): string {
  const base = "Ground elevation under the mouse (SRTM terrain, above mean sea level).";
  switch (g?.status) {
    case "downloading":
      return `${base} Downloading this 1° square from terrain.ardupilot.org into the terrain data folder.`;
    case "offline":
      return `${base} Not in the terrain data folder, and downloads are off (map "Online" box) or the network failed (tried again after 30 s).`;
    case "missing":
      return tileZoom(zoom) < TERRAIN_FETCH_MIN_ZOOM
        ? `${base} Not in the terrain data folder. Zoom in to download it.`
        : `${base} No data here (a gap in the tile, or an unreadable file).`;
    case "ocean":
      return `${base} The terrain server has no land tile for this square.`;
    default:
      return base;
  }
}
