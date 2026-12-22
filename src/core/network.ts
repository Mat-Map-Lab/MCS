// Online mode (RFC #148) as the UI sees it: the network state, owned by Rust (mcs-net; saved in
// %LOCALAPPDATA%\MCS\network.json, overlaid by the administrator's policy). The status indicator
// in the top bar and SYSTEM > Online services read and change it here (the maps follow it).
// Vehicle links never depend on it. The web planner has no Rust side: there it stays null.
import { t } from "@lingui/core/macro";
import { api } from "./api";
import { onEvent } from "./events";
import { REMOTE, WEB } from "./platform";
import { getSetting, isSettingSaved, removeSettings, setSetting } from "./settings";
import { createStore } from "./store";
import type { NetAsk, NetOverview, NetStatus, NetworkState, ServiceGroup } from "./types";

/** The status Rust last sent (null until it has, and on the web). */
export const networkStore = createStore<NetStatus | null>(null);
/** The groups and their settings (SYSTEM > Online services shows it all); null until asked. */
export const netOverviewStore = createStore<NetOverview | null>(null);

let overviewFollowed = false;
/** Ask for the groups' settings once, quietly (the maps' cached-only note), and again whenever
 *  the status changes (a policy, the state). SYSTEM > Online services refreshes it itself. */
export function followNetOverview() {
  if (overviewFollowed || WEB) return;
  overviewFollowed = true;
  const ask = () =>
    api.netOverview().then(
      (o) => netOverviewStore.set(o),
      () => {},
    );
  void ask();
  networkStore.subscribe(() => void ask());
}

/** Why a group's downloads can't happen now (null: they can; Ask first asks, so it can). */
export type DownloadsBlocked =
  { why: "offline" } | { why: "noConnection" } | { why: "groupOff"; label: string; locked: boolean } | { why: "noMirror"; label: string };

export function downloadsBlocked(group: ServiceGroup, status: NetStatus | null, overview: NetOverview | null): DownloadsBlocked | null {
  if (status?.state === "off") return { why: "offline" };
  const row = overview?.groups.find((g) => g.group === group);
  if (row?.setting.value === "off") return { why: "groupOff", label: row.label, locked: row.setting.locked };
  // Mirrors only: the user's tile servers are still asked (they are the user's own).
  if (status?.state === "mirrorsOnly" && row && group !== "userServers" && !row.services.some((s) => s.mirror)) return { why: "noMirror", label: row.label };
  if (status?.noConnection) return { why: "noConnection" };
  return null;
}
/** Questions waiting for the user's answer (a group set to Ask, or a metered connection). */
export const netAskStore = createStore<NetAsk[]>([]);
/** Bumped each time MCS goes from Off to online (maps reload what they lacked). */
export const backOnlineStore = createStore(0);

export const STATE_LABELS: Record<NetworkState, string> = {
  get off() {
    return t({ message: "Offline", context: "network state" });
  },
  get mirrorsOnly() {
    return t({ message: "Mirrors only", context: "network state" });
  },
  get online() {
    return t({ message: "Online", context: "network state" });
  },
};

function adopt(s: NetStatus) {
  const was = networkStore.get()?.state;
  networkStore.set(s);
  if (was === "off" && s.state !== "off") backOnlineStore.update((n) => n + 1);
}

let started = false;
/** Listen to Rust's status and questions (once, at start; not on the web). */
export function startNetwork() {
  if (started || WEB) return;
  started = true;
  void onEvent("net-status", adopt);
  void onEvent("net-ask", (a) => netAskStore.update((l) => (l.some((x) => x.group === a.group && x.metered === a.metered) ? l : [...l, a])));
  api.netStatus().then(adopt, (e) => console.error("network status failed", e));
  // The PC's own questions are answered there (a browser has none).
  if (!REMOTE) {
    api.netPendingAsks().then(
      (l) => netAskStore.set(l),
      () => {},
    );
  }
}

/** Change the state (Off / Mirrors only / Online). Rejects while the policy locks it. */
export async function setNetworkState(network: NetworkState): Promise<NetStatus> {
  await userChoseNetwork();
  const s = await api.netSetState(network);
  adopt(s);
  return s;
}

/** The old UI settings handed to Rust once (`migrateNetworkSettings`). */
const LEGACY_KEYS = ["map.online", "map.commercialTiles"];
let userChose = false;

/** Call before sending a network setting the user chose (the state, a group). The old UI settings
 *  are never handed over after that, so they can't undo the choice: not later in a hand-over
 *  under way, not at the next start (they are removed: that works even when storage is full and
 *  the marker can't be written). A hand-over already sending finishes first, so the user's choice
 *  is sent last. */
export async function userChoseNetwork(): Promise<void> {
  if (WEB) return;
  userChose = true;
  setSetting(NET_MIGRATED_KEY, true);
  removeSettings((k) => LEGACY_KEYS.includes(k));
  await migration;
}

/** Offline by choice or by policy, or the policy locks the state: outside links aren't opened
 *  either (externalLinks.ts). */
export function linksBlocked(): boolean {
  const s = networkStore.get();
  return !!s && (s.state === "off" || s.locked);
}

/** Answer a question; it leaves the list. */
export async function answerAsk(ask: NetAsk, answer: "allow" | "justThisOnce" | "notNow") {
  netAskStore.update((l) => l.filter((x) => !(x.group === ask.group && x.metered === ask.metered)));
  await api.netAnswer(ask.group, ask.metered, answer);
}

// ------------------------------------------------------------------ from the old settings

/** Marks that the UI's old network settings were handed to Rust (once per PC). */
export const NET_MIGRATED_KEY = "net.migrated.v1";

let migration: Promise<void> | null = null;
/** Before Rust owned them, the maps' Online box (`map.online`) and the Google / Bing choice
 *  (`map.commercialTiles`) were UI settings. Hand a saved "off" / "on" to Rust once, so nothing
 *  that was offline comes online after the update. */
export function migrateNetworkSettings(): Promise<void> {
  if (WEB) return Promise.resolve();
  migration ??= (async () => {
    // Checked before each step: the user may choose meanwhile (their choice wins).
    const done = () => userChose || getSetting(NET_MIGRATED_KEY, false);
    if (done()) return;
    if (isSettingSaved("map.online") && getSetting<boolean>("map.online", true) === false) await api.netSetState("off");
    if (done()) return;
    if (isSettingSaved("map.commercialTiles") && getSetting<boolean>("map.commercialTiles", false) === true) await api.setCommercialTiles(true);
    setSetting(NET_MIGRATED_KEY, true);
  })().catch((e) => {
    migration = null;
    console.error("network settings migration failed", e);
  });
  return migration;
}
