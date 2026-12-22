// SETTINGS > General > Map and terrain data > Terrain memory: how much memory loaded SRTM squares
// may take (core/terrainMemory.ts). The only place it is edited; a change counts at once.
import { useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useStore } from "../core/store";
import { DEFAULT_TERRAIN_MEMORY_MB, TERRAIN_MEMORY_MB, setTerrainMemory, terrainMemoryStore } from "../core/terrainMemory";
import "./system.css";

export function TerrainMemorySetting() {
  const limit = useStore(terrainMemoryStore);
  const [error, setError] = useState<string | null>(null);
  const change = (mb: number) => {
    setError(null);
    setTerrainMemory(mb).catch((e) => setError(String(e)));
  };
  return (
    <>
      <h4 className="ctl-sub">
        <Trans>Terrain memory</Trans>
      </h4>
      <div className="system-units">
        <label className="system-unit-row">
          <span className="system-unit-label">
            <Trans>SRTM squares kept in memory</Trans>
            <span className="muted small">
              <Trans>
                Each 1° square takes up to 25 MB. Over the limit, the least recently used are dropped and read from the data folder again when needed. Raise it
                if missions or flights cross many squares.
              </Trans>
            </span>
          </span>
          <span>
            <select value={limit} onChange={(e) => change(Number(e.target.value))}>
              {TERRAIN_MEMORY_MB.map((mb) => (
                <option key={mb} value={mb}>
                  {mb === DEFAULT_TERRAIN_MEMORY_MB ? t`${mb} MB (default)` : `${mb} MB`}
                </option>
              ))}
            </select>
          </span>
          <span />
        </label>
      </div>
      {error && (
        <div className="system-status bad">
          <Trans>Could not change it: {error}</Trans>
        </div>
      )}
    </>
  );
}
