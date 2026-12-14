// Bottom-left readout on the Flight Map and Planner Map: the ground elevation (AMSL, from the
// terrain data folder's SRTM tiles) above the GPS coordinates under the mouse, drawn into the
// map's slot between the scale and the attribution (baseMap cursorSlotOf).
// Elevation lookups go to the Rust side; while one is running, only the newest position waits
// for the next, so moving the mouse quickly never queues up requests. A missing 1° terrain
// square is downloaded only when zoomed in (as Mission Planner: see mcs_map::srtm); while it
// downloads the readout asks again every second.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Map as MlMap } from "maplibre-gl";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { useStore } from "../../core/store";
import type { TerrainAt } from "../../core/types";
import { formatQ, useUnits } from "../../core/units";
import { formatPosition, positionTitle, useCoordFormat } from "../../core/coords";
import { cursorSlotOf, tileZoom } from "./baseMap";
import { WEB } from "../../core/platform";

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

export function CursorReadout({ map, pos, decimals }: { map: MlMap | null; pos: CursorPos | null; decimals: number }) {
  const units = useUnits();
  const coords = useCoordFormat();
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

  const slot = cursorSlotOf(map);
  if (!slot) return null;
  // Shown (with dashes) before the mouse first reaches the map, so the scale above never moves.
  return createPortal(
    <>
      <div className="map-cursor-box" title={pos ? groundTitle(ground, pos.zoom) : undefined}>
        Ground {pos ? groundText(ground, pos.zoom, units) : "—"}
      </div>
      <div className="map-cursor-box" title={pos ? positionTitle(pos.lat, pos.lon, decimals) : undefined}>
        {pos ? formatPosition(pos.lat, pos.lon, decimals, coords) : "—, —"}
      </div>
    </>,
    slot,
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
  if (WEB) return webGroundTitle(g, zoom);
  const base = "Ground elevation under the mouse (SRTM terrain, above mean sea level).";
  switch (g?.status) {
    case "downloading":
      return `${base} Downloading this 1° square from terrain.ardupilot.org into the terrain data folder.`;
    case "offline":
      return `${base} Not in the terrain data folder, and it can't be downloaded now: MCS is offline (the network button at the top), ArduPilot terrain is off or waiting for your answer (SYSTEM > Online services), or the network failed (tried again after 30 s).`;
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

/** The web planner's terrain is Mapzen's Terrain Tiles (web/terrain.ts), not the SRTM folder. */
function webGroundTitle(g: TerrainAt | null, zoom: number): string {
  const base = "Ground elevation under the mouse (Mapzen Terrain Tiles, above mean sea level; can differ from the desktop app's SRTM terrain).";
  switch (g?.status) {
    case "offline":
      return `${base} Couldn't download this terrain tile (offline, or the network failed; tried again after a minute).`;
    case "missing":
      return tileZoom(zoom) < TERRAIN_FETCH_MIN_ZOOM ? `${base} Zoom in to download it.` : `${base} No data here.`;
    case "ocean":
      return `${base} More than 500 m below sea level here, so sea: shown as sea level.`;
    default:
      return base;
  }
}
