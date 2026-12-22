// Vehicle parameters for the VEHICLE screen: the values read from the vehicle, the user's
// edits that haven't been written yet ("pending", like Mission Planner's yellow cells), the
// documentation for the vehicle type, and the actions (refresh, write, files, compare, commit).
// Framework-free; the page subscribes with useStore / useThrottledStore.
import { t } from "@lingui/core/macro";
import { onEvent } from "../core/events";
import { api } from "../core/api";
import { getSetting } from "../core/settings";
import { createStore } from "../core/store";
import { type ComponentId, autopilotOf, componentLabel, linkStore, logMessage, selectedComponentStore, snapshotStore, vehicleStore } from "../core/telemetry";
import { tlogStore } from "../core/tlog";
import type { Firmware, FirmwareVersion, MetaSet, Param, ParamMeta, Snapshot, VehicleState } from "../core/types";

export interface ParamState {
  /** Vehicle the list came from; null when showing a file opened without a vehicle. */
  sysid: number | null;
  /** Component of `sysid` the list came from (picked in the connection bar). */
  compid: number | null;
  /** The link it was read on (`LinkStatus.link`): on another one, the same ids may be another
   *  vehicle, so the list is neither used for it nor written to it until read again. */
  link: number;
  /** "1-ADSB" when the list is from a component other than the vehicle's autopilot (an ADS-B
   *  receiver, an mLRS radio): no parameter dictionary, and the vehicle's pages don't use it. */
  component: string | null;
  firmware: Firmware | null;
  params: Param[];
  byName: Map<string, Param>;
  hasDefaults: boolean;
  /** "MAVFTP", "parameter list", "telemetry log" (LOG_SOURCE) or "file <name>". */
  source: string;
  /** Edits not yet written to the vehicle, by name. */
  pending: Map<string, number>;
  loading: { done: number; total: number } | null;
  writing: { done: number; total: number } | null;
  error: string | null;
  /** Vehicle connected while armed: its automatic read waits until it disarms (reading every
   *  parameter over a weak link in flight can take minutes). Refresh Params reads it now. */
  waitingForDisarm: number | null;
  /** Counts the lists loaded (a read, a file): a write's reply is applied only to the list it was
   *  sent from, never to one loaded meanwhile (another vehicle on the same link and ids). */
  generation: number;
}

const empty: ParamState = {
  sysid: null,
  compid: null,
  link: 0,
  component: null,
  firmware: null,
  params: [],
  byName: new Map(),
  hasDefaults: false,
  source: "",
  pending: new Map(),
  loading: null,
  writing: null,
  waitingForDisarm: null,
  error: null,
  generation: 0,
};

export const paramStore = createStore<ParamState>(empty);

/** `ParamState.source` of a list read from a telemetry log being played back. */
export const LOG_SOURCE = "telemetry log";

/** `ParamState.source` as shown (the stored value stays English: it is compared). */
export function sourceLabel(source: string): string {
  if (source === LOG_SOURCE) return t`telemetry log`;
  if (source === "parameter list") return t`parameter list`;
  if (source.startsWith("file ")) {
    const file = source.slice(5);
    return t`file ${file}`;
  }
  return source;
}

/** Documentation for the vehicle shown (null while loading / unavailable): for its firmware and,
 *  when the vehicle reported it, the release it runs (mcs_vehicle::param_meta picks the file). */
export interface MetaState extends MetaSet {
  firmware: Firmware;
  /** What was asked for: firmware + vehicle version (see metaKey). */
  key: string;
}
export const metaStore = createStore<MetaState | null>(null);

const update = (patch: Partial<ParamState>) => paramStore.set({ ...paramStore.get(), ...patch });

/** Natural order: "SERVO2_" before "SERVO10_", like Mission Planner. */
export function naturalCompare(a: string, b: string): number {
  return a.localeCompare(b, "en", { numeric: true, sensitivity: "base" });
}

function setParams(params: Param[], patch: Partial<ParamState>) {
  const sorted = [...params].sort((a, b) => naturalCompare(a.name, b.name));
  update({ ...patch, params: sorted, byName: new Map(sorted.map((p) => [p.name, p])) });
}

/** The documentation for the list shown: none for a component other than an autopilot (the
 *  vehicle's dictionary would describe parameters it doesn't have). */
export const listMeta = (meta: MetaState | null, s: ParamState = paramStore.get()): MetaState | null => (s.component ? null : meta);

export const metaFor = (name: string): ParamMeta | undefined => listMeta(metaStore.get())?.params[name];

/** The list was read on the link open now. */
export const onThisLink = (s: ParamState): boolean => s.link === linkStore.get().link;

/** The list came from the autopilot of `v`, which is connected: the vehicle's own pages
 *  (VEHICLE pages, Actions, the map) may use and write it. */
export function fromAutopilot(s: ParamState, v: VehicleState | null | undefined): boolean {
  return s.sysid !== null && s.component === null && !!v?.connected && v.sysid === s.sysid && onThisLink(s);
}

/** The component the list came from is still on the link: it can be written / committed. */
export function fromLink(s: ParamState, snap: Snapshot = snapshotStore.get()): boolean {
  if (s.sysid === null || s.compid === null || !onThisLink(s)) return false;
  if (s.component === null) return snap.vehicles.some((v) => v.sysid === s.sysid && v.connected);
  return snap.components.some((c) => c.sysid === s.sysid && c.compid === s.compid);
}

/** Value shown for a parameter: the pending edit if any, else the vehicle's. */
export function shownValue(p: Param, pending = paramStore.get().pending): number {
  return pending.get(p.name) ?? p.value;
}

/** Integers for integer types and for documented options/bitmasks; floats otherwise. */
export function isIntegerParam(p: Param): boolean {
  return p.ptype !== 9 && p.ptype !== 10;
}

/** The first of `names` this vehicle's autopilot has (its parameters must have been read). */
export function findParam(sysid: number, names: string[]): Param | undefined {
  const s = paramStore.get();
  if (s.sysid !== sysid || s.component !== null || !onThisLink(s)) return undefined;
  for (const n of names) {
    const p = s.byName.get(n);
    if (p) return p;
  }
  return undefined;
}

/** Which autopilot list a write was meant for: the link, the vehicle and the list loaded. */
export interface ParamTarget {
  link: number;
  sysid: number;
  generation: number;
}

/** The list shown now as a write target (null: not an autopilot's list). */
export function currentTarget(): ParamTarget | null {
  const s = paramStore.get();
  return s.sysid === null || s.component !== null ? null : { link: s.link, sysid: s.sysid, generation: s.generation };
}

/** The list shown is still the one `t` was taken from, on the link open now. */
export function isCurrentTarget(target: ParamTarget): boolean {
  const s = paramStore.get();
  return s.sysid === target.sysid && s.component === null && s.link === target.link && s.generation === target.generation && onThisLink(s);
}

/** Write one parameter straight away (outside the pending edits): for buttons and logic
 *  functions. Needs the vehicle's parameter list (for the type). Done only when the vehicle
 *  reports the new value back; the list is updated with what it reports, if it is still the list
 *  the write was meant for (`target`, default the one shown now). Returns that value. */
export async function writeParamNow(sysid: number, name: string, value: number, target: ParamTarget | null = currentTarget()): Promise<number> {
  if (!target || target.sysid !== sysid || !isCurrentTarget(target)) throw new Error(t`The vehicle or its parameters changed: not written`);
  const p = findParam(sysid, [name]);
  if (!p) {
    const param = name || t`(no name)`;
    throw new Error(t`${param} isn't in this vehicle's parameter list (read the parameters first)`);
  }
  const got = await api.paramSet(target.link, sysid, null, name, value, p.ptype);
  if (isCurrentTarget(target)) {
    const cur = paramStore.get();
    setParams(
      cur.params.map((x) => (x.name === name ? { ...x, value: got } : x)),
      {},
    );
  }
  if (Math.abs(got - value) > 1e-4 * Math.max(1, Math.abs(value))) throw new Error(t`the vehicle kept ${name} = ${got}`);
  return got;
}

/** Parameters of the shown vehicle's autopilot read one by one by name (`readParamsByName`), for
 *  when its full list wasn't read: never the full list (MCS reads that only when asked). */
export interface SingleParams {
  sysid: number | null;
  values: ReadonlyMap<string, number>;
}
export const singleParamStore = createStore<SingleParams>({ sysid: null, values: new Map() });

/** Read `names` from `sysid`'s autopilot one at a time, into `singleParamStore` (starting it over
 *  for a different vehicle). A name the vehicle doesn't have is left out. */
export async function readParamsByName(sysid: number, names: string[]): Promise<void> {
  if (singleParamStore.get().sysid !== sysid) singleParamStore.set({ sysid, values: new Map() });
  for (const name of names) {
    let value: number;
    try {
      value = await api.paramRead(sysid, name);
    } catch {
      continue; // not on this vehicle, or no answer: the value just isn't known
    }
    const cur = singleParamStore.get();
    if (cur.sysid !== sysid) return; // another vehicle, or disconnected, meanwhile
    singleParamStore.set({ sysid, values: new Map(cur.values).set(name, value) });
  }
}

/** A parameter of the shown vehicle's autopilot: from its full list when that was read, else
 *  from `readParamsByName`. With no vehicle, the list on VEHICLE (from a file or a vehicle no
 *  longer connected), as before. Undefined when not known. */
export function autopilotParamValue(name: string): number | undefined {
  const s = paramStore.get();
  const v = vehicleStore.get();
  if (!v?.connected) return s.component === null ? s.byName.get(name)?.value : undefined;
  if (s.sysid === v.sysid && s.component === null && onThisLink(s)) {
    const p = s.byName.get(name);
    if (p) return p.value;
  }
  const one = singleParamStore.get();
  return one.sysid === v.sysid ? one.values.get(name) : undefined;
}

/** Something else (a logic function, in Rust) set a parameter: show the vehicle's new value. */
export function noteParamWritten(sysid: number, name: string, value: number) {
  const one = singleParamStore.get();
  if (one.sysid === sysid && one.values.has(name)) singleParamStore.set({ sysid, values: new Map(one.values).set(name, value) });
  const cur = paramStore.get();
  if (cur.sysid !== sysid || cur.component !== null || !cur.params.some((x) => x.name === name)) return;
  setParams(
    cur.params.map((x) => (x.name === name ? { ...x, value } : x)),
    {},
  );
}

// ---------------------------------------------------------------------------------------------
// Vehicle
// ---------------------------------------------------------------------------------------------

/** Vehicles whose parameters were read (or are being read) since connecting: no automatic read. */
const fetched = new Set<number>();

/** Read every parameter of `target`: by default the component picked in the connection bar
 *  (normally the shown vehicle's autopilot). */
export async function refreshParams(target: ComponentId | null = selectedComponentStore.get() ?? autopilotOf(vehicleStore.get()?.sysid)): Promise<void> {
  if (!target) throw new Error(t`No vehicle connected`);
  const { sysid, compid } = target;
  const snap = snapshotStore.get();
  const vehicle = snap.vehicles.find((v) => v.sysid === sysid);
  const isAutopilot = vehicle?.compid === compid;
  const onLink = snap.components.find((c) => c.sysid === sysid && c.compid === compid);
  const component = isAutopilot ? null : onLink ? componentLabel(onLink) : `${sysid}-COMPONENT ${compid}`;
  const firmware = isAutopilot ? vehicle.firmware : null;
  if (isAutopilot) fetched.add(sysid);
  const link = linkStore.get().link;
  const waiting = paramStore.get().waitingForDisarm;
  update({ loading: { done: 0, total: 0 }, error: null, waitingForDisarm: isAutopilot && waiting === sysid ? null : waiting });
  try {
    const set = await api.paramsDownload(sysid, compid);
    const prev = paramStore.get();
    const keepPending = prev.sysid === sysid && prev.compid === compid ? prev.pending : new Map<string, number>();
    setParams(set.params, {
      generation: paramStore.get().generation + 1,
      sysid,
      compid,
      link,
      component,
      firmware,
      hasDefaults: set.hasDefaults,
      source: set.via === "ftp" ? "MAVFTP" : set.via === "log" ? LOG_SOURCE : "parameter list",
      pending: keepPending,
      loading: null,
    });
    if (firmware) loadMeta(firmware, sysid);
  } catch (e) {
    update({ loading: null, error: String(e) });
    throw e;
  }
}

/** "4.5.7", "4.6.0-beta" (as Rust's FirmwareVersion::label). */
export function versionLabel(v: FirmwareVersion | null | undefined): string | null {
  if (!v) return null;
  const n = `${v.major}.${v.minor}.${v.patch}`;
  return v.release === "official" ? n : `${n}-${v.release}`;
}

const metaKey = (firmware: Firmware, version: FirmwareVersion | null | undefined) => `${firmware}|${versionLabel(version) ?? ""}`;

/** The newest documentation request; an older one finishing later is dropped. */
let metaWanted: string | null = null;

/** Load the descriptions for `firmware`, matched to vehicle `sysid`'s version when it has
 *  reported one (no vehicle: a file opened offline, the latest documentation). Does nothing
 *  when that set is already shown or loading. */
export async function loadMeta(firmware: Firmware, sysid?: number | null) {
  if (firmware === "Px4" || firmware === "Unknown") return;
  const vehicle = sysid == null ? undefined : snapshotStore.get().vehicles.find((v) => v.sysid === sysid);
  const key = metaKey(firmware, vehicle?.firmware === firmware ? vehicle.firmwareVersion : null);
  if (metaStore.get()?.key === key || metaWanted === key) return;
  metaWanted = key;
  try {
    const m = await api.paramMeta(firmware, vehicle ? vehicle.sysid : undefined);
    if (metaWanted === key) metaStore.set({ ...m, firmware, key });
  } catch (e) {
    const error = String(e);
    if (metaWanted === key) logMessage(t`Parameter dictionary: ${error}`, 4);
  } finally {
    if (metaWanted === key) metaWanted = null;
  }
}

/** The parameter dictionary shown, for "Not in the … dictionary": "ArduPilot 4.5.7". */
export function docsName(m: MetaSet | null): string | undefined {
  if (!m || Object.keys(m.params).length === 0) return undefined;
  const version = m.docsVersion;
  if (version) return `ArduPilot ${version}`;
  return m.docsMatch === "missionPlanner" ? "Mission Planner" : t`latest ArduPilot`;
}

/** One line on which parameter dictionary is shown and how well it fits the vehicle, plus a longer
 *  explanation (tooltip) and whether it deserves attention. */
export function describeMeta(m: MetaSet | null): { text: string; title: string; warn: boolean } {
  if (!m) return { text: t`loading / not available`, title: "", warn: false };
  const source = m.source;
  const version = m.vehicleVersion ?? "";
  const release = m.docsVersion ?? "";
  const fileDate = m.fileDate;
  const date = fileDate ? " " + t`Downloaded ${fileDate}.` : "";
  switch (m.docsMatch) {
    case "exact":
      return {
        text: t`${source} (matches the vehicle)`,
        title: t`ArduPilot's parameter dictionary for release ${release}, the firmware the vehicle runs.` + date,
        warn: false,
      };
    case "closest":
      return {
        text: version ? t`${source} (closest to the vehicle's ${version})` : t`${source} (closest to the vehicle's version)`,
        title:
          t`ArduPilot has published no parameter dictionary for ${version}; this is the nearest published release of the same series. A parameter added in between has no description.` +
          date,
        warn: false,
      };
    case "latest":
      return {
        text: version ? t`${source}, not the vehicle's ${version}` : t`${source} (vehicle version unknown)`,
        title:
          (version
            ? t`No parameter dictionary for ${version} on this PC or the server (development builds have none), so the latest is shown.`
            : t`The vehicle hasn't reported its firmware version, so the latest dictionary is shown.`) +
          " " +
          t`Options and ranges may differ from the vehicle's.` +
          date,
        warn: !!version,
      };
    case "missionPlanner":
      return {
        text: version ? t`${source}'s copy, not the vehicle's ${version}` : t`${source}'s copy`,
        title:
          t`ArduPilot's parameter dictionary isn't on this PC and couldn't be downloaded; Mission Planner's copy is shown (it may be for another version). SETTINGS > Online services > Parameter dictionaries downloads them for offline use.` +
          date,
        warn: true,
      };
  }
}

// ---------------------------------------------------------------------------------------------
// Edits
// ---------------------------------------------------------------------------------------------

/** Record an edit; editing back to the vehicle's value clears it. */
export function setPending(name: string, value: number) {
  const s = paramStore.get();
  const p = s.byName.get(name);
  if (!p || !Number.isFinite(value)) return;
  const pending = new Map(s.pending);
  if (Math.abs(value - p.value) < 1e-7 * Math.max(1, Math.abs(p.value))) pending.delete(name);
  else pending.set(name, value);
  update({ pending });
}

export function discardPending(name?: string) {
  const s = paramStore.get();
  if (!name) return update({ pending: new Map() });
  const pending = new Map(s.pending);
  pending.delete(name);
  update({ pending });
}

/** Problems with the pending edits that deserve a confirmation before writing. */
export function pendingWarnings(): string[] {
  const s = paramStore.get();
  const out: string[] = [];
  for (const [name, v] of s.pending) {
    const m = metaFor(name);
    if (m?.readOnly) out.push(t`${name} is read-only`);
    else if (m?.range && (v < m.range[0] || v > m.range[1])) {
      const [min, max] = m.range;
      out.push(t`${name} = ${v} is outside ${min} … ${max}`);
    }
  }
  return out;
}

export interface WriteResult {
  written: string[];
  failed: string[];
  rebootNeeded: string[];
  enabledFeature: boolean;
}

/** Why a list read before the link changed isn't written. */
const readAgain = () => t`These parameters were read on an earlier connection: press Refresh Params first`;

/** Write every pending edit (…_ENABLE last, as Mission Planner does, so a feature is set up
 *  before it's switched on). Each is confirmed by the value the vehicle reports back. */
export async function writePending(): Promise<WriteResult> {
  const s = paramStore.get();
  if (s.writing) throw new Error(t`A write is already running`);
  if (s.sysid === null) throw new Error(t`These parameters aren't from a connected vehicle`);
  if (!onThisLink(s)) throw new Error(readAgain());
  const component = s.component;
  if (!fromLink(s)) throw new Error(component ? t`${component} is no longer on the link` : t`Vehicle not connected`);
  const names = [...s.pending.keys()].sort((a, b) => Number(a.endsWith("_ENABLE")) - Number(b.endsWith("_ENABLE")) || naturalCompare(a, b));
  const result: WriteResult = { written: [], failed: [], rebootNeeded: [], enabledFeature: false };
  update({ writing: { done: 0, total: names.length } });
  const generation = s.generation;
  for (const [i, name] of names.entries()) {
    if (paramStore.get().generation !== generation) {
      result.failed.push(t`${name}: another parameter list was loaded meanwhile`);
      continue;
    }
    const p = paramStore.get().byName.get(name);
    const value = paramStore.get().pending.get(name);
    if (!p || value === undefined) continue;
    if (!onThisLink(s)) {
      result.failed.push(t`${name}: the link dropped`);
      continue;
    }
    try {
      const got = await api.paramSet(s.link, s.sysid, s.compid, name, value, p.ptype);
      const cur = paramStore.get();
      if (cur.generation !== generation) {
        result.failed.push(t`${name}: written, but another parameter list was loaded meanwhile`);
        continue;
      }
      const params = cur.params.map((x) => (x.name === name ? { ...x, value: got } : x));
      const pending = new Map(cur.pending);
      if (Math.abs(got - value) <= 1e-4 * Math.max(1, Math.abs(value))) {
        pending.delete(name);
        result.written.push(name);
        if (metaFor(name)?.rebootRequired) result.rebootNeeded.push(name);
        if (name.endsWith("_ENABLE")) result.enabledFeature = true;
      } else {
        result.failed.push(t`${name}: the vehicle kept ${got}`);
      }
      setParams(params, { pending, writing: { done: i + 1, total: names.length } });
    } catch (e) {
      const error = String(e);
      result.failed.push(t`${name}: ${error}`);
      update({ writing: { done: i + 1, total: names.length } });
    }
  }
  update({ writing: null });
  return result;
}

export async function commitToFlash() {
  const s = paramStore.get();
  if (s.sysid === null) throw new Error(t`No vehicle`);
  if (!onThisLink(s)) throw new Error(readAgain());
  await api.paramsCommit(s.sysid, s.compid);
}

// ---------------------------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------------------------

export interface FileLoadResult {
  changed: number;
  unchanged: number;
  unknown: string[];
}

/** Load a .param file. With vehicle parameters: its values become pending edits (only the
 *  ones that differ). Without: the file itself is shown, for viewing/editing offline. */
export async function loadFile(path: string): Promise<FileLoadResult> {
  const entries = await api.paramsLoadFile(path);
  const s = paramStore.get();
  if (s.sysid === null || s.params.length === 0) {
    const file = path.split(/[\\/]/).pop() ?? path;
    setParams(
      entries.map(([name, value]) => ({ name, value, ptype: Number.isInteger(value) ? 6 : 9, default: null })),
      {
        generation: s.generation + 1,
        sysid: null,
        compid: null,
        component: null,
        firmware: s.firmware,
        hasDefaults: false,
        source: `file ${file}`,
        pending: new Map(),
        error: null,
      },
    );
    return { changed: 0, unchanged: entries.length, unknown: [] };
  }
  const pending = new Map(s.pending);
  const result: FileLoadResult = { changed: 0, unchanged: 0, unknown: [] };
  for (const [name, value] of entries) {
    const p = s.byName.get(name);
    if (!p) result.unknown.push(name);
    else if (Math.abs(p.value - value) > 1e-6 * Math.max(1, Math.abs(value))) {
      pending.set(name, value);
      result.changed++;
    } else result.unchanged++;
  }
  update({ pending });
  return result;
}

/** Save the shown values (vehicle values with pending edits applied). */
export async function saveFile(path: string) {
  const s = paramStore.get();
  await api.paramsSaveFile(
    path,
    s.params.map((p) => [p.name, shownValue(p, s.pending)]),
  );
}

export interface CompareRow {
  name: string;
  current: number | null;
  file: number;
}

/** Differences between the shown values and a .param file. */
export async function compareWithFile(path: string): Promise<CompareRow[]> {
  const entries = await api.paramsLoadFile(path);
  const s = paramStore.get();
  const rows: CompareRow[] = [];
  for (const [name, file] of entries) {
    const p = s.byName.get(name);
    const current = p ? shownValue(p, s.pending) : null;
    if (current === null || Math.abs(current - file) > 1e-6 * Math.max(1, Math.abs(file))) rows.push({ name, current, file });
  }
  return rows.sort((a, b) => naturalCompare(a.name, b.name));
}

// ---------------------------------------------------------------------------------------------
// Auto-download on connect (like Mission Planner), progress events
// ---------------------------------------------------------------------------------------------

/** Setting for the "Pull params on connect" box under the connection fields (default on). MCS
 *  never reads the full list on its own otherwise (user requirement): only Refresh Params, this
 *  read on connect, and the re-read after writing an *_ENABLE parameter. */
export const PULL_ON_CONNECT_KEY = "conn.pullParams";

let started = false;
export async function startParams() {
  if (started) return;
  started = true;
  await onEvent("param-progress", (payload) => {
    if (paramStore.get().loading) update({ loading: payload });
  });

  snapshotStore.subscribe(() => {
    // The vehicle's version arrives a moment after it connects (AUTOPILOT_VERSION): switch the
    // descriptions shown for it to the matching release.
    const meta = metaStore.get();
    const ps = paramStore.get();
    const shownId = ps.sysid ?? (ps.params.length ? null : vehicleStore.get()?.sysid); // not over a file being viewed
    const shown = snapshotStore.get().vehicles.find((v) => v.sysid === shownId);
    if (meta && shown?.connected && shown.firmware === meta.firmware && meta.key !== metaKey(shown.firmware, shown.firmwareVersion)) {
      loadMeta(shown.firmware, shown.sysid);
    }
    // A telemetry log playing: its parameters are read from the log (quick, nothing sent), so
    // neither the box nor an armed vehicle holds the read back.
    const fromLog = linkStore.get().playback;
    for (const v of snapshotStore.get().vehicles) {
      if (fetched.has(v.sysid) || !v.connected) continue;
      // Not wanted: treat this connection as handled (ticking the box later doesn't start a read;
      // it applies from the next connect).
      if (!fromLog && !getSetting(PULL_ON_CONNECT_KEY, true)) {
        fetched.add(v.sysid);
        if (paramStore.get().waitingForDisarm === v.sysid) update({ waitingForDisarm: null });
        loadMeta(v.firmware, v.sysid);
        continue;
      }
      // Armed (likely flying): don't pull every parameter now; read once it disarms.
      if (v.armed && !fromLog) {
        if (paramStore.get().waitingForDisarm !== v.sysid && vehicleStore.get()?.sysid === v.sysid) {
          update({ waitingForDisarm: v.sysid });
          loadMeta(v.firmware, v.sysid);
          const sysid = v.sysid;
          logMessage(t`Vehicle ${sysid} is armed: parameters will be read when it disarms (or press Refresh Params on VEHICLE).`, 5);
        }
        continue;
      }
      if (paramStore.get().waitingForDisarm === v.sysid) update({ waitingForDisarm: null });
      fetched.add(v.sysid);
      loadMeta(v.firmware, v.sysid);
      // After the mission read (1.5 s) so the two transfers don't share a slow radio link.
      setTimeout(() => {
        if (vehicleStore.get()?.sysid !== v.sysid) return; // only the vehicle being shown
        if (vehicleStore.get()?.armed && !linkStore.get().playback) {
          fetched.delete(v.sysid); // armed meanwhile: wait for it to disarm (above)
          return;
        }
        refreshParams({ sysid: v.sysid, compid: v.compid }).catch((err) => {
          fetched.delete(v.sysid);
          const sysid = v.sysid;
          const error = String(err);
          logMessage(t`Could not read parameters from vehicle ${sysid}: ${error}`, 4);
        });
      }, 3000);
    }
  });
  let lastLink = linkStore.get().link;
  linkStore.subscribe(() => {
    const { link, connected } = linkStore.get();
    if (!connected || link !== lastLink) {
      lastLink = link;
      fetched.clear();
      if (singleParamStore.get().sysid !== null) singleParamStore.set({ sysid: null, values: new Map() });
      if (paramStore.get().waitingForDisarm !== null) update({ waitingForDisarm: null });
    }
  });

  // A telemetry log playing passed a parameter read, or jumped elsewhere: show the values that
  // apply now (a read in progress already gets nearly the same).
  let generation = tlogStore.get().playback?.generation ?? null;
  tlogStore.subscribe(() => {
    const g = tlogStore.get().playback?.generation ?? null;
    if (g === generation) return;
    generation = g;
    const s = paramStore.get();
    if (g === null || !linkStore.get().playback || s.loading || s.sysid === null || s.compid === null || s.source !== LOG_SOURCE) return;
    refreshParams({ sysid: s.sysid, compid: s.compid }).catch((err) => {
      const error = String(err);
      logMessage(t`Could not read parameters from the log: ${error}`, 4);
    });
  });
}
