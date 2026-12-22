// Telemetry logs (.tlog: every MAVLink message in and out, as Mission Planner records them).
// Recording: on by default into Documents\MCS\logs (SYSTEM > Settings changes both); the choice is
// a setting, sent to Rust at start (main.tsx) and on change. Playback (DATA > Log Playback):
// a log is a link (`connect({ kind: "tlog", path })`), so every panel shows the recorded flight;
// its position, speed and pause come as `tlog` events (src-tauri/src/tlog.rs).
import { api } from "./api";
import { onEvent } from "./events";
import { getSetting, setSetting } from "./settings";
import { createStore } from "./store";
import type { TlogFolderInfo, TlogState } from "./types";

export const TLOG_RECORD_KEY = "tlog.record";
/** On unless the user unticks it (Mission Planner always records). */
export const TLOG_RECORD_DEFAULT = true;
/** The folder the user chose ("" = the default, Documents\MCS\logs). */
export const TLOG_DIR_KEY = "tlog.dir";

/** Logic functions pause while a log plays (DATA > Log Playback; on by default). */
export const TLOG_PAUSE_LOGIC_KEY = "tlog.pauseLogic";
export const TLOG_PAUSE_LOGIC_DEFAULT = true;

/** The HUD smooths the attitude and the flight path marker while a log plays (DATA > Log
 *  Playback; on by default; panels/hud/hudSmooth.ts). */
export const TLOG_SMOOTH_KEY = "tlog.smoothPlayback";
export const TLOG_SMOOTH_DEFAULT = true;

/** How far the "back" button jumps, in seconds. */
export const SKIP_BACK_S = 10;

/** Tell Rust whether logic functions pause during playback (the saved setting unless given). */
export function applyLogicPause(pause = getSetting(TLOG_PAUSE_LOGIC_KEY, TLOG_PAUSE_LOGIC_DEFAULT)): Promise<void> {
  return api.logicSetHoldInPlayback(pause);
}

/** The user's choice: saved, and in force at once. */
export function setLogicPause(pause: boolean): Promise<void> {
  setSetting(TLOG_PAUSE_LOGIC_KEY, pause);
  return applyLogicPause(pause);
}

/** The log recorded and the one played now. */
export const tlogStore = createStore<TlogState>({ recording: null, playback: null });
/** The logs folder in use and whether logs are recorded (null until Rust answered). */
export const tlogFolderStore = createStore<TlogFolderInfo | null>(null);

/** Playback speeds offered. */
export const PLAYBACK_SPEEDS = [0.25, 0.5, 1, 2, 5, 10, 25, 50];

/** How fast the vehicle's time runs against the clock (the maps' smoothing, Motion.setRate):
 *  the playback speed while a log plays, 0 paused, 1 live. */
export function playbackRate(): number {
  const p = tlogStore.get().playback;
  return p ? (p.playing ? p.speed : 0) : 1;
}

export const tlogRecordSetting = () => getSetting(TLOG_RECORD_KEY, TLOG_RECORD_DEFAULT);
export const tlogDirSetting = () => getSetting(TLOG_DIR_KEY, "");

// Changes go one after another so a slow answer can't overwrite a newer choice.
let queue: Promise<unknown> = Promise.resolve();

/** Tell Rust whether and where to record (the saved settings unless given). */
export function applyTlogRecording(record = tlogRecordSetting(), dir = tlogDirSetting()): Promise<TlogFolderInfo> {
  const next = queue.then(() => api.setTlogRecording(record, dir.trim() || null));
  queue = next.catch(() => {});
  return next.then((info) => {
    tlogFolderStore.set(info);
    return info;
  });
}

/** The user's choices: saved, and in force from the next connection. */
export function setTlogRecording(record: boolean): Promise<TlogFolderInfo> {
  setSetting(TLOG_RECORD_KEY, record);
  return applyTlogRecording(record);
}

export function setTlogDir(dir: string): Promise<TlogFolderInfo> {
  setSetting(TLOG_DIR_KEY, dir.trim());
  return applyTlogRecording(undefined, dir);
}

/** Play the log at `path` (replaces the link open now). */
export const playLog = (path: string) => api.connect({ kind: "tlog", path });

/** Play the log at `path` from `position` s (`playing` false: paused there), in one step: it
 *  replaces a log playing or no link, never a vehicle link (Rust refuses, checked as the link
 *  changes, so a vehicle connected meanwhile stays). */
export const playLogFrom = (path: string, position: number, playing: boolean) => api.tlogPlay(path, position, playing);

/** A log opened elsewhere (LOG REVIEW, Open with): ready on DATA > Log Playback as well, paused
 *  at its start, so Play is all that is left. Never replaces a vehicle link (false: one is
 *  connected); the log playing already is left as it is (true). */
export async function loadLogPaused(path: string): Promise<boolean> {
  if (samePath(tlogStore.get().playback?.path, path)) return true;
  const link = await api.linkStatus();
  if (link.connected && !link.playback) return false;
  await playLogFrom(path, 0, false);
  return true;
}

/** "1:02:03" / "2:03": a position or length in seconds. */
export function formatDuration(s: number): string {
  const t = Math.max(0, Math.floor(s));
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const sec = String(t % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** A log's file name, from its path. */
export const logName = (path: string) => path.split(/[\\/]/).pop() || path;

/** The same file (Windows paths: case doesn't matter). */
/** A file's identity by its path: Windows paths match whatever their case; elsewhere case tells
 *  files apart (as Rust's open logs: mcs_vehicle::open_log). */
export const pathKey = (path: string) => (navigator.userAgent.includes("Windows") ? path.toLowerCase() : path);

export const samePath = (a: string | null | undefined, b: string | null | undefined) => !!a && !!b && pathKey(a) === pathKey(b);

let started = false;
export async function startTlog() {
  if (started) return;
  started = true;
  await onEvent("tlog", (s) => tlogStore.set(s));
  try {
    tlogStore.set(await api.tlogState());
  } catch {
    /* backend not ready: events will update us */
  }
}
