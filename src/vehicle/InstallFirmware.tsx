// VEHICLE > Install Firmware (Mission Planner's Install Firmware): load ArduPilot firmware
// published on firmware.ardupilot.org (its manifest: vehicle, release, board), or an .apj / PX4
// .px4 file, onto the flight controller through its USB bootloader. Rust does it
// (mcs-firmware and src-tauri/src/firmware.rs, the same code as the mcs-flash command-line tool);
// the page polls its state. Nothing is written unless the file is for this board and fits it.
// The board starts the new firmware only when its CRC of the flash matches the file's. An update
// cut short leaves the board in its bootloader until it is flashed again.
//
// Bootloader: a running ArduPilot rewrites its own (MAV_CMD_FLASH_BOOTLOADER, the copy built into
// its firmware). A board with none, or a broken one, gets ArduPilot's <board>_bl.bin through the
// STM32 chip's own DFU mode (built into the chip, so it can always be done again). The file is
// read back and compared before the chip leaves DFU mode.
import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { useSetting } from "../core/settings";
import { createStore, useStore, useThrottledStore } from "../core/store";
import { linkStore, selectedSysidStore, snapshotStore, vehicleStore } from "../core/telemetry";
import type { DfuDevice, FirmwareBuild, FirmwareFileInfo, FirmwareRelease, FirmwareVehicle, FlashPhase, FlashState, VehicleClass } from "../core/types";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { currentTarget, fromAutopilot, isCurrentTarget, paramStore } from "./paramStore";
import { SetupSection } from "./setupKit";
import "./installFirmware.css";

const FW_FILTERS = [{ name: "Firmware", extensions: ["apj", "px4"] }];
const BL_FILTERS = [{ name: "Bootloader", extensions: ["bin"] }];
const PARAM_FILTERS = [{ name: "Parameter file", extensions: ["param", "parm"] }];
const POLL_MS = 250;
/** How often the page looks for a board in DFU mode. */
const DFU_POLL_MS = 2000;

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
export const RELEASES: { id: Exclude<FirmwareRelease, { version: string }>; label: string }[] = [
  { id: "stable", label: "Stable" },
  { id: "beta", label: "Beta" },
  { id: "dev", label: "Development (latest)" },
];
/** A release as the Release list's option value: "stable", "beta", "dev", or "v4.5.7" for one
 *  stable version (manifest STABLE-4.5.7). */
export const releaseValue = (r: FirmwareRelease) => (typeof r === "string" ? r : `v${r.version}`);
export const releaseFromValue = (v: string): FirmwareRelease => (v.startsWith("v") ? { version: v.slice(1) } : (v as FirmwareRelease));
const FROM_CLASS: Partial<Record<VehicleClass, FirmwareVehicle>> = {
  plane: "plane",
  vtol: "plane",
  copter: "copter",
  heli: "heli",
  rover: "rover",
  boat: "rover",
  sub: "sub",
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
  if (s.job === "bootloader") return bootloaderText(s);
  switch (s.phase) {
    case "idle":
      return "";
    case "downloading":
      return `Downloading ${s.file ?? "the firmware"}…`;
    case "restarting":
      return "Restarting the autopilot into its bootloader…";
    case "waiting":
      return `Looking for the board: plug in its USB cable…${s.message ? ` ${s.message}` : ""}`;
    case "identify":
      return `Checking the board${s.port ? ` on ${s.port}` : ""}…`;
    case "erase":
      return "Erasing the old firmware (up to 30 s)…";
    case "program":
      return `Writing… ${s.total ? Math.floor((100 * s.done) / s.total) : 0}%`;
    case "verify":
      return "Verifying: comparing the board's flash with the file…";
    case "boot":
      return "Starting the new firmware…";
    case "done":
      return `Done: ${s.file ?? "the firmware"} was written, verified and started${s.port ? ` (${s.port})` : ""}. Connect to the vehicle again.`;
    case "failed":
    case "cancelled":
      return s.message ?? (s.phase === "failed" ? "The update failed." : "Cancelled.");
  }
}

/** What a bootloader install through DFU mode is doing, in words. */
function bootloaderText(s: FlashState): string {
  const pct = s.total ? Math.floor((100 * s.done) / s.total) : 0;
  switch (s.phase) {
    case "idle":
      return "";
    case "downloading":
      return `Downloading ${s.file ?? "the bootloader"}…`;
    case "restarting":
    case "waiting":
      return "Waiting for a board in DFU mode: hold its BOOT button while plugging in its USB cable…";
    case "identify":
      return "Checking the chip…";
    case "erase":
      return "Erasing the start of the chip's flash…";
    case "program":
      return `Writing… ${pct}%`;
    case "verify":
      return `Reading it back: comparing the chip's flash with the file… ${pct}%`;
    case "boot":
      return "Starting the bootloader…";
    case "done":
      return `Done: ${s.file ?? "the bootloader"} was written, read back and matched. Unplug the board and plug it in again without holding BOOT, then Load firmware above.`;
    case "failed":
    case "cancelled":
      return s.message ?? (s.phase === "failed" ? "The install failed." : "Cancelled.");
  }
}

function describeFile(f: FirmwareFileInfo): string {
  return [
    f.summary ? `${f.summary} (board id ${f.boardId})` : `board id ${f.boardId}`,
    f.gitIdentity && `git ${f.gitIdentity}`,
    `${(f.size / 1024).toFixed(0)} KiB`,
  ]
    .filter(Boolean)
    .join(", ");
}

/** The autopilot's own bootloader update: kept outside the page, so leaving the page and coming
 *  back still shows it running (and still holds back Load firmware, whose restart would cut it
 *  off), then its answer. */
const blUpdateStore = createStore<{ busy: boolean; text?: string; ok?: boolean }>({ busy: false });
/** Load firmware or Install bootloader was confirmed and Rust doesn't have it yet (the parameter
 *  copy is being saved, the file checked). Nothing else may start meanwhile: Rust doesn't know of
 *  it. Outside the page too. */
const startingStore = createStore(false);
/** Rust's state of the update, as last read. Outside the page, so one handed over while another
 *  page was open shows as running at once. */
const flashStore = createStore<FlashState | null>(null);
/** Reads Rust's state into `flashStore`. An answer that comes after that of a later question is
 *  dropped: it may be from before a job started. */
let asked = 0;
let answered = 0;
async function readFlashState() {
  const n = ++asked;
  const s = await api.firmwareState();
  if (n < answered) return;
  answered = n;
  flashStore.set(s);
}
/** Rust took the job: its state, read until it answers (until then, nothing else may start). */
async function readTakenJob() {
  for (;;) {
    try {
      return await readFlashState();
    } catch {
      await new Promise((r) => setTimeout(r, POLL_MS));
    }
  }
}
/** Something is starting or running: asked when an action runs, not when the page was drawn. */
const busyNow = () => startingStore.get() || blUpdateStore.get().busy || flashRunning(flashStore.get()?.phase);

export function InstallFirmware() {
  // The vehicle and the link it was heard on, from one snapshot.
  const shown = useThrottledStore(snapshotStore, 500);
  const selected = useStore(selectedSysidStore);
  const vehicle = shown.vehicles.find((v) => v.sysid === selected) ?? null;
  const params = useThrottledStore(paramStore, 500);
  const [source, setSource] = useSetting<Source>("firmware.source", "published");
  const [fwVehicle, setFwVehicle] = useSetting<FirmwareVehicle | null>("firmware.vehicle", null);
  const [release, setRelease] = useSetting<FirmwareRelease>("firmware.release", "stable");
  const [builds, setBuilds] = useState<{ key: string; list: FirmwareBuild[] } | { key: string; error: string } | null>(null);
  const [platform, setPlatform] = useState<string | null>(null);
  const [file, setFile] = useState<{ path: string; info: FirmwareFileInfo } | null>(null);
  const [backup, setBackup] = useState(true);
  const state = useStore(flashStore);
  const starting = useStore(startingStore);
  const { link } = useStore(linkStore);
  const [blSourceSaved, setBlSource] = useSetting<Source | null>("firmware.bootloaderSource", null);
  const blSource = blSourceSaved ?? source;
  const [blFile, setBlFile] = useState<string | null>(null);
  const [dfu, setDfu] = useState<DfuDevice[] | null>(null);
  const blUpdate = useStore(blUpdateStore);
  const setBlUpdate = blUpdateStore.set;
  const running = flashRunning(state?.phase);
  /** The choices can't be changed: they are in use. */
  const locked = running || starting;
  /** Nothing else may start. */
  const busy = locked || blUpdate.busy;
  const connected = !!vehicle?.connected;
  const armed = !!vehicle?.armed;
  const paramsLoaded = fromAutopilot(params, vehicle) && params.params.length > 0;
  const vehicleKind: FirmwareVehicle = fwVehicle ?? (vehicle && FROM_CLASS[vehicle.vehicleClass]) ?? "copter";
  const key = `${vehicleKind}/${releaseValue(release)}`;
  const list = builds?.key === key && "list" in builds ? builds.list : null;
  const build = list?.find((b) => b.platform === platform) ?? null;
  /** The stable versions published for the vehicle, newest first. */
  const [versions, setVersions] = useState<{ vehicle: FirmwareVehicle; list: string[] } | null>(null);
  const versionList = versions?.vehicle === vehicleKind ? versions.list : null;
  const chosenVersion = typeof release === "string" ? null : release.version;

  const needList = source === "published" || blSource === "published";
  // ArduPilot's list of builds, only while "Published" is chosen (Rust caches the manifest a day).
  useEffect(() => {
    if (!needList) return;
    let stop = false;
    setBuilds(null);
    api.firmwareBuilds(vehicleKind, release).then(
      (l) => !stop && setBuilds({ key, list: l }),
      (e) => !stop && setBuilds({ key, error: errText(e) }),
    );
    return () => {
      stop = true;
    };
  }, [needList, key]);
  // The vehicle's stable versions, for the Release list (the builds' error says why if this fails).
  useEffect(() => {
    if (source !== "published") return;
    let stop = false;
    api.firmwareVersions(vehicleKind).then(
      (l) => !stop && setVersions({ vehicle: vehicleKind, list: l }),
      () => !stop && setVersions({ vehicle: vehicleKind, list: [] }),
    );
    return () => {
      stop = true;
    };
  }, [source, vehicleKind]);
  // The connected board, when the list has it and nothing is picked yet.
  useEffect(() => {
    if (list && (platform === null || !list.some((b) => b.platform === platform))) setPlatform(boardFromBanner(vehicle?.board, list));
  }, [list, vehicle?.board]);

  // The state on opening (an update may be running), then while one runs.
  useEffect(() => {
    let stop = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let told = false;
    const poll = async () => {
      try {
        await readFlashState();
        if (stop) return;
        if (flashRunning(flashStore.get()?.phase)) timer = setTimeout(() => void poll(), POLL_MS);
      } catch (e) {
        if (stop) return;
        if (!told) toast(`Firmware update state: ${errText(e)}`);
        told = true;
        timer = setTimeout(() => void poll(), POLL_MS); // the update goes on without the page
      }
    };
    void poll();
    return () => {
      stop = true;
      clearTimeout(timer);
    };
  }, [running]);

  // Boards in DFU mode, while nothing runs (the install itself waits for one).
  useEffect(() => {
    if (running) return;
    let stop = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () =>
      api.firmwareDfuDevices().then(
        (d) => {
          if (stop) return;
          setDfu(d ?? []);
          timer = setTimeout(look, DFU_POLL_MS);
        },
        () => !stop && setDfu(null),
      );
    void look();
    return () => {
      stop = true;
      clearTimeout(timer);
    };
  }, [running]);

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
    const from = source === "file" ? file && { path: file.path } : build && { build };
    if (!from || busyNow()) return;
    // The vehicle and the link it is on, both as shown when the button was pressed (another link
    // makes a new button, below): Rust refuses the restart once another link is open, which may
    // have brought another vehicle with the same system ID (and the copy saved is not its own).
    const sysid = connected ? (vehicle?.sysid ?? null) : null;
    startingStore.set(true);
    try {
      if (connected && paramsLoaded && backup) {
        // The list checked now, and its vehicle values (pending edits are not the vehicle's
        // configuration), taken before the dialog: the list may be replaced while it is open.
        const target = currentTarget();
        const values: [string, number][] = paramStore.get().params.map((p) => [p.name, p.value]);
        const path = await save({ filters: PARAM_FILTERS, defaultPath: "before-firmware.param", title: "Save the parameters before loading firmware" });
        if (!path) return; // the user closed the dialog: no update without the copy they asked for
        if (!target || target.sysid !== sysid || target.link !== link || !isCurrentTarget(target) || vehicleStore.get()?.sysid !== sysid) {
          toast("Load firmware: the connection or the parameter list changed while the file was chosen. Nothing was saved or loaded: start again.");
          return;
        }
        await api.paramsSaveFile(path, values);
      }
      await api.firmwareFlash(from, sysid === null ? null : { link, sysid });
      await readTakenJob();
    } catch (e) {
      toast(`Load firmware: ${errText(e)}`);
    } finally {
      startingStore.set(false);
    }
  };

  const pickBootloader = async () => {
    try {
      const path = await open({ filters: BL_FILTERS, multiple: false, directory: false });
      if (typeof path === "string") setBlFile(path);
    } catch (e) {
      toast(`Bootloader file: ${errText(e)}`);
    }
  };

  const installBootloader = async () => {
    const from = blSource === "file" ? blFile && { path: blFile } : platform && { platform };
    if (!from || busyNow()) return;
    startingStore.set(true);
    try {
      await api.firmwareInstallBootloader(from);
      await readTakenJob();
    } catch (e) {
      toast(`Install bootloader: ${errText(e)}`);
    } finally {
      startingStore.set(false);
    }
  };

  const updateBootloader = async () => {
    if (!vehicle || busyNow()) return;
    setBlUpdate({ busy: true });
    try {
      await api.setupCommand(vehicle.sysid, { kind: "flashBootloader" });
      setBlUpdate({ busy: false, ok: true, text: "The autopilot's bootloader is up to date (written now, or it already was)." });
    } catch (e) {
      setBlUpdate({ busy: false, ok: false, text: `The autopilot did not update its bootloader: ${errText(e)}. Its messages say why.` });
    }
  };

  const phaseClass = state?.phase === "failed" ? "bad-text" : state?.phase === "done" ? "ok-text" : state?.phase === "cancelled" ? "warn-text" : "";
  const blocked =
    source === "file"
      ? !file
        ? "Choose a firmware file first"
        : file.info.externalFlash
          ? "This file has an external flash image: not supported yet"
          : null
      : !build
        ? "Choose the board"
        : null;
  // Another link opened and its vehicles aren't here yet: the one shown may not be on it.
  const stale = connected && shown.link !== link ? "The connection changed: waiting for the vehicle" : null;
  const blockedNow = blocked ?? stale ?? (armed ? "Disarm the vehicle first" : null);
  const ardupilot = connected && vehicle?.firmware !== "Px4" && vehicle?.firmware !== "Unknown";
  const updateBlocked = !connected
    ? "Connect to the vehicle first"
    : !ardupilot
      ? "Only ArduPilot updates its own bootloader"
      : (stale ?? (armed ? "Disarm the vehicle first" : null));
  const dfuProblem = dfu?.find((d) => d.problem)?.problem ?? null;
  const installBlocked = blSource === "file" ? (!blFile ? "Choose a bootloader file first" : null) : !platform ? "Choose the board" : null;
  const status = (job: FlashState["job"]) =>
    state &&
    state.job === job &&
    state.phase !== "idle" && (
      <div className="fw-status">
        <span className={phaseClass}>{flashText(state)}</span>
        {(state.phase === "program" || (job === "bootloader" && state.phase === "verify")) && (
          <span className="fw-bar">
            <span style={{ width: `${state.total ? (100 * state.done) / state.total : 0}%` }} />
          </span>
        )}
      </div>
    );

  return (
    <div className="param-page setup-page install-firmware">
      <div className="setup-scroll">
        <SetupSection title="Firmware">
          <div className="fw-row" role="radiogroup" aria-label="Firmware source">
            <label>
              <input type="radio" checked={source === "published"} onChange={() => setSource("published")} disabled={locked} /> Published by ArduPilot
            </label>
            <label>
              <input type="radio" checked={source === "file"} onChange={() => setSource("file")} disabled={locked} /> From a file
            </label>
          </div>
          {source === "published" ? (
            <>
              <div className="fw-row">
                <label>
                  Vehicle{" "}
                  <select aria-label="Vehicle" value={vehicleKind} onChange={(e) => setFwVehicle(e.target.value as FirmwareVehicle)} disabled={locked}>
                    {VEHICLES.map((v) => (
                      <option key={v.id} value={v.id}>
                        {v.label}
                      </option>
                    ))}
                  </select>
                </label>
                <label>
                  Release{" "}
                  <select aria-label="Release" value={releaseValue(release)} onChange={(e) => setRelease(releaseFromValue(e.target.value))} disabled={locked}>
                    {RELEASES.map((r) => (
                      <option key={r.id} value={r.id}>
                        {r.label}
                      </option>
                    ))}
                    <optgroup label={versionList === null ? "Stable versions (reading…)" : "Stable versions"}>
                      {/* The one chosen stays listed when this vehicle has no such version (no builds then). */}
                      {chosenVersion && !versionList?.includes(chosenVersion) && <option value={`v${chosenVersion}`}>{chosenVersion}</option>}
                      {versionList?.map((v) => (
                        <option key={v} value={`v${v}`}>
                          {v}
                        </option>
                      ))}
                    </optgroup>
                  </select>
                </label>
                <label>
                  Board{" "}
                  <select aria-label="Board" value={platform ?? ""} onChange={(e) => setPlatform(e.target.value || null)} disabled={locked || !list}>
                    <option value="">
                      {list ? "Choose the board…" : builds && "error" in builds ? "Firmware list not available" : "Reading ArduPilot's firmware list…"}
                    </option>
                    {list?.map((b) => (
                      <option key={b.platform} value={b.platform}>
                        {b.platform}
                        {b.brandName && b.brandName !== b.platform ? ` (${b.brandName})` : ""}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
              {builds && "error" in builds && <p className="setup-help bad-text">{builds.error}</p>}
              {list?.length === 0 && (
                <p className="setup-help warn-text">
                  ArduPilot publishes no {VEHICLES.find((v) => v.id === vehicleKind)?.label} firmware for{" "}
                  {chosenVersion ? `version ${chosenVersion}` : `the ${RELEASES.find((r) => r.id === release)?.label.toLowerCase()} release`}: choose another
                  release.
                </p>
              )}
              {build && (
                <p className="setup-help">
                  {build.platform}, version {build.version || "unknown"}, board id {build.boardId}: <span className="muted">{build.url}</span>
                </p>
              )}
              <p className="setup-help muted">
                The list is ArduPilot's (firmware.ardupilot.org, read at most once a day). The file is downloaded before the board is touched, and nothing is
                written unless the board reports the same board id.
              </p>
            </>
          ) : (
            <>
              <p className="setup-help muted">
                An ArduPilot <code>.apj</code> or PX4 <code>.px4</code> file built for this board. MCS checks the file is for the connected board and fits its
                flash before anything is erased.
              </p>
              <div className="fw-row">
                <button onClick={() => void pickFile()} disabled={locked}>
                  Choose file…
                </button>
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
              <p className="setup-help">
                MCS looks for the board when you press Load firmware: no port to choose. Plug its USB cable in before or after. A board running ArduPilot or PX4
                is restarted into its bootloader (only when disarmed); a board already in its bootloader is used as it is.
              </p>
              <p className="setup-help muted">
                Other devices (a telemetry radio, a joystick, a GPS) are only listened to, never sent anything, and a port on a USB-serial adapter (a telemetry
                radio's) is never restarted: the vehicle at its other end may be far away.
              </p>
            </>
          )}
        </SetupSection>

        {connected && (
          <SetupSection title="Parameters">
            {paramsLoaded ? (
              <label className="fw-row">
                <input type="checkbox" checked={backup} onChange={(e) => setBackup(e.target.checked)} disabled={locked} /> Save the parameters to a file first
              </label>
            ) : (
              <p className="setup-help muted">
                The parameters have not been read. To keep a copy, read them (Full Parameter Tree) and save them before loading firmware.
              </p>
            )}
            <p className="setup-help muted">ArduPilot keeps its parameters through a firmware update, but a new major version may change some.</p>
          </SetupSection>
        )}

        <SetupSection title="Load">
          <div className="fw-row">
            <ConfirmButton
              key={`${link}/${connected ? vehicle?.sysid : ""}`} // another link or vehicle: a confirmation half given ends
              confirmId="firmwareFlash"
              armed={armed}
              label="Load firmware"
              confirmLabel="Load it?"
              className="danger"
              disabled={busy || !!blockedNow}
              title={blockedNow ?? "Erase the board's firmware and write this file's: the board is out of action until it ends"}
              onConfirm={() => void start()}
            />
            {running && state?.job === "firmware" && (
              <button
                onClick={() => void api.firmwareCancel()}
                title="Stop. Before the erase, the board keeps its firmware; after it, the board waits in its bootloader until it is flashed."
              >
                Cancel
              </button>
            )}
          </div>
          {status("firmware")}
        </SetupSection>

        <SetupSection title="Bootloader">
          <p className="setup-help muted">
            The bootloader is what loads firmware over USB. ArduPilot's firmware carries a copy of its own; updating it is rarely needed (new board features, or
            a fix ArduPilot's release notes ask for).
          </p>
          <h4 className="fw-sub">Update the autopilot's bootloader</h4>
          <div className="fw-row">
            <ConfirmButton
              key={`${link}/${vehicle?.sysid}`}
              confirmId="firmwareUpdateBootloader"
              armed={armed}
              label="Update bootloader"
              confirmLabel="Update it?"
              className="danger"
              disabled={busy || !!updateBlocked}
              title={updateBlocked ?? "The connected ArduPilot writes the bootloader built into its firmware; keep it powered until it answers"}
              onConfirm={() => void updateBootloader()}
            />
            {blUpdate.busy && <span>Writing… keep the board powered.</span>}
          </div>
          {blUpdate.text && <p className={`setup-help ${blUpdate.ok ? "ok-text" : "bad-text"}`}>{blUpdate.text}</p>}
          <p className="setup-help muted">
            The connected ArduPilot rewrites its bootloader from its firmware (a few seconds). Losing power while it writes leaves a board that needs DFU mode,
            below.
          </p>

          <h4 className="fw-sub">Install a bootloader through DFU mode</h4>
          <p className="setup-help muted">
            For a board with no bootloader or a damaged one. Hold the board's BOOT button (or bridge its BOOT0 pads) while plugging in its USB cable: the chip
            starts its own DFU mode ("STM32 BOOTLOADER", built into the chip, so this can always be done again). MCS writes the bootloader at the start of
            flash, reads it back and compares it before the board starts.
          </p>
          <div className="fw-row" role="radiogroup" aria-label="Bootloader source">
            <label>
              <input type="radio" checked={blSource === "published"} onChange={() => setBlSource("published")} disabled={locked} /> ArduPilot's for the board
            </label>
            <label>
              <input type="radio" checked={blSource === "file"} onChange={() => setBlSource("file")} disabled={locked} /> From a .bin file
            </label>
          </div>
          {blSource === "published" ? (
            <div className="fw-row">
              <label>
                Bootloader for{" "}
                <select aria-label="Bootloader board" value={platform ?? ""} onChange={(e) => setPlatform(e.target.value || null)} disabled={locked || !list}>
                  <option value="">
                    {list ? "Choose the board…" : builds && "error" in builds ? "Board list not available" : "Reading ArduPilot's firmware list…"}
                  </option>
                  {list?.map((b) => (
                    <option key={b.platform} value={b.platform}>
                      {b.platform}
                    </option>
                  ))}
                </select>
              </label>
              {platform && <span className="muted">firmware.ardupilot.org/Tools/Bootloaders/{platform}_bl.bin</span>}
            </div>
          ) : (
            <div className="fw-row">
              <button onClick={() => void pickBootloader()} disabled={locked}>
                Choose bootloader file…
              </button>
              {blFile ? <b>{blFile.split(/[\\/]/).pop()}</b> : <span className="muted">No file chosen (the board's _bl.bin)</span>}
            </div>
          )}
          <p className={`setup-help ${dfuProblem ? "bad-text" : "muted"}`}>
            {dfuProblem ??
              (dfu === null
                ? "Could not look for boards in DFU mode."
                : dfu.length === 0
                  ? "No board in DFU mode now: MCS waits for one after you press Install bootloader."
                  : `Board in DFU mode: ${dfu[0].product?.trim() || "STM32"}${dfu.length > 1 ? ` (and ${dfu.length - 1} more: unplug all but one)` : ""}.`)}
          </p>
          <div className="fw-row">
            <ConfirmButton
              confirmId="firmwareInstallBootloader"
              armed={armed}
              label="Install bootloader"
              confirmLabel="Install it?"
              className="danger"
              disabled={busy || !!installBlocked}
              title={installBlocked ?? "Erase the start of the chip's flash and write this bootloader, read back and compared"}
              onConfirm={() => void installBootloader()}
            />
            {running && state?.job === "bootloader" && (
              <button onClick={() => void api.firmwareCancel()} title="Stop. The chip's DFU mode is built in: the install can be done again.">
                Cancel
              </button>
            )}
          </div>
          {status("bootloader")}
        </SetupSection>
      </div>
    </div>
  );
}
