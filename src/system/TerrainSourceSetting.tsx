// SYSTEM > Settings > Map and terrain data: which terrain answers MCS's ground heights (SRTM or the
// AWS Terrain Tiles, core/terrainSource.ts), and for each use whether the other may fill the gaps
// of the chosen one. The only place it is edited; the Ground readout, the Terrain overlay and the
// mission checks say which one they show.
import { useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useStore } from "../core/store";
import { DATASET_LABEL, TERRAIN_USES, otherDataset, setTerrainSettings, terrainStore } from "../core/terrainSource";
import type { TerrainDataset, TerrainSettings, TerrainUse } from "../core/types";
import "./system.css";

function datasetHint(d: TerrainDataset): string {
  if (d === "srtm") {
    const folder = "srtm\\";
    return t`1° squares from terrain.ardupilot.org, as Mission Planner uses (kept in ${folder}). A radar surface: buildings and trees are in it.`;
  }
  const folder = "terrarium\\";
  return t`Mapzen's Terrain Tiles on AWS Open Data (kept in ${folder}): SRTM mixed with national elevation models, bare ground in places such as the US (~10 m there).`;
}

function labelOfUse(u: TerrainUse): { label: string; hint: string } {
  switch (u) {
    case "maps":
      return { label: t`Maps`, hint: t`The Ground readout under the mouse and the Terrain overlay` };
    case "mission":
      return { label: t`Mission checks`, hint: t`Ground clearance in the mission table and the Mission Graph, home altitude` };
    case "vehicle":
      return { label: t`Vehicle terrain data`, hint: t`Heights sent to the autopilot's terrain database (terrain following)` };
    case "sitl":
      return { label: t`Simulator home`, hint: t`The ground height the simulator starts at` };
  }
}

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
  const chosen = DATASET_LABEL[s.dataset];
  const other = DATASET_LABEL[otherDataset(s.dataset)];
  return (
    <>
      <h4 className="ctl-sub">
        <Trans>Terrain heights</Trans>
      </h4>
      <p className="muted small">
        <Trans>
          Where the ground heights come from: the Ground readout, the Terrain overlay, mission ground checks, the terrain the vehicle asks for and the
          simulator's home. Plugins always get SRTM.
        </Trans>
      </p>
      <div className="system-choices">
        {(["srtm", "terrainTiles"] as const).map((d) => (
          <label key={d} className="system-choice">
            <input type="radio" name="terrain-dataset" checked={s.dataset === d} onChange={() => change((cur) => ({ ...cur, dataset: d }))} />
            <span className="system-choice-text">
              <b>{DATASET_LABEL[d]}</b>
              <span className="muted small">{datasetHint(d)}</span>
            </span>
          </label>
        ))}
      </div>
      <p className="muted small">
        <Trans>
          Where {chosen} has no data, use {other} for:
        </Trans>
      </p>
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
              <b>{labelOfUse(u).label}</b>
              <span className="muted small">{labelOfUse(u).hint}</span>
            </span>
          </label>
        ))}
      </div>
      {error && (
        <div className="system-status bad">
          <Trans>Could not change it: {error}</Trans>
        </div>
      )}
    </>
  );
}
