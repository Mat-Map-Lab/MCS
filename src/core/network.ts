// Online mode (RFC #148) as the UI sees it: the network state, owned by Rust (mcs-net; saved in
// %LOCALAPPDATA%\MCS\network.json, overlaid by the administrator's policy). The status indicator
// in the top bar and SYSTEM > Online services read and change it here (the maps follow it).
// Vehicle links never depend on it. The web planner has no Rust side: there it stays null.
import { api } from "./api";
import { onEvent } from "./events";
import { WEB } from "./platform";
import { getSetting, isSettingSaved, setSetting } from "./settings";
import { createStore } from "./store";
import type { NetAsk, NetStatus, NetworkState } from "./types";

/** The status Rust last sent (null until it has, and on the web). */
export const networkStore = createStore<NetStatus | null>(null);
/** Questions waiting for the user's answer (a group set to Ask, or a metered connection). */
export const netAskStore = createStore<NetAsk[]>([]);
/** Bumped each time MCS goes from Off to online (maps reload what they lacked). */
export const backOnlineStore = createStore(0);

export const STATE_LABELS: Record<NetworkState, string> = { off: "Offline", mirrorsOnly: "Mirrors only", online: "Online" };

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
  api.netPendingAsks().then((l) => netAskStore.set(l), () => {});
}

/** Change the state (Off / Mirrors only / Online). Rejects while the policy locks it. */
export async function setNetworkState(network: NetworkState): Promise<NetStatus> {
  userChoseNetwork();
  const s = await api.netSetState(network);
  adopt(s);
  return s;
}

/** The user chose a network setting (the state, a group): the old UI settings are never handed
 *  over after that, even if their hand-over failed, so they can't undo the choice at the next
 *  start. */
export function userChoseNetwork() {
  if (!WEB) setSetting(NET_MIGRATED_KEY, true);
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
    if (getSetting(NET_MIGRATED_KEY, false)) return;
    if (isSettingSaved("map.online") && getSetting<boolean>("map.online", true) === false) await api.netSetState("off");
    if (isSettingSaved("map.commercialTiles") && getSetting<boolean>("map.commercialTiles", false) === true) await api.setCommercialTiles(true);
    setSetting(NET_MIGRATED_KEY, true);
  })().catch((e) => {
    migration = null;
    console.error("network settings migration failed", e);
  });
  return migration;
}
