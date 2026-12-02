// SIMULATION screen: start ArduPilot SITL (bundled with the installer, else downloaded on first
// use, like Mission Planner; or the user's own program) at a home position picked on the map,
// with optional extra command-line arguments, then connect to it automatically.
import { useEffect, useRef, useState } from "react";
import { type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { dataDirStore } from "../core/dataDir";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { logMessage } from "../core/telemetry";
import type { SitlChannel, SitlOptions, SitlVehicle } from "../core/types";
import { wrapLon } from "../mission/greatCircle";
import { MapTypeControls, createBaseMap, useMapTypeSync } from "../panels/map/baseMap";
import { vehicleSvg } from "../panels/map/vehicleIcon";
import { sitlLog, sitlStore } from "../sim/sitlStore";
import { convert, unit, useUnits } from "../core/units";
import { UnitInput } from "./UnitInput";

const VEHICLES: { id: SitlVehicle; label: string; icon: "plane" | "vtol" | "copter" | "heli" | "rover" | "boat" }[] = [
  { id: "plane", label: "Plane", icon: "plane" },
  { id: "quadPlane", label: "QuadPlane", icon: "vtol" },
  { id: "copter", label: "Copter", icon: "copter" },
  { id: "heli", label: "Heli", icon: "heli" },
  { id: "rover", label: "Rover", icon: "rover" },
  { id: "boat", label: "Boat", icon: "boat" },
];

const CHANNELS: { id: SitlChannel; label: string }[] = [
  { id: "stable", label: "Stable (latest release)" },
  { id: "beta", label: "Beta" },
  { id: "latest", label: "Latest (development)" },
];

type Saved = Omit<SitlOptions, "update">;
// Default start location: the former Meigs Field, Chicago (ArduPilot's own default is Canberra
// Model Aircraft Club; options still saved with that exact spot are moved here, see below).
export const MEIGS_FIELD = { lat: 41.85943, lon: -87.608687, alt: 181 }; // alt: field elevation (593 ft)
const OLD_DEFAULT_HOME = { lat: -35.363261, lon: 149.16523 };
const DEFAULTS: Saved = {
  vehicle: "plane",
  channel: "stable",
  homeLat: MEIGS_FIELD.lat,
  homeLon: MEIGS_FIELD.lon,
  homeAlt: MEIGS_FIELD.alt,
  heading: 0,
  speedup: 1,
  wipe: false,
  customBinary: null,
  extraArgs: "",
};

export function SimView({ active }: { active: boolean }) {
  const [opts, setOpts] = useSetting<Saved>("sim.options", DEFAULTS);
  const units = useUnits();
  const altUnit = unit("alt", units).label;
  // Options saved while the default was Canberra (never moved by the user): use the new default.
  useEffect(() => {
    if (Math.abs(opts.homeLat - OLD_DEFAULT_HOME.lat) < 1e-6 && Math.abs(opts.homeLon - OLD_DEFAULT_HOME.lon) < 1e-6) {
      setOpts({ ...opts, homeLat: MEIGS_FIELD.lat, homeLon: MEIGS_FIELD.lon, homeAlt: MEIGS_FIELD.alt });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const [update, setUpdate] = useState(false);
  const [ground, setGround] = useState<number | null | undefined>(undefined);
  const sitl = useStore(sitlStore);
  const containerRef = useRef<HTMLDivElement>(null);
  const [map, setMap] = useState<MlMap | null>(null);
  const homeMarker = useRef<Marker | null>(null);
  const optsRef = useRef(opts);
  optsRef.current = opts;
  useMapTypeSync(map);

  const set = (patch: Partial<Saved>) => setOpts({ ...optsRef.current, ...patch });

  // Map: click or drag the H marker to choose the start position.
  useEffect(() => {
    const m = createBaseMap(containerRef.current!, "sim.view");
    setMap(m);
    const el = document.createElement("div");
    el.className = "wp-marker home";
    el.textContent = "H";
    const marker = new Marker({ element: el, draggable: true })
      .setLngLat([optsRef.current.homeLon, optsRef.current.homeLat])
      .addTo(m);
    marker.on("dragend", () => {
      const p = marker.getLngLat();
      setOpts({ ...optsRef.current, homeLat: p.lat, homeLon: wrapLon(p.lng), homeAlt: null }); // new spot: ground from terrain
    });
    homeMarker.current = marker;
    m.on("click", (e: MapMouseEvent) => {
      if ((e.originalEvent.target as HTMLElement).closest(".maplibregl-marker")) return;
      setOpts({ ...optsRef.current, homeLat: e.lngLat.lat, homeLon: wrapLon(e.lngLat.lng), homeAlt: null });
    });
    return () => m.remove();
  }, []);

  // Keep marker in sync and look up the terrain height at home (again if the data folder changes).
  const dataDir = useStore(dataDirStore).info?.dir;
  useEffect(() => {
    homeMarker.current?.setLngLat([opts.homeLon, opts.homeLat]);
    let cancelled = false;
    api
      .terrainElevations([[opts.homeLat, opts.homeLon]])
      .then(([h]) => !cancelled && setGround(h))
      .catch(() => !cancelled && setGround(null));
    return () => {
      cancelled = true;
    };
  }, [opts.homeLat, opts.homeLon, dataDir]);

  // The map was created while possibly hidden; fix its size when the screen is shown.
  useEffect(() => {
    if (active) setTimeout(() => map?.resize(), 0);
  }, [active, map]);

  const start = async () => {
    sitlStore.update((s) => ({ ...s, starting: true, log: [] }));
    sitlLog(`Starting ${VEHICLES.find((v) => v.id === opts.vehicle)?.label} simulator`);
    try {
      await api.sitlStart({ ...opts, customBinary: opts.customBinary?.trim() || null, extraArgs: opts.extraArgs ?? "", update });
      sitlLog("Ready: MCS is connected to the simulator. Switch to DATA to fly.", { starting: false });
      setUpdate(false);
    } catch (e) {
      sitlLog(`Failed: ${e}`, { starting: false, running: false, progress: null });
      logMessage(`SITL failed: ${e}`, 3);
    }
  };

  const stop = async () => {
    try {
      await api.sitlStop();
    } finally {
      sitlStore.update((s) => ({ ...s, running: false, starting: false, progress: null }));
    }
  };

  const busy = sitl.starting;
  const custom = opts.customBinary?.trim() || "";
  const browseCustom = async () => {
    const file = await open({
      multiple: false,
      directory: false,
      defaultPath: custom || undefined,
      filters: [{ name: "SITL program", extensions: ["exe", "elf"] }, { name: "All files", extensions: ["*"] }],
    });
    if (typeof file === "string") set({ customBinary: file });
  };

  return (
    <div className="sim-view">
      <div className="sim-options">
        <h3>Simulator (ArduPilot SITL)</h3>
        <div className="sim-vehicles">
          {VEHICLES.map((v) => (
            <button
              key={v.id}
              className={opts.vehicle === v.id ? "active" : ""}
              disabled={busy}
              onClick={() => set({ vehicle: v.id })}
            >
              <span dangerouslySetInnerHTML={{ __html: vehicleSvg(v.icon, opts.vehicle === v.id ? "#8cc63f" : "#d0d0d0") }} />
              {v.label}
            </button>
          ))}
        </div>

        <label className="field">
          Release
          <select value={opts.channel} disabled={busy || !!custom} onChange={(e) => set({ channel: e.target.value as SitlChannel })}>
            {CHANNELS.map((c) => <option key={c.id} value={c.id}>{c.label}</option>)}
          </select>
        </label>

        <div className="field">
          Start position <span className="muted">(click the map)</span>
          <div className="mono">{opts.homeLat.toFixed(6)}, {opts.homeLon.toFixed(6)}</div>
        </div>
        <label className="field">
          Ground altitude ({altUnit} AMSL)
          <div className="row">
            <UnitInput
              q="alt"
              disabled={busy}
              placeholder={ground != null ? `${convert("alt", ground, units).toFixed(0)} (terrain)` : "0"}
              value={opts.homeAlt}
              onChange={(si) => set({ homeAlt: si })}
              style={{ width: 110 }}
            />
            <span className="muted">
              {opts.homeAlt !== null
                ? "manual"
                : ground != null
                  ? "from terrain cache"
                  : `no terrain data here: 0 ${altUnit}`}
            </span>
          </div>
        </label>
        <div className="row">
          <label className="field">
            Heading (°)
            <input type="number" disabled={busy} value={opts.heading} style={{ width: 70 }}
              onChange={(e) => set({ heading: Number(e.target.value) || 0 })} />
          </label>
          <label className="field">
            Speed-up
            <select value={opts.speedup} disabled={busy} onChange={(e) => set({ speedup: Number(e.target.value) })}>
              {[1, 2, 3, 5, 10].map((s) => <option key={s} value={s}>{s}×</option>)}
            </select>
          </label>
        </div>
        <label title="Reset the simulated vehicle's parameters to defaults">
          <input type="checkbox" checked={opts.wipe} disabled={busy} onChange={(e) => set({ wipe: e.target.checked })} /> Reset parameters
        </label>
        <label title="Download the simulator again even if it is already cached">
          <input type="checkbox" checked={update} disabled={busy} onChange={(e) => setUpdate(e.target.checked)} /> Re-download simulator
        </label>

        <div className="sim-advanced">
          <label className="field" title="Run your own SITL build (a Windows .exe, or an ArduPilot .elf) instead of the downloaded one. The vehicle buttons still choose the model and default parameters.">
            Custom SITL program <span className="muted">(optional)</span>
            <div className="row">
              <input
                type="text"
                className="sim-path"
                value={opts.customBinary ?? ""}
                placeholder="Use the downloaded simulator"
                title={custom || undefined}
                spellCheck={false}
                disabled={busy}
                onChange={(e) => set({ customBinary: e.target.value })}
              />
              <button disabled={busy} onClick={() => browseCustom().catch((e) => sitlLog(`Browse failed: ${e}`))}>Browse…</button>
              {custom && <button disabled={busy} title="Use the downloaded simulator again" onClick={() => set({ customBinary: null })}>✕</button>}
            </div>
            {custom && <span className="muted small">Release is ignored; runtime files still come from the stable release.</span>}
          </label>
          <label className="field" title="Added to the end of the simulator's command line, as Mission Planner's 'Extra command line'. Use double quotes around values with spaces.">
            Extra arguments <span className="muted">(optional)</span>
            <input
              type="text"
              className="sim-path"
              value={opts.extraArgs ?? ""}
              placeholder="e.g. --serial1 udpclient:127.0.0.1:14560"
              spellCheck={false}
              disabled={busy}
              onChange={(e) => set({ extraArgs: e.target.value })}
            />
          </label>
        </div>

        <div className="row sim-buttons">
          <button className="primary big" disabled={busy} onClick={start}>
            {sitl.running ? "Restart" : "Start"}
          </button>
          <button className="danger big" disabled={!sitl.running && !busy} onClick={stop}>Stop</button>
        </div>
        {sitl.progress !== null && busy && (
          <div className="progress">
            <div className="progress-bar" style={{ width: `${Math.round(sitl.progress * 100)}%` }} />
            <span>{sitl.message} {Math.round(sitl.progress * 100)}%</span>
          </div>
        )}
        <div className="sim-log">
          {sitl.log.length === 0 && (
            <div className="muted">
              The first start uses the simulator that came with MCS (stable Plane, Copter, Rover) or downloads it (about 15 MB) from firmware.ardupilot.org. Later starts work offline.
            </div>
          )}
          {sitl.log.map((l, i) => <div key={i}>{l}</div>)}
        </div>
      </div>
      <div className="sim-map">
        <div ref={containerRef} className="map-canvas" />
        <div className="map-toolbar"><MapTypeControls /></div>
      </div>
    </div>
  );
}
