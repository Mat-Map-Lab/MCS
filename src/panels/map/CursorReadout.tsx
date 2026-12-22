// Bottom-left readout on the Flight Map and Planner Map: the ground elevation (AMSL, from the
// terrain chosen for the maps: SRTM or the AWS Terrain Tiles, core/terrainSource.ts) above the GPS
// coordinates under the mouse, drawn into the
// map's slot between the scale and the attribution (baseMap cursorSlotOf).
// Elevation lookups go to the Rust side; while one is running, only the newest position waits
// for the next, so moving the mouse quickly never queues up requests. A missing 1° terrain
// square (or Terrain Tile) is downloaded only when zoomed in (as Mission Planner: see
// mcs_map::srtm); while it downloads the readout asks again every second.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Map as MlMap } from "maplibre-gl";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { terrainStore } from "../../core/terrainSource";
import { useStore } from "../../core/store";
import type { TerrainAt, TerrainSettings } from "../../core/types";
import { formatQ, useUnits } from "../../core/units";
import { formatPosition, positionTitle, useCoordFormat } from "../../core/coords";
import { cursorSlotOf, tileZoom } from "./baseMap";
import { WEB } from "../../core/platform";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";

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
  const terrain = useStore(terrainStore); // or the terrain source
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
      .terrainAt(p.lat, p.lon, tileZoom(p.zoom) >= TERRAIN_FETCH_MIN_ZOOM, "maps")
      .then((at) => {
        setGround(at);
        if (at.status === "downloading") {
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
  }, [pos, dataDir, terrain]);

  useEffect(() => () => window.clearTimeout(retry.current), []);

  const slot = cursorSlotOf(map);
  const elevation = pos ? groundText(ground, pos.zoom, units) : "—";
  if (!slot) return null;
  // Shown (with dashes) before the mouse first reaches the map, so the scale above never moves.
  return createPortal(
    <>
      <div className="map-cursor-box" title={pos ? groundTitle(ground, pos.zoom, terrain) : undefined}>
        <Trans context="map cursor readout: ground elevation">Ground {elevation}</Trans>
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
    case "ok": {
      const elevation = formatQ("alt", g.elevation ?? 0, 0, units);
      return t`${elevation} AMSL`;
    }
    case "ocean": {
      const elevation = formatQ("alt", 0, 0, units);
      return t`${elevation} AMSL (sea)`;
    }
    case "downloading":
      return t`downloading terrain…`;
    case "offline":
      return t`no terrain data (offline)`;
    case "missing":
      return tileZoom(zoom) < TERRAIN_FETCH_MIN_ZOOM ? t`zoom in for terrain` : t`no terrain data`;
  }
}

function groundTitle(g: TerrainAt | null, zoom: number, terrain: TerrainSettings): string {
  if (WEB) return webGroundTitle(g, zoom);
  const tiles = (g?.dataset ?? terrain.dataset) === "terrainTiles";
  const filling = g && g.dataset !== terrain.dataset ? " " + t`It fills a gap in the chosen terrain (SETTINGS > General > Map and terrain data).` : "";
  const base =
    (tiles
      ? t`Ground elevation under the mouse (AWS Terrain Tiles: Mapzen, from USGS, NOAA and other agencies' data; above mean sea level).`
      : t`Ground elevation under the mouse (SRTM terrain, above mean sea level).`) + filling;
  const group = tiles ? "Terrain Tiles (AWS Open Data)" : "ArduPilot terrain";
  switch (g?.status) {
    case "downloading":
      return tiles
        ? `${base} ${t`Downloading this tile from the AWS Terrain Tiles into the data folder (terrarium).`}`
        : `${base} ${t`Downloading this 1° square from terrain.ardupilot.org into the terrain data folder.`}`;
    case "offline":
      return `${base} ${t`Not in the terrain data folder, and it can't be downloaded now: MCS is offline (the network button at the top), ${group} is off or waiting for your answer (SETTINGS > Online services), or the network failed (tried again after 30 s).`}`;
    case "missing":
      return tileZoom(zoom) < TERRAIN_FETCH_MIN_ZOOM
        ? `${base} ${t`Not in the terrain data folder. Zoom in to download it.`}`
        : `${base} ${t`No data here (a gap in the tile, or an unreadable file).`}`;
    case "ocean":
      return tiles
        ? `${base} ${t`More than 500 m below sea level here, so sea: shown as sea level.`}`
        : `${base} ${t`The terrain server has no land tile for this square.`}`;
    default:
      return base;
  }
}

/** The web planner's terrain is Mapzen's Terrain Tiles (web/terrain.ts), not the SRTM folder. */
function webGroundTitle(g: TerrainAt | null, zoom: number): string {
  const base = t`Ground elevation under the mouse (Mapzen Terrain Tiles, above mean sea level; can differ from the desktop app's SRTM terrain).`;
  switch (g?.status) {
    case "offline":
      return `${base} ${t`Couldn't download this terrain tile (offline, or the network failed; tried again after a minute).`}`;
    case "missing":
      return tileZoom(zoom) < TERRAIN_FETCH_MIN_ZOOM ? `${base} ${t`Zoom in to download it.`}` : `${base} ${t`No data here.`}`;
    case "ocean":
      return `${base} ${t`More than 500 m below sea level here, so sea: shown as sea level.`}`;
    default:
      return base;
  }
}
