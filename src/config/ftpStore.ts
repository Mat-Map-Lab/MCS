// CONFIG > MAVFTP: the files of a vehicle component (ArduPilot's SD card and its virtual
// @SYS / @PARAM / @ROMFS folders, PX4's file system) over MAVLink FTP. Rust does the protocol
// (mcs_vehicle::ftp); this keeps the folder shown, its entries and the running transfer, and
// runs batches (several files, whole folders) one file at a time.
import { api } from "../core/api";
import { onEvent } from "../core/events";
import { createStore } from "../core/store";
import { type ComponentId, autopilotOf, selectedComponentStore, selectedSysidStore, snapshotStore } from "../core/telemetry";
import type { FtpDirection, FtpEntry } from "../core/types";

export interface Transfer {
  /** The file on the vehicle (or, while a folder download lists its files, that folder). */
  path: string;
  direction: FtpDirection;
  done: number;
  /** 0: the vehicle didn't say how big the file is. */
  total: number;
  /** When this file started (ms, `performance.now()`), for the speed. */
  started: number;
  /** In a batch: this file's number (1-based) and how many there are; 0 while listing. */
  batch: { index: number; count: number } | null;
}

export interface FilesState {
  /** The component whose files are shown. */
  target: ComponentId | null;
  /** The folder shown ("/" is the root). */
  path: string;
  entries: FtpEntry[];
  /** The listing is being read. */
  listing: boolean;
  /** Why the last listing failed. */
  error: string | null;
  /** The running download / upload / view. */
  transfer: Transfer | null;
}

export const filesStore = createStore<FilesState>({ target: null, path: "/", entries: [], listing: false, error: null, transfer: null });

const update = (p: Partial<FilesState>) => filesStore.set({ ...filesStore.get(), ...p });

/** Shortcuts to the folders that matter on an ArduPilot vehicle. */
export const PLACES: { path: string; label: string }[] = [
  { path: "/", label: "/ (root)" },
  { path: "/APM/LOGS", label: "/APM/LOGS: flight logs" },
  { path: "/APM/scripts", label: "/APM/scripts: Lua scripts" },
  { path: "/APM/terrain", label: "/APM/terrain: terrain data" },
  { path: "@SYS", label: "@SYS: system reports" },
  { path: "@PARAM", label: "@PARAM: packed parameters" },
  { path: "@ROMFS", label: "@ROMFS: firmware files" },
];

/** `dir` and `name` joined with one "/". */
export function joinPath(dir: string, name: string): string {
  return dir.endsWith("/") ? `${dir}${name}` : `${dir}/${name}`;
}

/** A path on this PC: `dir` and `name` joined with the separator `dir` uses. */
export function joinLocal(dir: string, name: string): string {
  const sep = dir.includes("\\") ? "\\" : "/";
  return dir.endsWith(sep) ? `${dir}${name}` : `${dir}${sep}${name}`;
}

/** The folder above `path` ("/APM/LOGS" → "/APM", "@SYS" → "/"); null at the root. */
export function parentPath(path: string): string | null {
  const p = path.replace(/\/+$/, "");
  if (p === "" || p === "/") return null;
  const i = p.lastIndexOf("/");
  return i <= 0 ? "/" : p.slice(0, i);
}

/** "/APM/LOGS" → [["/", "/"], ["APM", "/APM"], ["LOGS", "/APM/LOGS"]]; "@SYS" → [["/", "/"], ["@SYS", "@SYS"]]. */
export function crumbs(path: string): [string, string][] {
  const out: [string, string][] = [["/", "/"]];
  let at = path.startsWith("/") ? "" : null;
  for (const part of path.split("/").filter(Boolean)) {
    at = at === null ? part : `${at}/${part}`;
    out.push([part, at]);
  }
  return out;
}

/** Bytes as "512 B", "12.3 KB", "4.1 MB" (powers of 1024, as file managers show them). */
export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const units = ["KB", "MB", "GB"];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

/** Seconds as "0:42", "12:05", "1:02:03". */
export function formatDuration(s: number): string {
  const t = Math.max(0, Math.round(s));
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const ss = String(t % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** Speed and time left of a transfer, once it has run long enough to tell: "4.2 KB/s · 0:42 left". */
export function transferRate(t: Transfer, now: number): string | null {
  const secs = (now - t.started) / 1000;
  if (secs < 1 || t.done <= 0) return null;
  const rate = t.done / secs;
  const left = t.total > t.done ? ` · ${formatDuration((t.total - t.done) / rate)} left` : "";
  return `${formatSize(rate)}/s${left}`;
}

/** A name the vehicle can store as one path part. */
export function nameProblem(name: string): string | null {
  if (!name.trim()) return "Type a name";
  if (/[/\\\0]/.test(name)) return "No / or \\ in a name";
  if (name === "." || name === "..") return "Not a name";
  return null;
}

export type SortKey = "name" | "size";

/** Folders first, then by `key` (names without case, numbers in order; equal sizes by name).
 *  Folders have no size: by size they stay in name order. */
export function sortEntries(entries: FtpEntry[], key: SortKey, desc: boolean): FtpEntry[] {
  const byName = (a: FtpEntry, b: FtpEntry) => a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true });
  return [...entries].sort((a, b) => {
    if (a.kind !== b.kind) return a.kind === "dir" ? -1 : 1;
    if (a.kind === "dir" && key === "size") return byName(a, b);
    const c = key === "size" ? a.size - b.size || byName(a, b) : byName(a, b);
    return desc ? -c : c;
  });
}

/** The component the page works on: the one picked in the connection bar, else the shown
 *  vehicle's autopilot. */
export function currentTarget(): ComponentId | null {
  return selectedComponentStore.get() ?? autopilotOf(selectedSysidStore.get());
}

/** Whether `t` is on the link now. */
export function onLink(t: ComponentId | null): boolean {
  if (!t) return false;
  const snap = snapshotStore.get();
  return snap.vehicles.some((v) => v.sysid === t.sysid && v.compid === t.compid && v.connected) || snap.components.some((c) => c.sysid === t.sysid && c.compid === t.compid);
}

/** The compid the commands take: null for the vehicle's autopilot. */
function compidOf(t: ComponentId): number | null {
  return snapshotStore.get().vehicles.some((v) => v.sysid === t.sysid && v.compid === t.compid) ? null : t.compid;
}

const sameTarget = (a: ComponentId | null, b: ComponentId | null) => a?.sysid === b?.sysid && a?.compid === b?.compid;

let listGen = 0;

/** Read folder `path` of `target` (default: the one shown). */
export async function openFolder(path: string, target: ComponentId | null = filesStore.get().target ?? currentTarget()): Promise<void> {
  const gen = ++listGen;
  const changedTarget = !sameTarget(target, filesStore.get().target);
  update({ target, path, listing: true, error: null, ...(changedTarget ? { entries: [] } : {}) });
  if (!target) {
    update({ listing: false, entries: [], error: null });
    return;
  }
  try {
    const entries = await api.ftpList(target.sysid, compidOf(target), path);
    if (gen === listGen) update({ entries, listing: false });
  } catch (e) {
    if (gen === listGen) update({ entries: [], listing: false, error: String(e) });
  }
}

export const refresh = () => openFolder(filesStore.get().path);

/** The shown component, for a command. */
function targetNow(): [ComponentId, number | null] {
  const target = filesStore.get().target;
  if (!target) throw new Error("No vehicle");
  return [target, compidOf(target)];
}

/** Set when Cancel is pressed during a batch: no more files start. */
let stopped = false;

/** Run one file's transfer, shown in the status line while it runs. */
async function transfer<T>(path: string, direction: FtpDirection, batch: Transfer["batch"], run: (t: ComponentId, compid: number | null) => Promise<T>): Promise<T> {
  const [target, compid] = targetNow();
  update({ transfer: { path, direction, done: 0, total: 0, started: performance.now(), batch } });
  try {
    return await run(target, compid);
  } finally {
    update({ transfer: null });
  }
}

/** One file to `dest` on this PC; its size. */
export const download = (path: string, dest: string) => {
  stopped = false;
  return transfer(path, "download", null, (t, c) => api.ftpDownload(t.sysid, c, path, dest));
};
export const viewText = (path: string) => {
  stopped = false;
  return transfer(path, "download", null, (t, c) => api.ftpReadText(t.sysid, c, path));
};

export interface BatchResult {
  files: number;
  bytes: number;
  /** "name: why" for each file that failed. */
  failed: string[];
}

/** Every file under `entries` of the folder shown (folders read recursively), with where each
 *  goes under `destDir` on this PC. */
async function filesUnder(entries: FtpEntry[], destDir: string): Promise<{ remote: string; local: string; name: string }[]> {
  const [t, c] = targetNow();
  const out: { remote: string; local: string; name: string }[] = [];
  const walk = async (dir: string, local: string, list: FtpEntry[]) => {
    for (const e of list) {
      if (stopped) throw "cancelled";
      const remote = joinPath(dir, e.name);
      if (e.kind === "file") out.push({ remote, local: joinLocal(local, e.name), name: e.name });
      else {
        update({ transfer: { path: remote, direction: "download", done: 0, total: 0, started: performance.now(), batch: { index: 0, count: 0 } } });
        await walk(remote, joinLocal(local, e.name), await api.ftpList(t.sysid, c, remote));
      }
    }
  };
  try {
    await walk(filesStore.get().path, destDir, entries);
  } finally {
    update({ transfer: null });
  }
  return out;
}

/** Download files and whole folders of the folder shown into `destDir`, keeping the folders. */
export async function downloadMany(entries: FtpEntry[], destDir: string): Promise<BatchResult> {
  stopped = false;
  const jobs = await filesUnder(entries, destDir);
  const r: BatchResult = { files: 0, bytes: 0, failed: [] };
  for (const [i, j] of jobs.entries()) {
    if (stopped) throw "cancelled";
    try {
      r.bytes += await transfer(j.remote, "download", { index: i + 1, count: jobs.length }, (t, c) => api.ftpDownload(t.sysid, c, j.remote, j.local));
      r.files++;
    } catch (e) {
      if (String(e) === "cancelled") throw e;
      r.failed.push(`${j.name}: ${e}`);
    }
  }
  return r;
}

/** Upload files from this PC into the folder shown (replacing ones with the same name). */
export async function uploadMany(sources: string[]): Promise<BatchResult> {
  stopped = false;
  const dir = filesStore.get().path;
  const r: BatchResult = { files: 0, bytes: 0, failed: [] };
  try {
    for (const [i, source] of sources.entries()) {
      if (stopped) throw "cancelled";
      const name = baseName(source);
      try {
        await transfer(joinPath(dir, name), "upload", sources.length > 1 ? { index: i + 1, count: sources.length } : null, (t, c) =>
          api.ftpUpload(t.sysid, c, source, joinPath(dir, name)),
        );
        r.files++;
      } catch (e) {
        if (String(e) === "cancelled") throw e;
        r.failed.push(`${name}: ${e}`);
      }
    }
  } finally {
    await refresh();
  }
  return r;
}

/** The file name of a path on this PC. */
export const baseName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export const cancelTransfer = () => {
  stopped = true;
  return api.ftpCancel();
};

/** A one-step operation on the shown component; the folder is read again after a change. */
async function op<T>(run: (t: ComponentId, compid: number | null) => Promise<T>, reread = true): Promise<T> {
  const [t, c] = targetNow();
  const r = await run(t, c);
  if (reread) await refresh();
  return r;
}

/** Delete files and empty folders of the folder shown; "name: why" for each that stayed. */
export async function removeMany(entries: FtpEntry[]): Promise<string[]> {
  const [t, c] = targetNow();
  const dir = filesStore.get().path;
  const failed: string[] = [];
  try {
    for (const e of entries) {
      try {
        await api.ftpRemove(t.sysid, c, joinPath(dir, e.name), e.kind);
      } catch (err) {
        failed.push(`${e.name}: ${e.kind === "dir" && String(err).endsWith("failed") ? "not empty" : err}`);
      }
    }
  } finally {
    await refresh();
  }
  return failed;
}

export const createFolder = (name: string) => op((t, c) => api.ftpCreateDir(t.sysid, c, joinPath(filesStore.get().path, name)));
export const rename = (from: string, to: string) => {
  const dir = filesStore.get().path;
  return op((t, c) => api.ftpRename(t.sysid, c, joinPath(dir, from), joinPath(dir, to)));
};
export const crc = (name: string) => op((t, c) => api.ftpCrc(t.sysid, c, joinPath(filesStore.get().path, name)), false);

let started = false;
/** Follow `ftp-progress` (once). */
export function startFiles() {
  if (started) return;
  started = true;
  void onEvent("ftp-progress", (p) => {
    const cur = filesStore.get().transfer;
    if (cur && cur.path === p.path) update({ transfer: { ...cur, done: p.done, total: p.total } });
  });
}
