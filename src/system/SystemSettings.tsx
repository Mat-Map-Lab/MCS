// SYSTEM > Settings: settings of MCS itself (not the vehicle).
//  - Display units, chosen per quantity. They change only what is shown and typed in: missions,
//    fences, rally points and everything else sent to the vehicle stay in its units (meters,
//    m/s), and parameters are never converted.
//  - How positions are shown: decimal degrees, UTM or MGRS (core/coords.ts).
//  - Mission planning: the terrain caution distance (MissionPlanningSetting).
//  - The data folder that map tiles and terrain come from (core/dataDir.ts), and which terrain
//    answers ground heights (TerrainSourceSetting, core/terrainSource.ts).
//  - Reconnecting by itself after a serial link drops (AutoReconnectSetting).
//  - The MAVLink system id MCS sends with (GcsSysidSetting).
//  - Keeping Windows awake while a vehicle is connected (KeepAwakeSetting).
//  - Spoken alerts and the voice (SpokenAlertsSetting).
//  - Recording telemetry logs, and where (TlogSetting).
import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { DEMO, ON_THE_PC, PLANNER, REMOTE, WEB } from "../core/platform";
import { NOT_IN_DEMO_TITLE, NotInDemoTag } from "../shell/NotInDemo";
import { type DataDirSetting, dataDirFor, dataDirStore, getDataDirSetting, setDataDirSetting } from "../core/dataDir";
import { useStore } from "../core/store";
import type { DataDirInfo } from "../core/types";
import { type Quantity, UNIT_CHOICES, formatQ, resetUnits, setUnit, useUnits } from "../core/units";
import { COORD_FORMATS, type CoordFormat, formatPosition, setCoordFormat, useCoordFormat } from "../core/coords";
import { ThemeSection } from "./ThemeSettings";
import { AutoReconnectSetting } from "./AutoReconnectSetting";
import { GcsSysidSetting } from "./GcsSysidSetting";
import { KeepAwakeSetting } from "./KeepAwakeSetting";
import { SpokenAlertsSetting } from "./SpokenAlertsSetting";
import { MissionPlanningSetting } from "./MissionPlanningSetting";
import { TlogSetting } from "./TlogSetting";
import { TerrainSourceSetting } from "./TerrainSourceSetting";
import { CUSTOM_PREFIX, customServersStore } from "../panels/map/customTiles";
import "./system.css";

const ROWS: { q: Quantity; label: string; hint: string; example: number; base: number }[] = [
  { q: "speed", label: "Speed", hint: "Air and ground speed, wind, mission speed changes", example: 25, base: 1 },
  { q: "alt", label: "Altitude", hint: "Altitudes on the HUD, readouts, mission / rally altitudes, SITL ground", example: 120, base: 0 },
  { q: "dist", label: "Distance", hint: "Distance to waypoint / home, mission legs and length, map measuring", example: 2500, base: 0 },
  { q: "short", label: "Radius / short distance", hint: "Loiter, acceptance and fence radii, crosstrack error, WP Radius", example: 60, base: 0 },
  { q: "vspeed", label: "Vertical speed", hint: "Climb / descent rate", example: 2.5, base: 1 },
];

export function SystemSettings() {
  const units = useUnits();
  const coords = useCoordFormat();
  return (
    <div className="system-settings">
      <h2>System</h2>
      <section>
        <div className="system-head">
          <h3>Units</h3>
          <button onClick={resetUnits} title="Meters and meters per second everywhere">
            Reset to metric
          </button>
        </div>
        <p className="muted small">
          Used everywhere MCS shows or takes a value: DATA, PLAN, the HUD and the maps. What is sent to the vehicle (missions, fences, rally points, commands)
          is always in the vehicle's own units, meters and m/s, and parameters are never converted.
        </p>
        <div className="system-units">
          {ROWS.map((r) => (
            <label key={r.q} className="system-unit-row" title={r.hint}>
              <span className="system-unit-label">
                {r.label}
                <span className="muted small">{r.hint}</span>
              </span>
              <select value={units[r.q]} onChange={(e) => setUnit(r.q, e.target.value)}>
                {UNIT_CHOICES[r.q].map((u) => (
                  <option key={u.id} value={u.id}>
                    {u.name}
                  </option>
                ))}
              </select>
              <span className="system-unit-example muted" title="Example">
                {formatQ(r.q, r.example, r.base, units)}
              </span>
            </label>
          ))}
          <label
            className="system-unit-row"
            title="Map cursor readout and right-click menu, the mission table (DMS / UTM / MGRS: one position column instead of Lat and Lon), Fly To Here, guided target, SIMULATION start position. Right-click a position in the mission table to enter or copy it in another format. Plans, files and the vehicle always use degrees."
          >
            <span className="system-unit-label">
              Position
              <span className="muted small">Maps, mission table, Fly To Here, SIM start (e.g. {formatPosition(41.8594, -87.6085, 4, coords)})</span>
            </span>
            <select value={coords} onChange={(e) => setCoordFormat(e.target.value as CoordFormat)}>
              {COORD_FORMATS.map((f) => (
                <option key={f.id} value={f.id}>
                  {f.name}
                </option>
              ))}
            </select>
            <span />
          </label>
        </div>
      </section>
      <MissionPlanningSetting />
      {/* The web planner: no PC to keep awake, no data folder, no vehicle. Google / Bing, tile servers
          and parameter dictionaries: SYSTEM > Online services. The web demo has a vehicle: its GCS ID. */}
      {/* A web browser showing another PC's MCS: what is MCS's on that PC is set there; units,
          spoken alerts and the theme are this browser's own. */}
      {!WEB && !REMOTE && <AutoReconnectSetting />}
      {!PLANNER && !REMOTE && <GcsSysidSetting />}
      {!WEB && (
        <>
          {!REMOTE && <KeepAwakeSetting />}
          <SpokenAlertsSetting />
          {!REMOTE && <TlogSetting />}
          {!REMOTE && <DataFolderSection />}
        </>
      )}
      {REMOTE && (
        <section className="system-section" title={ON_THE_PC}>
          <div className="system-head">
            <h3>On the MCS PC</h3>
          </div>
          <p className="muted small">
            Reconnecting a serial link, this GCS's system id, sleep and screen lock, telemetry logs and the map and terrain data folder are MCS's own on the PC
            this browser shows: they are set there. Units, spoken alerts and the theme here are this browser's.
          </p>
        </section>
      )}
      {DEMO && <NotInDemoSettings />}
      <ThemeSection />
    </div>
  );
}

/** The web demo: the settings above that the desktop app has (the same order), named so they are
 *  known, marked as not in the demo. */
const DESKTOP_SETTINGS: { title: string; what: string }[] = [
  { title: "Connection", what: "Reconnect by itself after a serial link drops" },
  { title: "Sleep and screen lock", what: "Keep Windows awake while a vehicle is connected" },
  { title: "Spoken alerts", what: "Armed, mode, battery, failsafes and messages, read out" },
  { title: "Telemetry logs", what: "Record every flight, and where" },
  { title: "Map and terrain data", what: "The folder map tiles and terrain are kept in, for flying offline, and SRTM or Terrain Tiles for ground heights" },
];

function NotInDemoSettings() {
  return (
    <section className="system-section not-in-demo-settings" title={NOT_IN_DEMO_TITLE}>
      <div className="system-head">
        <h3>In the desktop app</h3>
        <NotInDemoTag />
      </div>
      <ul>
        {DESKTOP_SETTINGS.map((s) => (
          <li key={s.title}>
            <b>{s.title}</b> <span className="muted small">{s.what}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

const LAYER_LABELS: Record<string, string> = {
  EoxS2Cloudless: "Sentinel-2 satellite",
  UsgsImagery: "USGS imagery",
  UsgsTopo: "USGS Topo",
  OpenStreetMap: "OpenStreetMap",
  GoogleSatelliteMap: "Google Satellite",
  GoogleHybridMap: "Google Hybrid labels",
  GoogleMap: "Google Map",
  BingSatelliteMap: "Bing Satellite",
  BingHybridMap: "Bing Hybrid",
  FaaVfrSectional: "FAA VFR Sectional",
};

/** A cache folder's name for the user: a built-in layer's label or a tile server's name. */
function layerLabel(folder: string): string {
  if (LAYER_LABELS[folder]) return LAYER_LABELS[folder];
  const server = folder.startsWith(CUSTOM_PREFIX) ? customServersStore.get().find((s) => `${CUSTOM_PREFIX}${s.id}` === folder) : undefined;
  return server?.name ?? folder;
}

/** Where map tiles and terrain are read from: the default data folder (the installer's choice,
 *  else Mission Planner's, else %ProgramData%\MCS; setting value "missionPlanner" kept for
 *  saved settings) or a custom one laid out the same way. */
function DataFolderSection() {
  const { info } = useStore(dataDirStore);
  const [setting, setLocal] = useState(getDataDirSetting);
  const [draft, setDraft] = useState(setting.custom);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const choose = (s: DataDirSetting) => {
    setLocal(s);
    setDraft(s.custom);
    setBusy(true);
    setError(null);
    setDataDirSetting(s)
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  const commitDraft = () => {
    if (draft.trim() !== setting.custom.trim()) choose({ source: "custom", custom: draft.trim() });
  };
  const browse = async () => {
    const dir = await open({ directory: true, multiple: false, defaultPath: setting.custom || info?.defaultDir });
    if (typeof dir === "string") choose({ source: "custom", custom: dir });
  };

  const custom = setting.source === "custom";
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>Map and terrain data</h3>
      </div>
      <p className="muted small">
        Where map tiles and terrain heights are read from, and where map tiles downloaded while Online are saved. A custom folder must be laid out like Mission
        Planner's, as MPDataFetcher packages it: <code>gmapcache\TileDBv3\…</code> for map tiles and <code>srtm\*.hgt</code> for terrain (MCS keeps the AWS
        Terrain Tiles in <code>terrarium\</code> beside them).
      </p>
      <div className="system-choices">
        <label className="system-choice">
          <input type="radio" name="data-dir" checked={!custom} onChange={() => choose({ ...setting, source: "missionPlanner" })} />
          <span className="system-choice-text">
            <b>Default folder</b>
            <span className="muted small system-path-text">{info?.defaultDir ?? "%ProgramData%\\Mission Planner"}</span>
            <span className="muted small">Chosen when MCS was installed; otherwise Mission Planner's folder if it is installed, else %ProgramData%\MCS.</span>
          </span>
        </label>
        <label className="system-choice">
          <input type="radio" name="data-dir" checked={custom} onChange={() => choose({ ...setting, source: "custom" })} />
          <span className="system-choice-text">
            <b>Custom folder</b>
          </span>
        </label>
        <div className="system-path-row">
          <input
            type="text"
            value={draft}
            placeholder="Folder that holds gmapcache and srtm"
            spellCheck={false}
            disabled={!custom}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={commitDraft}
            onKeyDown={(e) => {
              if (e.key === "Enter") commitDraft();
              if (e.key === "Escape") setDraft(setting.custom);
            }}
          />
          <button disabled={!custom} onClick={() => browse().catch((e) => setError(String(e)))}>
            Browse…
          </button>
        </div>
      </div>
      <DataFolderStatus info={info} setting={setting} busy={busy} error={error} />
      <TerrainSourceSetting />
    </section>
  );
}

function DataFolderStatus(props: { info: DataDirInfo | null; setting: DataDirSetting; busy: boolean; error: string | null }) {
  const { info, setting, busy, error } = props;
  if (error) return <div className="system-status bad">Could not switch folder: {error}</div>;
  if (busy || !info) return <div className="system-status muted">Checking the folder…</div>;
  const lines: { ok: boolean; text: string }[] = [];
  if (setting.source === "custom" && !dataDirFor(setting)) {
    lines.push({ ok: false, text: "Choose a folder. Until then the default folder is used." });
  }
  if (!info.exists) {
    lines.push({
      ok: false,
      text: setting.source === "custom" ? `${info.dir} doesn't exist.` : `${info.dir} doesn't exist yet: it is created when map tiles are downloaded.`,
    });
  } else {
    const layers = info.mapLayers;
    lines.push(
      layers === null
        ? { ok: false, text: "No map tiles here (no gmapcache\\TileDBv3\\en folder)." }
        : layers.length === 0
          ? { ok: false, text: "The map cache is empty." }
          : { ok: true, text: `Map tiles: ${layers.map(layerLabel).join(", ")}` },
    );
    const t = info.terrainTiles;
    lines.push(
      t === null
        ? { ok: false, text: "No terrain here (no srtm folder)." }
        : t === 0
          ? { ok: false, text: "No terrain tiles (.hgt) in the srtm folder." }
          : { ok: true, text: `Terrain: ${t} tile${t === 1 ? "" : "s"} (.hgt)` },
    );
    // The AWS Terrain Tiles: only once there are some (MCS makes the folder when it downloads one).
    const a = info.terrariumTiles;
    if (a) lines.push({ ok: true, text: `Terrain Tiles (AWS): ${a} tile${a === 1 ? "" : "s"}` });
    // A common slip: picking the gmapcache / srtm folder itself instead of the one holding both.
    if (layers === null && t === null && /[\\/](gmapcache|TileDBv3|srtm)[\\/]?$/i.test(info.dir)) {
      lines.push({ ok: false, text: "Pick the folder that contains gmapcache and srtm, not one of them." });
    }
  }
  return (
    <div className="system-status">
      {lines.map((l, i) => (
        <div key={i} className={l.ok ? "good" : "warn"}>
          {l.ok ? "✓" : "⚠"} {l.text}
        </div>
      ))}
    </div>
  );
}
