// VEHICLE > Install Firmware (Mission Planner's Install Firmware): load ArduPilot firmware
// published on firmware.ardupilot.org (its manifest: vehicle, release, board), or an .apj / PX4
// .px4 file, onto the flight controller through its USB bootloader. Rust does it
// (mcs-firmware and src-tauri/src/firmware.rs, the same code as the mcs-flash command-line tool);
// the page polls its state. Nothing is written unless the file is for this board and fits it.
// The board starts the new firmware only when its CRC of the flash matches the file's. An update
// cut short leaves the board in its bootloader until it is flashed again.
import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { useSetting } from "../core/settings";
import { useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { FirmwareBuild, FirmwareFileInfo, FirmwareRelease, FirmwareVehicle, FlashPhase, FlashState, PortInfo, VehicleClass } from "../core/types";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { fromAutopilot, paramStore, saveFile } from "./paramStore";
import { SetupSection } from "./setupKit";
import "./installFirmware.css";

const FW_FILTERS = [{ name: "Firmware", extensions: ["apj", "px4"] }];
const PARAM_FILTERS = [{ name: "Parameter file", extensions: ["param", "parm"] }];
const POLL_MS = 250;
/** "Wait for a board to be plugged in" in the port list. */
const PLUG_IN = "";

type Source = "published" | "file";

export const VEHICLES: { id: FirmwareVehicle; label: string }[] = [
  { id: "copter", label: "Copter" },
  { id: "heli", label: "Helicopter" },
  { id: "plane", label: "Plane (and QuadPlane)" },
  { id: "rover", label: "Rover / Boat" },
  { id: "sub", label: "Sub" },
  { id: "blimp", label: "Blimp" },
  { id: "antennaTracker", label: "Antenna Tracker" },
];
export const RELEASES: { id: FirmwareRelease; label: string }[] = [
  { id: "stable", label: "Stable" },
  { id: "beta", label: "Beta" },
  { id: "dev", label: "Development (latest)" },
];
const FROM_CLASS: Partial<Record<VehicleClass, FirmwareVehicle>> = {
  plane: "plane", vtol: "plane", copter: "copter", heli: "heli", rover: "rover", boat: "rover", sub: "sub",
};

/** The board in the autopilot's banner ("CubeOrange 0035003B …"), if a build is for it. */
export function boardFromBanner(banner: string | null | undefined, builds: FirmwareBuild[]): string | null {
  const name = banner?.trim().split(/\s+/)[0];
  return (name && builds.find((b) => b.platform === name)?.platform) || null;
}

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export const flashRunning = (p: FlashPhase | undefined) => !!p && !["idle", "done", "failed", "cancelled"].includes(p);

/** What the update is doing, in words. */
export function flashText(s: FlashState): string {
  switch (s.phase) {
    case "idle": return "";
    case "downloading": return `Downloading ${s.file ?? "the firmware"}…`;
    case "restarting": return "Restarting the autopilot into its bootloader…";
    case "waiting": return "Waiting for the board's bootloader: plug in its USB cable (or press its reset button)…";
    case "identify": return `Checking the board${s.port ? ` on ${s.port}` : ""}…`;
    case "erase": return "Erasing the old firmware (up to 30 s)…";
    case "program": return `Writing… ${s.total ? Math.floor((100 * s.done) / s.total) : 0}%`;
    case "verify": return "Verifying: comparing the board's flash with the file…";
    case "boot": return "Starting the new firmware…";
    case "done": return `Done: ${s.file ?? "the firmware"} was written, verified and started${s.port ? ` (${s.port})` : ""}. Connect to the vehicle again.`;
    case "failed":
    case "cancelled": return s.message ?? (s.phase === "failed" ? "The update failed." : "Cancelled.");
  }
}

function describeFile(f: FirmwareFileInfo): string {
  return [f.summary ? `${f.summary} (board id ${f.boardId})` : `board id ${f.boardId}`, f.gitIdentity && `git ${f.gitIdentity}`, `${(f.size / 1024).toFixed(0)} KiB`]
    .filter(Boolean)
    .join(", ");
}

export function InstallFirmware() {
  const vehicle = useThrottledStore(vehicleStore, 500);
  const params = useThrottledStore(paramStore, 500);
  const [source, setSource] = useSetting<Source>("firmware.source", "published");
  const [fwVehicle, setFwVehicle] = useSetting<FirmwareVehicle | null>("firmware.vehicle", null);
  const [release, setRelease] = useSetting<FirmwareRelease>("firmware.release", "stable");
  const [builds, setBuilds] = useState<{ key: string; list: FirmwareBuild[] } | { key: string; error: string } | null>(null);
  const [platform, setPlatform] = useState<string | null>(null);
  const [file, setFile] = useState<{ path: string; info: FirmwareFileInfo } | null>(null);
  const [ports, setPorts] = useState<PortInfo[]>([]);
  const [port, setPort] = useState<string>(PLUG_IN);
  const [backup, setBackup] = useState(true);
  const [state, setState] = useState<FlashState | null>(null);
  const running = flashRunning(state?.phase);
  const connected = !!vehicle?.connected;
  const armed = !!vehicle?.armed;
  const paramsLoaded = fromAutopilot(params, vehicle) && params.params.length > 0;
  const vehicleKind: FirmwareVehicle = fwVehicle ?? (vehicle && FROM_CLASS[vehicle.vehicleClass]) ?? "copter";
  const key = `${vehicleKind}/${release}`;
  const list = builds?.key === key && "list" in builds ? builds.list : null;
  const build = list?.find((b) => b.platform === platform) ?? null;

  // ArduPilot's list of builds, only while "Published" is chosen (Rust caches the manifest a day).
  useEffect(() => {
    if (source !== "published") return;
    let stop = false;
    setBuilds(null);
    api.firmwareBuilds(vehicleKind, release).then(
      (l) => !stop && setBuilds({ key, list: l }),
      (e) => !stop && setBuilds({ key, error: errText(e) }),
    );
    return () => {
      stop = true;
    };
  }, [source, key]);
  // The connected board, when the list has it and nothing is picked yet.
  useEffect(() => {
    if (list && (platform === null || !list.some((b) => b.platform === platform))) setPlatform(boardFromBanner(vehicle?.board, list));
  }, [list, vehicle?.board]);

  // The state on opening (an update may be running), then while one runs.
  useEffect(() => {
    let stop = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      try {
        const s = await api.firmwareState();
        if (stop) return;
        setState(s);
        if (flashRunning(s.phase)) timer = setTimeout(() => void poll(), POLL_MS);
      } catch (e) {
        if (!stop) toast(`Firmware update state: ${errText(e)}`);
      }
    };
    if (running || state === null) void poll();
    return () => {
      stop = true;
      clearTimeout(timer);
    };
  }, [running, state === null]);

  const refreshPorts = () => void api.listPorts().then(setPorts).catch(() => setPorts([]));
  useEffect(refreshPorts, []);

  const pickFile = async () => {
    try {
      const path = await open({ filters: FW_FILTERS, multiple: false, directory: false });
      if (typeof path !== "string") return;
      setFile({ path, info: await api.firmwareFileInfo(path) });
    } catch (e) {
      setFile(null);
      toast(`Firmware file: ${errText(e)}`);
    }
  };

  const start = async () => {
    const from = source === "file" ? (file && { path: file.path }) : build && { build };
    if (!from) return;
    try {
      if (connected && paramsLoaded && backup) {
        const path = await save({ filters: PARAM_FILTERS, defaultPath: "before-firmware.param", title: "Save the parameters before loading firmware" });
        if (!path) return; // the user closed the dialog: no update without the copy they asked for
        await saveFile(path);
      }
      await api.firmwareFlash(from, connected ? null : port || null, connected ? (vehicle?.sysid ?? null) : null);
      setState(await api.firmwareState());
    } catch (e) {
      toast(`Load firmware: ${errText(e)}`);
    }
  };

  const phaseClass = state?.phase === "failed" ? "bad-text" : state?.phase === "done" ? "ok-text" : state?.phase === "cancelled" ? "warn-text" : "";
  const blocked =
    source === "file"
      ? !file ? "Choose a firmware file first" : file.info.externalFlash ? "This file has an external flash image: not supported yet" : null
      : !build ? "Choose the board" : null;
  const blockedNow = blocked ?? (armed ? "Disarm the vehicle first" : null);

  return (
    <div className="param-page setup-page install-firmware">
      <div className="setup-scroll">
        <SetupSection title="Firmware">
          <div className="fw-row" role="radiogroup" aria-label="Firmware source">
            <label><input type="radio" checked={source === "published"} onChange={() => setSource("published")} disabled={running} /> Published by ArduPilot</label>
            <label><input type="radio" checked={source === "file"} onChange={() => setSource("file")} disabled={running} /> From a file</label>
          </div>
          {source === "published" ? (
            <>
              <div className="fw-row">
                <label>
                  Vehicle{" "}
                  <select aria-label="Vehicle" value={vehicleKind} onChange={(e) => setFwVehicle(e.target.value as FirmwareVehicle)} disabled={running}>
                    {VEHICLES.map((v) => <option key={v.id} value={v.id}>{v.label}</option>)}
                  </select>
                </label>
                <label>
                  Release{" "}
                  <select aria-label="Release" value={release} onChange={(e) => setRelease(e.target.value as FirmwareRelease)} disabled={running}>
                    {RELEASES.map((r) => <option key={r.id} value={r.id}>{r.label}</option>)}
                  </select>
                </label>
                <label>
                  Board{" "}
                  <select aria-label="Board" value={platform ?? ""} onChange={(e) => setPlatform(e.target.value || null)} disabled={running || !list}>
                    <option value="">{list ? "Choose the board…" : builds && "error" in builds ? "Firmware list not available" : "Reading ArduPilot's firmware list…"}</option>
                    {list?.map((b) => <option key={b.platform} value={b.platform}>{b.platform}{b.brandName && b.brandName !== b.platform ? ` (${b.brandName})` : ""}</option>)}
                  </select>
                </label>
              </div>
              {builds && "error" in builds && <p className="setup-help bad-text">{builds.error}</p>}
              {build && (
                <p className="setup-help">
                  {build.platform}, version {build.version || "unknown"}, board id {build.boardId}: <span className="muted">{build.url}</span>
                </p>
              )}
              <p className="setup-help muted">
                The list is ArduPilot's (firmware.ardupilot.org, read at most once a day). The file is downloaded before the board is touched, and
                nothing is written unless the board reports the same board id.
              </p>
            </>
          ) : (
            <>
              <p className="setup-help muted">
                An ArduPilot <code>.apj</code> or PX4 <code>.px4</code> file built for this board. MCS checks the file is for the connected board
                and fits its flash before anything is erased.
              </p>
              <div className="fw-row">
                <button onClick={() => void pickFile()} disabled={running}>Choose file…</button>
                {file ? (
                  <span>
                    <b>{file.path.split(/[\\/]/).pop()}</b>: {describeFile(file.info)}
                    {file.info.externalFlash && <span className="bad-text"> (has an external flash image: MCS cannot load those yet)</span>}
                  </span>
                ) : (
                  <span className="muted">No file chosen</span>
                )}
              </div>
            </>
          )}
        </SetupSection>

        <SetupSection title="Board">
          {connected ? (
            <p className="setup-help">
              MCS restarts the connected autopilot into its bootloader, disconnects, and loads the firmware over the same USB cable.
              {armed && <span className="bad-text"> The vehicle is armed: disarm it first.</span>}
            </p>
          ) : (
            <>
              <div className="fw-row">
                <label>
                  Bootloader port{" "}
                  <select value={port} onChange={(e) => setPort(e.target.value)} disabled={running}>
                    <option value={PLUG_IN}>Wait for the board to be plugged in</option>
                    {ports.map((p) => (
                      <option key={p.name} value={p.name}>{p.name}: {p.description}</option>
                    ))}
                  </select>
                </label>
                <button onClick={refreshPorts} disabled={running} title="List the serial ports again">Refresh</button>
              </div>
              <p className="setup-help muted">
                {port === PLUG_IN
                  ? "After you press Load firmware, plug in the board's USB cable (or press its reset button): MCS uses the port that appears. Ports already there are never touched."
                  : "For a board already waiting in its bootloader, e.g. after an update that did not finish."}
              </p>
            </>
          )}
        </SetupSection>

        {connected && (
          <SetupSection title="Parameters">
            {paramsLoaded ? (
              <label className="fw-row">
                <input type="checkbox" checked={backup} onChange={(e) => setBackup(e.target.checked)} disabled={running} /> Save the parameters to a file first
              </label>
            ) : (
              <p className="setup-help muted">The parameters have not been read. To keep a copy, read them (Full Parameter Tree) and save them before loading firmware.</p>
            )}
            <p className="setup-help muted">ArduPilot keeps its parameters through a firmware update, but a new major version may change some.</p>
          </SetupSection>
        )}

        <SetupSection title="Load">
          <div className="fw-row">
            <ConfirmButton
              confirmId="firmwareFlash"
              armed={armed}
              label="Load firmware"
              confirmLabel="Load it?"
              className="danger"
              disabled={running || !!blockedNow}
              title={blockedNow ?? "Erase the board's firmware and write this file's: the board is out of action until it ends"}
              onConfirm={() => void start()}
            />
            {running && (
              <button onClick={() => void api.firmwareCancel()} title="Stop. Before the erase, the board keeps its firmware; after it, the board waits in its bootloader until it is flashed.">
                Cancel
              </button>
            )}
          </div>
          {state && state.phase !== "idle" && (
            <div className="fw-status">
              <span className={phaseClass}>{flashText(state)}</span>
              {state.phase === "program" && (
                <span className="fw-bar"><span style={{ width: `${state.total ? (100 * state.done) / state.total : 0}%` }} /></span>
              )}
            </div>
          )}
        </SetupSection>
      </div>
    </div>
  );
}
