// SETTINGS > General: settings of MCS itself (not the vehicle).
//  - The language of MCS's text (LanguageSetting, core/i18n.ts).
//  - Display units, chosen per quantity. They change only what is shown and typed in: missions,
//    fences, rally points and everything else sent to the vehicle stay in its units (meters,
//    m/s), and parameters are never converted.
//  - How positions are shown: decimal degrees, UTM or MGRS (core/coords.ts).
//  - Mission planning: the terrain caution distance (MissionPlanningSetting).
//  - The data folder that map tiles and terrain come from (core/dataDir.ts), which terrain
//    answers ground heights (TerrainSourceSetting, core/terrainSource.ts), how much memory it may
//    take (TerrainMemorySetting, core/terrainMemory.ts), and how far the 3D views show it
//    (TerrainRadiusSetting, panels/map3d/terrainRadius.ts).
//  - Reconnecting by itself after a serial link drops (AutoReconnectSetting).
//  - The MAVLink system id MCS sends with (GcsSysidSetting).
//  - Keeping Windows awake while a vehicle is connected (KeepAwakeSetting).
//  - Spoken alerts and the voice (SpokenAlertsSetting).
//  - Recording telemetry logs, and where (TlogSetting).
import { useState } from "react";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { open } from "@tauri-apps/plugin-dialog";
import { DEMO, PLANNER, REMOTE, WEB, onThePc } from "../core/platform";
import { NotInDemoTag, notInDemoTitle } from "../shell/NotInDemo";
import { type DataDirSetting, dataDirFor, dataDirStore, getDataDirSetting, setDataDirSetting } from "../core/dataDir";
import { useStore } from "../core/store";
import type { DataDirInfo } from "../core/types";
import { type Quantity, UNIT_CHOICES, formatQ, resetUnits, setUnit, useUnits } from "../core/units";
import { COORD_FORMATS, type CoordFormat, formatPosition, setCoordFormat, useCoordFormat } from "../core/coords";
import { ThemeSection } from "./ThemeSettings";
import { LanguageSetting } from "./LanguageSetting";
import { AutoReconnectSetting } from "./AutoReconnectSetting";
import { GcsSysidSetting } from "./GcsSysidSetting";
import { KeepAwakeSetting } from "./KeepAwakeSetting";
import { SpokenAlertsSetting } from "./SpokenAlertsSetting";
import { MissionPlanningSetting } from "./MissionPlanningSetting";
import { TlogSetting } from "./TlogSetting";
import { TerrainSourceSetting } from "./TerrainSourceSetting";
import { TerrainMemorySetting } from "./TerrainMemorySetting";
import { TerrainRadiusSetting } from "./TerrainRadiusSetting";
import { CUSTOM_PREFIX, customServersStore } from "../panels/map/customTiles";
import "./system.css";

// Labels are getters: `t` runs when the row is shown, in the language of the moment.
const ROWS: { q: Quantity; label: string; hint: string; example: number; base: number }[] = [
  {
    q: "speed",
    get label() {
      return t`Speed`;
    },
    get hint() {
      return t`Air and ground speed, wind, mission speed changes`;
    },
    example: 25,
    base: 1,
  },
  {
    q: "alt",
    get label() {
      return t`Altitude`;
    },
    get hint() {
      return t`Altitudes on the HUD, readouts, mission / rally altitudes, SITL ground`;
    },
    example: 120,
    base: 0,
  },
  {
    q: "dist",
    get label() {
      return t`Distance`;
    },
    get hint() {
      return t`Distance to waypoint / home, mission legs and length, map measuring`;
    },
    example: 2500,
    base: 0,
  },
  {
    q: "short",
    get label() {
      return t`Radius / short distance`;
    },
    get hint() {
      return t`Loiter, acceptance and fence radii, crosstrack error, WP Radius`;
    },
    example: 60,
    base: 0,
  },
  {
    q: "vspeed",
    get label() {
      return t`Vertical speed`;
    },
    get hint() {
      return t`Climb / descent rate`;
    },
    example: 2.5,
    base: 1,
  },
];

export function SystemSettings() {
  const units = useUnits();
  const coords = useCoordFormat();
  const example = formatPosition(41.8594, -87.6085, 4, coords);
  return (
    <div className="system-settings">
      <h2>
        <Trans>General</Trans>
      </h2>
      <LanguageSetting />
      <section>
        <div className="system-head">
          <h3>
            <Trans>Units</Trans>
          </h3>
          <button onClick={resetUnits} title={t`Meters and meters per second everywhere`}>
            <Trans>Reset to metric</Trans>
          </button>
        </div>
        <p className="muted small">
          <Trans>
            Used everywhere MCS shows or takes a value: DATA, PLAN, the HUD and the maps. What is sent to the vehicle (missions, fences, rally points, commands)
            is always in the vehicle's own units, meters and m/s, and parameters are never converted.
          </Trans>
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
              <span className="system-unit-example muted" title={t`Example`}>
                {formatQ(r.q, r.example, r.base, units)}
              </span>
            </label>
          ))}
          <label
            className="system-unit-row"
            title={t`Map cursor readout and right-click menu, the mission table (DMS / UTM / MGRS: one position column instead of Lat and Lon), Fly To Here, guided target, SIMULATE start position. Right-click a position in the mission table to enter or copy it in another format. Plans, files and the vehicle always use degrees.`}
          >
            <span className="system-unit-label">
              <Trans>Position</Trans>
              <span className="muted small">
                <Trans>Maps, mission table, Fly To Here, SIM start (e.g. {example})</Trans>
              </span>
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
          and parameter dictionaries: SETTINGS > Online services. The web demo has a vehicle: its GCS ID. */}
      {/* A web browser showing another PC's MCS: what is MCS's on that PC is set there; the
          language, units, spoken alerts and the theme are this browser's own. */}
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
        <section className="system-section" title={onThePc()}>
          <div className="system-head">
            <h3>
              <Trans>On the MCS PC</Trans>
            </h3>
          </div>
          <p className="muted small">
            <Trans>
              Reconnecting a serial link, this GCS's system id, sleep and screen lock, telemetry logs and the map and terrain data are MCS's own on the PC this
              browser shows: they are set there. The language, units, spoken alerts and the theme here are this browser's.
            </Trans>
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
const desktopSettings = (): { title: string; what: string }[] => [
  { title: t`Connection`, what: t`Reconnect by itself after a serial link drops` },
  { title: t`Sleep and screen lock`, what: t`Keep Windows awake while a vehicle is connected` },
  { title: t`Spoken alerts`, what: t`Armed, mode, battery, failsafes and messages, read out` },
  { title: t`Telemetry logs`, what: t`Record every flight, and where` },
  {
    title: t`Map and terrain data`,
    what: t`The folder map tiles and terrain are kept in, for flying offline, SRTM or Terrain Tiles for ground heights, and how far the 3D views show terrain`,
  },
];

function NotInDemoSettings() {
  return (
    <section className="system-section not-in-demo-settings" title={notInDemoTitle()}>
      <div className="system-head">
        <h3>
          <Trans>In the desktop app</Trans>
        </h3>
        <NotInDemoTag />
      </div>
      <ul>
        {desktopSettings().map((s) => (
          <li key={s.title}>
            <b>{s.title}</b> <span className="muted small">{s.what}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

const layerLabels = (): Record<string, string> => ({
  EoxS2Cloudless: t`Sentinel-2 satellite`,
  UsgsImagery: t`USGS imagery`,
  UsgsTopo: t`USGS Topo`,
  OpenStreetMap: "OpenStreetMap",
  GoogleSatelliteMap: t`Google Satellite`,
  GoogleHybridMap: t`Google Hybrid labels`,
  GoogleMap: t`Google Map`,
  BingSatelliteMap: t`Bing Satellite`,
  BingHybridMap: t`Bing Hybrid`,
  FaaVfrSectional: t`FAA VFR Sectional`,
});

/** A cache folder's name for the user: a built-in layer's label or a tile server's name. */
function layerLabel(folder: string): string {
  const label = layerLabels()[folder];
  if (label) return label;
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
        <h3>
          <Trans>Map and terrain data</Trans>
        </h3>
      </div>
      <p className="muted small">
        <Trans>
          Where map tiles and terrain heights are read from, and where map tiles downloaded while Online are saved. A custom folder must be laid out like
          Mission Planner's, as MPDataFetcher packages it: <code>gmapcache\TileDBv3\…</code> for map tiles and <code>srtm\*.hgt</code> for terrain (MCS keeps
          the AWS Terrain Tiles in <code>terrarium\</code> beside them).
        </Trans>
      </p>
      <div className="system-choices">
        <label className="system-choice">
          <input type="radio" name="data-dir" checked={!custom} onChange={() => choose({ ...setting, source: "missionPlanner" })} />
          <span className="system-choice-text">
            <b>
              <Trans>Default folder</Trans>
            </b>
            <span className="muted small system-path-text">{info?.defaultDir ?? "%ProgramData%\\Mission Planner"}</span>
            <span className="muted small">
              <Trans>Chosen when MCS was installed; otherwise Mission Planner's folder if it is installed, else %ProgramData%\MCS.</Trans>
            </span>
          </span>
        </label>
        <label className="system-choice">
          <input type="radio" name="data-dir" checked={custom} onChange={() => choose({ ...setting, source: "custom" })} />
          <span className="system-choice-text">
            <b>
              <Trans>Custom folder</Trans>
            </b>
          </span>
        </label>
        <div className="system-path-row">
          <input
            type="text"
            value={draft}
            placeholder={t`Folder that holds gmapcache and srtm`}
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
            <Trans>Browse…</Trans>
          </button>
        </div>
      </div>
      <DataFolderStatus info={info} setting={setting} busy={busy} error={error} />
      <TerrainSourceSetting />
      <TerrainMemorySetting />
      <TerrainRadiusSetting />
    </section>
  );
}

function DataFolderStatus(props: { info: DataDirInfo | null; setting: DataDirSetting; busy: boolean; error: string | null }) {
  const { info, setting, busy, error } = props;
  if (error)
    return (
      <div className="system-status bad">
        <Trans>Could not switch folder: {error}</Trans>
      </div>
    );
  if (busy || !info)
    return (
      <div className="system-status muted">
        <Trans>Checking the folder…</Trans>
      </div>
    );
  const lines: { ok: boolean; text: string }[] = [];
  if (setting.source === "custom" && !dataDirFor(setting)) {
    lines.push({ ok: false, text: t`Choose a folder. Until then the default folder is used.` });
  }
  if (!info.exists) {
    const dir = info.dir;
    lines.push({
      ok: false,
      text: setting.source === "custom" ? t`${dir} doesn't exist.` : t`${dir} doesn't exist yet: it is created when map tiles are downloaded.`,
    });
  } else {
    const layers = info.mapLayers;
    const names = layers?.map(layerLabel).join(", ") ?? "";
    lines.push(
      layers === null
        ? { ok: false, text: t`No map tiles here (no gmapcache\\TileDBv3\\en folder).` }
        : layers.length === 0
          ? { ok: false, text: t`The map cache is empty.` }
          : { ok: true, text: t`Map tiles: ${names}` },
    );
    const tiles = info.terrainTiles;
    lines.push(
      tiles === null
        ? { ok: false, text: t`No terrain here (no srtm folder).` }
        : tiles === 0
          ? { ok: false, text: t`No terrain tiles (.hgt) in the srtm folder.` }
          : { ok: true, text: plural(tiles, { one: "Terrain: # tile (.hgt)", other: "Terrain: # tiles (.hgt)" }) },
    );
    // The AWS Terrain Tiles: only once there are some (MCS makes the folder when it downloads one).
    const a = info.terrariumTiles;
    if (a) lines.push({ ok: true, text: plural(a, { one: "Terrain Tiles (AWS): # tile", other: "Terrain Tiles (AWS): # tiles" }) });
    // A common slip: picking the gmapcache / srtm folder itself instead of the one holding both.
    if (layers === null && tiles === null && /[\\/](gmapcache|TileDBv3|srtm)[\\/]?$/i.test(info.dir)) {
      lines.push({ ok: false, text: t`Pick the folder that contains gmapcache and srtm, not one of them.` });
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
