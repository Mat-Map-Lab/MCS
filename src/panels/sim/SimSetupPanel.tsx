// SIMULATE "Simulator" panel: start ArduPilot SITL (bundled with the installer, else downloaded
// on first use, like Mission Planner; or the user's own program) at the start position typed here
// or set from a map's right-click menu, with optional extra command-line arguments, then connect to it
// automatically. Its messages go to the Simulator Log panel.
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../../core/api";
import { dataDirStore } from "../../core/dataDir";
import { terrainStore } from "../../core/terrainSource";
import { useStore } from "../../core/store";
import { logMessage } from "../../core/telemetry";
import type { SitlChannel, SitlFrame, SitlFrameInfo } from "../../core/types";
import { convert, unit, useUnits } from "../../core/units";
import { type CoordFormat, useCoordFormat } from "../../core/coords";
import { UnitInput } from "../../shell/UnitInput";
import { sitlLog, sitlStore } from "../../sim/sitlStore";
import { vehicleSvg } from "../map/vehicleIcon";
import { PosCell, PositionCell, PositionMenu, type PositionMenuAt, positionMenuAt, positionParts } from "../plan/PositionCells";
import { FLYING_SITES, siteOf, siteStart } from "./flyingSites";
import { CHANNELS, VEHICLES, getSimOptions, realFlightHost, setSimStart, useSimOptions, withRealFlight } from "./simOptions";
import "./simSetup.css";
import { WEB } from "../../core/platform";

// The physics models never change while MCS runs: asked once, shared by every copy of the panel.
let framesOnce: Promise<SitlFrameInfo[]> | null = null;
function useFrames(): SitlFrameInfo[] {
  const [frames, setFrames] = useState<SitlFrameInfo[]>([]);
  useEffect(() => {
    let canceled = false;
    framesOnce ??= api.sitlFrames();
    framesOnce
      .then((f) => !canceled && setFrames(f))
      .catch((e) => {
        framesOnce = null;
        const error = String(e);
        sitlLog(t`Could not list the physics models: ${error}`);
      });
    return () => {
      canceled = true;
    };
  }, []);
  return frames;
}

/** The ground altitude's placeholder: the terrain height there (as shown). */
function terrainPlaceholder(height: string): string {
  return t`${height} (terrain)`;
}

/** Where the simulator starts, entered as positions are in the mission table (PositionCells.tsx). A
 *  new place takes its ground altitude from terrain, as when set on a map. */
function StartPosition({ lat, lon, disabled }: { lat: number; lon: number; disabled: boolean }) {
  const format = useCoordFormat();
  const box = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<PositionMenuAt | null>(null);
  /** Being entered in a format chosen from the right-click menu. */
  const [editAs, setEditAs] = useState<CoordFormat | null>(null);
  const commit = (pos: { lat?: number; lon?: number }) => {
    const now = getSimOptions();
    setSimStart(pos.lat ?? now.homeLat, pos.lon ?? now.homeLon);
  };
  const title = t`Start position`;
  return (
    <div className="field sim-start">
      <Trans>
        Start position <span className="muted">(or right-click the map)</span>
      </Trans>
      <div
        ref={box}
        className="row"
        onContextMenu={(e) => {
          e.preventDefault();
          setMenu(positionMenuAt(e, lat, lon));
        }}
      >
        {editAs ? (
          <PosCell
            lat={lat}
            lon={lon}
            format={editAs}
            autoEdit
            label={title}
            disabled={disabled}
            onCommit={(la, lo) => commit({ lat: la, lon: lo })}
            onDone={() => setEditAs(null)}
          />
        ) : (
          positionParts(format).map((part) => (
            <PositionCell
              key={part}
              part={part}
              lat={lat}
              lon={lon}
              format={format}
              label={part === "lat" ? t`Start latitude` : part === "lon" ? t`Start longitude` : title}
              disabled={disabled}
              onCommit={commit}
            />
          ))
        )}
      </div>
      {menu && <PositionMenu at={menu} title={title} container={box.current} disabled={disabled} onEnterAs={setEditAs} onClose={() => setMenu(null)} />}
    </div>
  );
}

export function SimSetupPanel() {
  const [opts, set] = useSimOptions();
  const allFrames = useFrames();
  const frames = allFrames.filter((f) => f.vehicle === opts.vehicle);
  // In a browser (the web demo) only the vehicles it simulates; the desktop app offers them all.
  const vehicles = WEB ? VEHICLES.filter((v) => allFrames.some((f) => f.vehicle === v.id)) : VEHICLES;
  const frame = opts.frame ?? frames.find((f) => f.default)?.frame ?? "";
  const realFlight = realFlightHost(opts.extraArgs ?? "");
  const site = siteOf(opts);
  const units = useUnits();
  const altUnit = unit("alt", units).label;
  const [update, setUpdate] = useState(false);
  const [ground, setGround] = useState<number | null | undefined>(undefined);
  const sitl = useStore(sitlStore);

  // The terrain height at home (again if the data folder or the terrain source changes).
  const dataDir = useStore(dataDirStore).info?.dir;
  const terrain = useStore(terrainStore);
  useEffect(() => {
    let canceled = false;
    api
      .terrainElevations([[opts.homeLat, opts.homeLon]], "sitl")
      .then(([h]) => !canceled && setGround(h))
      .catch(() => !canceled && setGround(null));
    return () => {
      canceled = true;
    };
  }, [opts.homeLat, opts.homeLon, dataDir, terrain]);

  const start = async () => {
    sitlStore.update((s) => ({ ...s, starting: true, log: [] }));
    const vehicle = VEHICLES.find((v) => v.id === opts.vehicle)?.label ?? opts.vehicle;
    sitlLog(t`Starting ${vehicle} simulator`);
    try {
      await api.sitlStart({
        ...opts,
        customBinary: opts.customBinary?.trim() || null,
        paramsFile: opts.paramsFile?.trim() || null,
        extraArgs: opts.extraArgs ?? "",
        update,
      });
      sitlLog(t`Ready: MCS is connected to the simulator.`, { starting: false });
      setUpdate(false);
    } catch (e) {
      const error = String(e);
      sitlLog(t`Failed: ${error}`, { starting: false, running: false, progress: null });
      logMessage(t`SITL failed: ${error}`, 3);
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
      filters: [
        { name: t`SITL program`, extensions: ["exe", "elf"] },
        { name: t`All files`, extensions: ["*"] },
      ],
    });
    if (typeof file === "string") set({ customBinary: file });
  };
  const paramsFile = opts.paramsFile?.trim() || "";
  const browseParams = async () => {
    const file = await open({
      multiple: false,
      directory: false,
      defaultPath: paramsFile || undefined,
      filters: [
        { name: t`Parameter files`, extensions: ["parm", "param"] },
        { name: t`All files`, extensions: ["*"] },
      ],
    });
    if (typeof file === "string") set({ paramsFile: file });
  };

  return (
    <div className="sim-options">
      <div className="sim-vehicles">
        {vehicles.map((v) => (
          <button
            key={v.id}
            className={opts.vehicle === v.id ? "active" : ""}
            disabled={busy}
            onClick={() => set(v.id === opts.vehicle ? {} : { vehicle: v.id, frame: null })}
          >
            <span dangerouslySetInnerHTML={{ __html: vehicleSvg(v.icon, opts.vehicle === v.id ? "#8cc63f" : "#d0d0d0") }} />
            {v.label}
          </button>
        ))}
      </div>

      <label
        className="field"
        title={
          realFlight !== null
            ? t`With RealFlight, RealFlight's aircraft gives the physics; this still picks the default parameters.`
            : t`SITL's built-in physics model for this vehicle (ArduPilot's frame name in brackets). Each model keeps its own parameters.`
        }
      >
        <Trans>Physics model</Trans>
        <select value={frame} disabled={busy || frames.length === 0} onChange={(e) => set({ frame: e.target.value as SitlFrame })}>
          {frames.map((f) => (
            <option key={f.frame} value={f.frame}>
              {f.label} ({f.frame})
            </option>
          ))}
        </select>
      </label>

      {/* Which ArduPilot to download, a program of your own, its arguments: SITL on the PC only. */}
      {!WEB && (
        <label className="field">
          <Trans context="ArduPilot release channel">Release</Trans>
          <select value={opts.channel} disabled={busy || !!custom} onChange={(e) => set({ channel: e.target.value as SitlChannel })}>
            {CHANNELS.map((c) => (
              <option key={c.id} value={c.id}>
                {c.label}
              </option>
            ))}
          </select>
        </label>
      )}

      <label className="field" title={t`Places of RealFlight's airports in the real world: sets the start position, ground altitude and heading below.`}>
        <Trans>Flying site (RealFlight)</Trans>
        <select
          value={site?.id ?? ""}
          disabled={busy}
          onChange={(e) => {
            const picked = FLYING_SITES.find((f) => f.id === e.target.value);
            if (picked) set(siteStart(picked));
          }}
        >
          <option value="" disabled>
            {t({ message: "Custom", context: "simulator start position: not one of the listed flying sites" })}
          </option>
          {FLYING_SITES.map((f) => (
            <option key={f.id} value={f.id}>
              {f.name}
            </option>
          ))}
        </select>
      </label>

      <StartPosition lat={opts.homeLat} lon={opts.homeLon} disabled={busy} />
      <label className="field">
        <Trans>Ground altitude ({altUnit} AMSL)</Trans>
        <div className="row">
          <UnitInput
            q="alt"
            disabled={busy}
            placeholder={ground != null ? terrainPlaceholder(convert("alt", ground, units).toFixed(0)) : "0"}
            value={opts.homeAlt}
            onChange={(si) => set({ homeAlt: si })}
            style={{ width: 110 }}
          />
          <span className="muted">
            {opts.homeAlt !== null
              ? t({ message: "manual", context: "ground altitude typed by the user" })
              : ground != null
                ? t`from terrain cache`
                : t`no terrain data here: 0 ${altUnit}`}
          </span>
        </div>
      </label>
      <div className="row">
        <label
          className="field"
          title={
            realFlight !== null
              ? t`With RealFlight: the way RealFlight's aircraft faces where it starts. MCS turns RealFlight's world to match, so the heading and track on the map are true.`
              : undefined
          }
        >
          <Trans>Heading (°)</Trans>
          <input type="number" disabled={busy} value={opts.heading} style={{ width: 70 }} onChange={(e) => set({ heading: Number(e.target.value) || 0 })} />
        </label>
        <label className="field">
          <Trans>Speed-up</Trans>
          <select
            value={realFlight !== null ? 1 : opts.speedup}
            disabled={busy || realFlight !== null}
            title={realFlight !== null ? t`RealFlight runs in real time` : undefined}
            onChange={(e) => set({ speedup: Number(e.target.value) })}
          >
            {[1, 2, 3, 5, 10].map((s) => (
              <option key={s} value={s}>
                {s}×
              </option>
            ))}
          </select>
        </label>
      </div>
      <label title={t`Reset the simulated vehicle's parameters to defaults`}>
        <input type="checkbox" checked={opts.wipe} disabled={busy} onChange={(e) => set({ wipe: e.target.checked })} /> <Trans>Reset parameters</Trans>
      </label>
      {!WEB && (
        <label title={t`Download the simulator again even if it is already cached`}>
          <input type="checkbox" checked={update} disabled={busy} onChange={(e) => setUpdate(e.target.checked)} /> <Trans>Re-download simulator</Trans>
        </label>
      )}

      {!WEB && (
        <div className="sim-advanced">
          <label
            className="field"
            title={t`Run your own SITL build (a Windows .exe, or an ArduPilot .elf) instead of the downloaded one. The vehicle buttons still choose the model and default parameters.`}
          >
            <Trans>
              Custom SITL program <span className="muted">(optional)</span>
            </Trans>
            <div className="row">
              <input
                type="text"
                className="sim-path"
                value={opts.customBinary ?? ""}
                placeholder={t`Use the downloaded simulator`}
                title={custom || undefined}
                spellCheck={false}
                disabled={busy}
                onChange={(e) => set({ customBinary: e.target.value })}
              />
              <button
                disabled={busy}
                onClick={() =>
                  browseCustom().catch((e) => {
                    const error = String(e);
                    sitlLog(t`Browse failed: ${error}`);
                  })
                }
              >
                <Trans>Browse…</Trans>
              </button>
              {custom && (
                <button disabled={busy} title={t`Use the downloaded simulator again`} onClick={() => set({ customBinary: null })}>
                  ✕
                </button>
              )}
            </div>
            {custom && (
              <span className="muted small">
                <Trans>Release is ignored; runtime files still come from the stable release.</Trans>
              </span>
            )}
          </label>
          <label
            className="field"
            title={t`Loaded when the simulator starts, after the physics model's default parameters, so its values win. With RealFlight: the .parm file that comes with ArduPilot's RealFlight model.`}
          >
            <Trans>
              Parameter file <span className="muted">(optional)</span>
            </Trans>
            <div className="row">
              <input
                type="text"
                className="sim-path"
                value={opts.paramsFile ?? ""}
                placeholder={t`The physics model's defaults only`}
                title={paramsFile || undefined}
                spellCheck={false}
                disabled={busy}
                onChange={(e) => set({ paramsFile: e.target.value })}
              />
              <button
                disabled={busy}
                onClick={() =>
                  browseParams().catch((e) => {
                    const error = String(e);
                    sitlLog(t`Browse failed: ${error}`);
                  })
                }
              >
                <Trans>Browse…</Trans>
              </button>
              {paramsFile && (
                <button disabled={busy} title={t`Use the physics model's defaults only`} onClick={() => set({ paramsFile: null })}>
                  ✕
                </button>
              )}
            </div>
            {paramsFile && !opts.wipe && (
              <span className="muted small">
                <Trans>Values already saved on the simulated vehicle stay. Tick Reset parameters to start from this file.</Trans>
              </span>
            )}
          </label>
          <label
            className="field"
            title={t`Added to the end of the simulator's command line, as Mission Planner's 'Extra command line'. Use double quotes around values with spaces.`}
          >
            <Trans>
              Extra arguments <span className="muted">(optional)</span>
            </Trans>
            <div className="row">
              <input
                type="text"
                className="sim-path"
                value={opts.extraArgs ?? ""}
                placeholder={t`e.g. --serial1 udpclient:127.0.0.1:14560`}
                spellCheck={false}
                disabled={busy}
                onChange={(e) => set({ extraArgs: e.target.value })}
              />
              <button
                disabled={busy}
                className={realFlight !== null ? "active" : ""}
                title={t`Fly RealFlight's physics (RealFlight 8.00.055 or newer, 9 or Evolution, with its RealFlight Link on): adds --model flightaxis:127.0.0.1. For RealFlight on another PC, change 127.0.0.1 to its IP address.`}
                onClick={() => set({ extraArgs: withRealFlight(opts.extraArgs ?? ""), speedup: 1 })}
              >
                RealFlight
              </button>
            </div>
            {realFlight !== null && (
              <span className="muted small">
                <Trans>
                  RealFlight at {realFlight}. RealFlight 8: version 8.00.055 or newer (the link is always on). RealFlight 9: turn on RealFlight Link in Settings
                  &gt; Physics; Evolution: Esc &gt; Settings &gt; Physics &gt; Quality. Set both "Pause Sim…" options to No. After Start, reset the aircraft in
                  RealFlight (spacebar).
                </Trans>{" "}
                <Trans>
                  Pick the model's .parm file as Parameter file above. The flight mode follows your controller's channel 8 switch in RealFlight: at the start
                  and whenever it moves.
                </Trans>{" "}
                <Trans>
                  To see RealFlight's field on the map, open the same airport in RealFlight as Flying site here: the start position is where RealFlight puts the
                  aircraft, the heading the way it faces there.
                </Trans>
              </span>
            )}
          </label>
        </div>
      )}

      <div className="sim-footer">
        <div className="row sim-buttons">
          <button className="primary big" disabled={busy} onClick={start}>
            {sitl.running ? t({ message: "Restart", context: "restart the simulator" }) : t({ message: "Start", context: "start the simulator" })}
          </button>
          <button className="danger big" disabled={!sitl.running && !busy} onClick={stop}>
            <Trans context="stop the simulator">Stop</Trans>
          </button>
        </div>
        {sitl.progress !== null && busy && (
          <div className="progress">
            <div className="progress-bar" style={{ width: `${Math.round(sitl.progress * 100)}%` }} />
            <span>
              {sitl.message} {Math.round(sitl.progress * 100)}%
            </span>
          </div>
        )}
      </div>
    </div>
  );
}
