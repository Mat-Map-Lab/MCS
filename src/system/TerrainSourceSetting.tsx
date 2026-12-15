// SYSTEM > Settings > Map and terrain data: which terrain answers MCS's ground heights (SRTM or the
// AWS Terrain Tiles, core/terrainSource.ts), and for each use whether the other may fill the gaps
// of the chosen one. The only place it is edited; the Ground readout, the Terrain overlay and the
// mission checks say which one they show.
import { useRef, useState } from "react";
import { useStore } from "../core/store";
import { DATASET_LABEL, TERRAIN_USES, otherDataset, setTerrainSettings, terrainStore } from "../core/terrainSource";
import type { TerrainDataset, TerrainSettings, TerrainUse } from "../core/types";
import "./system.css";

const DATASET_HINT: Record<TerrainDataset, string> = {
  srtm:
    "1° squares from terrain.ardupilot.org, as Mission Planner uses (kept in srtm\\). A radar surface: buildings and trees are in it.",
  terrainTiles:
    "Mapzen's Terrain Tiles on AWS Open Data (kept in terrarium\\): SRTM mixed with national elevation models, bare ground in places such as the US (~10 m there).",
};

const USE_LABEL: Record<TerrainUse, { label: string; hint: string }> = {
  maps: { label: "Maps", hint: "The Ground readout under the mouse and the Terrain overlay" },
  mission: { label: "Mission checks", hint: "Ground clearance in the mission table and the Mission Graph, home altitude" },
  vehicle: { label: "Vehicle terrain data", hint: "Heights sent to the autopilot's terrain database (terrain following)" },
  sitl: { label: "Simulator home", hint: "The ground height the simulator starts at" },
};

export function TerrainSourceSetting() {
  const saved = useStore(terrainStore);
  /** The newest choice Rust hasn't acknowledged yet (terrainStore changes only then): shown, and
   *  the next change is made to it, so a quick second click doesn't undo the first. */
  const [pending, setPending] = useState<TerrainSettings | null>(null);
  const newest = useRef<TerrainSettings | null>(null);
  const s = pending ?? saved;
  const [error, setError] = useState<string | null>(null);
  const change = (edit: (cur: TerrainSettings) => TerrainSettings) => {
    const next = edit(newest.current ?? terrainStore.get());
    newest.current = next;
    setPending(next);
    setError(null);
    const settled = () => {
      if (newest.current !== next) return; // a newer choice is on its way
      newest.current = null;
      setPending(null);
    };
    setTerrainSettings(next).then(settled, (e) => {
      settled();
      setError(String(e));
    });
  };
  const other = otherDataset(s.dataset);
  return (
    <>
      <h4 className="ctl-sub">Terrain heights</h4>
      <p className="muted small">
        Where the ground heights come from: the Ground readout, the Terrain overlay, mission ground checks, the terrain the
        vehicle asks for and the simulator's home. Plugins always get SRTM.
      </p>
      <div className="system-choices">
        {(["srtm", "terrainTiles"] as const).map((d) => (
          <label key={d} className="system-choice">
            <input type="radio" name="terrain-dataset" checked={s.dataset === d} onChange={() => change((cur) => ({ ...cur, dataset: d }))} />
            <span className="system-choice-text">
              <b>{DATASET_LABEL[d]}</b>
              <span className="muted small">{DATASET_HINT[d]}</span>
            </span>
          </label>
        ))}
      </div>
      <p className="muted small">Where {DATASET_LABEL[s.dataset]} has no data, use {DATASET_LABEL[other]} for:</p>
      <div className="system-choices">
        {TERRAIN_USES.map((u) => (
          <label key={u} className="system-choice">
            <input
              type="checkbox"
              checked={s.fillGaps[u]}
              onChange={(e) => {
                const on = e.target.checked;
                change((cur) => ({ ...cur, fillGaps: { ...cur.fillGaps, [u]: on } }));
              }}
            />
            <span className="system-choice-text">
              <b>{USE_LABEL[u].label}</b>
              <span className="muted small">{USE_LABEL[u].hint}</span>
            </span>
          </label>
        ))}
      </div>
      {error && <div className="system-status bad">Could not change it: {error}</div>}
    </>
  );
}
