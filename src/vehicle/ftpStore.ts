// VEHICLE > MAVFTP: the files of a vehicle component (ArduPilot's SD card and its virtual
// @SYS / @PARAM / @ROMFS folders, PX4's file system) over MAVLink FTP. Rust does the protocol
// (mcs_vehicle::ftp); this keeps the folder shown, its entries and the running transfer, and
// runs batches (several files, whole folders) one file at a time.
import { t } from "@lingui/core/macro";
import { type FtpAt, api } from "../core/api";
import { onEvent } from "../core/events";
import { createStore } from "../core/store";
import { type ComponentId, autopilotOf, linkStore, selectedComponentStore, selectedSysidStore, snapshotStore } from "../core/telemetry";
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
  /** The link the entries came from (`LinkStatus.link`). */
  link: number | null;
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

export const filesStore = createStore<FilesState>({ target: null, link: null, path: "/", entries: [], listing: false, error: null, transfer: null });

const update = (p: Partial<FilesState>) => filesStore.set({ ...filesStore.get(), ...p });

/** Shortcuts to the folders that matter on an ArduPilot vehicle. */
// Labels are getters: `t` runs when the list is shown, in the language of the moment.
export const PLACES: { path: string; label: string }[] = [
  {
    path: "/",
    get label() {
      return t`/ (root)`;
    },
  },
  {
    path: "/APM/LOGS",
    get label() {
      return t`/APM/LOGS: flight logs`;
    },
  },
  {
    path: "/APM/scripts",
    get label() {
      return t`/APM/scripts: Lua scripts`;
    },
  },
  {
    path: "/APM/terrain",
    get label() {
      return t`/APM/terrain: terrain data`;
    },
  },
  {
    path: "@SYS",
    get label() {
      return t`@SYS: system reports`;
    },
  },
  {
    path: "@PARAM",
    get label() {
      return t`@PARAM: packed parameters`;
    },
  },
  {
    path: "@ROMFS",
    get label() {
      return t`@ROMFS: firmware files`;
    },
  },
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
  const total = Math.max(0, Math.round(s));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const ss = String(total % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** Speed and time left of a transfer, once it has run long enough to tell: "4.2 KB/s · 0:42 left". */
export function transferRate(tr: Transfer, now: number): string | null {
  const secs = (now - tr.started) / 1000;
  if (secs < 1 || tr.done <= 0) return null;
  const rate = tr.done / secs;
  const speed = `${formatSize(rate)}/s`;
  if (tr.total <= tr.done) return speed;
  const left = formatDuration((tr.total - tr.done) / rate);
  return t`${speed} · ${left} left`;
}

/** A name from the vehicle that can't be a file or folder on this PC, as one path part (a
 *  folder download would otherwise put it elsewhere, or fail). */
export function localNameProblem(name: string): string | null {
  if (!name || name === "." || name === ".." || /[<>:"/\\|?*\x00-\x1f]/.test(name) || /[. ]$/.test(name)) return t`not a name a file on this PC can have`;
  if (/^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(name)) return t`a reserved name on Windows`;
  return null;
}

/** A name the vehicle can store as one path part. */
export function nameProblem(name: string): string | null {
  if (!name.trim()) return t`Type a name`;
  if (/[/\\\0]/.test(name)) return t`No / or \\ in a name`;
  if (name === "." || name === "..") return t`Not a name`;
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
  return (
    snap.vehicles.some((v) => v.sysid === t.sysid && v.compid === t.compid && v.connected) ||
    snap.components.some((c) => c.sysid === t.sysid && c.compid === t.compid)
  );
}

/** The compid the commands take: null for the vehicle's autopilot. */
function compidOf(t: ComponentId): number | null {
  return snapshotStore.get().vehicles.some((v) => v.sysid === t.sysid && v.compid === t.compid) ? null : t.compid;
}

export const sameTarget = (a: ComponentId | null, b: ComponentId | null) => a?.sysid === b?.sysid && a?.compid === b?.compid;

let listGen = 0;

/** Read folder `path` of `target` (default: the one shown). The entries of another folder go
 *  at once: none are shown that don't belong to the folder named. */
export async function openFolder(path: string, target: ComponentId | null = filesStore.get().target ?? currentTarget()): Promise<void> {
  const gen = ++listGen;
  const cur = filesStore.get();
  const link = linkStore.get().link;
  const moved = !sameTarget(target, cur.target) || path !== cur.path || link !== cur.link;
  update({ target, link, path, listing: true, error: null, ...(moved ? { entries: [] } : {}) });
  if (!target) {
    update({ listing: false, entries: [], error: null });
    return;
  }
  try {
    const entries = await api.ftpList({ sysid: target.sysid, compid: compidOf(target), link }, path);
    if (gen === listGen) update({ entries, listing: false });
  } catch (e) {
    if (gen === listGen) update({ entries: [], listing: false, error: String(e) });
  }
}

export const refresh = () => openFolder(filesStore.get().path);

/** A component and one of its folders, on one link: what an action works on, taken once when
 *  it starts (a command for another link fails: "the link changed"). */
export interface Place {
  target: ComponentId;
  path: string;
  link: number;
}

/** The folder shown, its component and link. */
export function here(): Place {
  const { target, path, link } = filesStore.get();
  if (!target || link === null) throw new Error(t`No vehicle`);
  return { target, path, link };
}

/** Whether `p` is still the folder shown, with its listing read, on the link open now. */
export function stillHere(p: Place): boolean {
  const s = filesStore.get();
  return sameTarget(p.target, s.target) && p.path === s.path && p.link === s.link && p.link === linkStore.get().link && !s.listing && !s.error;
}

/** Where `p`'s commands go. */
const at = (p: Place): FtpAt => ({ sysid: p.target.sysid, compid: compidOf(p.target), link: p.link });

/** An error that ends a whole batch, not just its file. */
const ends = (e: unknown) => String(e) === "cancelled" || String(e).endsWith("the link changed");

/** Set when Cancel is pressed during a batch: no more files start. */
let stopped = false;

/** Run one file's transfer on `p`'s component, shown in the status line while it runs. */
async function transfer<T>(p: Place, path: string, direction: FtpDirection, batch: Transfer["batch"], run: (at: FtpAt) => Promise<T>): Promise<T> {
  update({ transfer: { path, direction, done: 0, total: 0, started: performance.now(), batch } });
  try {
    return await run(at(p));
  } finally {
    update({ transfer: null });
  }
}

/** File `name` of `p` to `dest` on this PC (replacing a file there); its size. */
export const download = (p: Place, name: string, dest: string) => {
  stopped = false;
  const path = joinPath(p.path, name);
  return transfer(p, path, "download", null, async (a) => (await api.ftpDownload(a, path, dest, true)) ?? 0);
};
export const viewText = (p: Place, name: string) => {
  stopped = false;
  const path = joinPath(p.path, name);
  return transfer(p, path, "download", null, (a) => api.ftpReadText(a, path));
};

export interface BatchResult {
  files: number;
  bytes: number;
  /** Files left alone: one of that name was already on this PC. */
  skipped: number;
  /** "name: why" for each file that failed. */
  failed: string[];
}

/** Every file under `entries` of folder `p` (folders read recursively), with where each goes
 *  under `destDir` on this PC; names this PC can't have go to `failed`. */
async function filesUnder(p: Place, entries: FtpEntry[], destDir: string, failed: string[]): Promise<{ remote: string; local: string; name: string }[]> {
  const out: { remote: string; local: string; name: string }[] = [];
  const walk = async (dir: string, local: string, list: FtpEntry[]) => {
    for (const e of list) {
      if (stopped) throw "cancelled";
      const remote = joinPath(dir, e.name);
      const bad = localNameProblem(e.name);
      if (bad) failed.push(t`${remote}: ${bad}`);
      else if (e.kind === "file") out.push({ remote, local: joinLocal(local, e.name), name: e.name });
      else {
        update({ transfer: { path: remote, direction: "download", done: 0, total: 0, started: performance.now(), batch: { index: 0, count: 0 } } });
        await walk(remote, joinLocal(local, e.name), await api.ftpList(at(p), remote));
      }
    }
  };
  try {
    await walk(p.path, destDir, entries);
  } finally {
    update({ transfer: null });
  }
  return out;
}

/** Download files and whole folders of folder `p` into `destDir`, keeping the folders. A file
 *  already on this PC is kept (skipped); nothing is written outside `destDir`. */
export async function downloadMany(p: Place, entries: FtpEntry[], destDir: string): Promise<BatchResult> {
  stopped = false;
  const r: BatchResult = { files: 0, bytes: 0, skipped: 0, failed: [] };
  const jobs = await filesUnder(p, entries, destDir, r.failed);
  for (const [i, j] of jobs.entries()) {
    if (stopped) throw "cancelled";
    try {
      const n = await transfer(p, j.remote, "download", { index: i + 1, count: jobs.length }, (a) => api.ftpDownload(a, j.remote, j.local, false, destDir));
      if (n === null) r.skipped++;
      else {
        r.bytes += n;
        r.files++;
      }
    } catch (e) {
      if (ends(e)) throw e;
      const name = j.name;
      const error = String(e);
      r.failed.push(t`${name}: ${error}`);
    }
  }
  return r;
}

/** Upload files from this PC into folder `p` (replacing ones with the same name). */
export async function uploadMany(p: Place, sources: string[]): Promise<BatchResult> {
  stopped = false;
  const r: BatchResult = { files: 0, bytes: 0, skipped: 0, failed: [] };
  try {
    for (const [i, source] of sources.entries()) {
      if (stopped) throw "cancelled";
      const name = baseName(source);
      const path = joinPath(p.path, name);
      try {
        await transfer(p, path, "upload", sources.length > 1 ? { index: i + 1, count: sources.length } : null, (a) => api.ftpUpload(a, source, path));
        r.files++;
      } catch (e) {
        if (ends(e)) throw e;
        const error = String(e);
        r.failed.push(t`${name}: ${error}`);
      }
    }
  } finally {
    const s = filesStore.get();
    if (sameTarget(p.target, s.target) && p.path === s.path) await refresh();
  }
  return r;
}

/** The file name of a path on this PC. */
export const baseName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export const cancelTransfer = () => {
  stopped = true;
  return api.ftpCancel();
};

/** A one-step operation on `p`'s component; the folder shown is read again after a change. */
async function op<T>(p: Place, run: (at: FtpAt) => Promise<T>, reread = true): Promise<T> {
  const r = await run(at(p));
  if (reread) await refresh();
  return r;
}

/** Delete files and empty folders of folder `p`; "name: why" for each that stayed. Only entries
 *  of the listing shown for `p` (none while another folder's listing is on its way). */
export async function removeMany(p: Place, entries: FtpEntry[]): Promise<string[]> {
  if (!stillHere(p) || entries.some((e) => !filesStore.get().entries.some((x) => x.name === e.name && x.kind === e.kind))) {
    throw new Error(t`The folder shown changed: nothing was deleted`);
  }
  const failed: string[] = [];
  try {
    for (const e of entries) {
      try {
        await api.ftpRemove(at(p), joinPath(p.path, e.name), e.kind);
      } catch (err) {
        if (ends(err)) throw err;
        const name = e.name;
        const error = String(err);
        failed.push(e.kind === "dir" && error.endsWith("failed") ? t`${name}: not empty` : t`${name}: ${error}`);
      }
    }
  } finally {
    await refresh();
  }
  return failed;
}

export const createFolder = (p: Place, name: string) => op(p, (a) => api.ftpCreateDir(a, joinPath(p.path, name)));
export const rename = (p: Place, from: string, to: string) => op(p, (a) => api.ftpRename(a, joinPath(p.path, from), joinPath(p.path, to)));
export const crc = (p: Place, name: string) => op(p, (a) => api.ftpCrc(a, joinPath(p.path, name)), false);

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
