// The network settings' editors (RFC #148), one component each and used everywhere the setting
// is offered (mcs-features): the state (the top bar's status menu, SYSTEM > Online services) and a
// group's setting (SYSTEM > Online services).
import { useId, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../core/api";
import { STATE_LABELS, downloadsBlocked, netOverviewStore, networkStore, setNetworkState, userChoseNetwork } from "../core/network";
import { useStore } from "../core/store";
import type { GroupSetting, NetworkState, ServiceGroup } from "../core/types";
import { refreshTilePolicy } from "../panels/map/tilePolicy";
import { toast } from "../shell/toast";

/** What SYSTEM > Online services shows; null until asked (refreshNetOverview). */
export { netOverviewStore };

export function refreshNetOverview(): Promise<void> {
  return api.netOverview().then(
    (o) => netOverviewStore.set(o),
    (e) => {
      const error = String(e);
      toast(t`Online services: ${error}`, { severity: "warn" });
    },
  );
}

const STATE_HINTS: Record<NetworkState, string> = {
  get online() {
    return t`The outside services, each by its setting below`;
  },
  get mirrorsOnly() {
    return t`Only the mirrors and tile servers you or your organization set`;
  },
  get off() {
    return t`Nothing leaves this PC: maps and terrain from what is already on it`;
  },
};

/** Why a group's downloads can't happen now (null: they can, Ask first included: it asks). */
export function useDownloadsBlocked(group: ServiceGroup): string | null {
  const b = downloadsBlocked(group, useStore(networkStore), useStore(netOverviewStore));
  if (!b) return null;
  switch (b.why) {
    case "offline":
      return t`MCS is offline (the network button at the top).`;
    case "groupOff": {
      const service = b.label;
      return b.locked ? t`${service} is off by your organization's policy.` : t`${service} is off (above).`;
    }
    case "noMirror": {
      const service = b.label;
      return t`Mirrors only, and ${service} has no mirror (above).`;
    }
    case "noConnection":
      return t`No connection: the network seems down.`;
  }
}

/** Off / Mirrors only / Online. Vehicle links are never affected. */
export function NetworkStateChoice({ onChanged }: { onChanged?: () => void }) {
  const status = useStore(networkStore);
  // Its own radio group: the top bar's menu and SYSTEM > Online services can both be open.
  const name = useId();
  if (!status)
    return (
      <div className="muted small">
        <Trans>Network status not known yet.</Trans>
      </div>
    );
  const choose = (s: NetworkState) => {
    setNetworkState(s).then(
      () => {
        onChanged?.();
        void refreshNetOverview();
      },
      (e) => toast(String(e), { severity: "warn" }),
    );
  };
  return (
    <div className="net-state-choice" role="radiogroup" aria-label={t`Network`}>
      {(["online", "mirrorsOnly", "off"] as NetworkState[]).map((s) => (
        <label key={s} className="system-choice" title={status.locked ? t`Set by your organization's policy` : STATE_HINTS[s]}>
          <input
            type="radio"
            name={name}
            checked={status.state === s}
            disabled={status.locked}
            onChange={() => choose(s)}
            // The choice in force again: saves it again (one that couldn't be saved is in force anyway).
            onClick={() => status.state === s && choose(s)}
          />
          <span className="system-choice-text">
            <b>{STATE_LABELS[s]}</b>
            <span className="muted small">{STATE_HINTS[s]}</span>
          </span>
        </label>
      ))}
      {status.locked && (
        <div className="muted small">
          🔒 <Trans>Set by your organization's policy.</Trans>
        </div>
      )}
      <div className="muted small">
        <Trans>Vehicle links (serial, UDP, TCP, the GCS relay) are never affected.</Trans>
      </div>
    </div>
  );
}

/** Groups whose terms don't cover other programs: turning them on shows the notice first. */
const COMMERCIAL: ServiceGroup[] = ["google", "bing"];

const SETTING_LABELS: Record<GroupSetting, string> = {
  get on() {
    return t({ message: "On", context: "a service's downloads" });
  },
  get ask() {
    return t({ message: "Ask first", context: "a service's downloads" });
  },
  get off() {
    return t({ message: "Off", context: "a service's downloads" });
  },
};

/** A group's On / Ask first / Off, locked when the policy sets it. */
export function GroupSettingField({ group, label }: { group: ServiceGroup; label?: string }) {
  const overview = useStore(netOverviewStore);
  const row = overview?.groups.find((g) => g.group === group);
  const [notice, setNotice] = useState<GroupSetting | null>(null);
  if (!row) return <span className="muted small">…</span>;
  const { value, locked } = row.setting;
  const service = row.label;
  const save = (setting: GroupSetting) => {
    setNotice(null);
    userChoseNetwork()
      .then(() => api.netSetGroup(group, setting))
      .then(() => Promise.all([refreshNetOverview(), COMMERCIAL.includes(group) ? refreshTilePolicy() : null]))
      .catch((e) => toast(String(e), { severity: "warn" }));
  };
  const choose = (setting: GroupSetting) => (COMMERCIAL.includes(group) && value === "off" && setting !== "off" ? setNotice(setting) : save(setting));
  return (
    <span className="net-group-field">
      <label title={locked ? t`Set by your organization's policy` : t`Downloads from ${service}`}>
        {label && <>{label} </>}
        <select
          value={value}
          // Off stands out: a service turned off is easy to miss among the On ones.
          className={value === "off" ? "net-setting-off" : undefined}
          disabled={locked}
          onChange={(e) => choose(e.target.value as GroupSetting)}
          aria-label={t`${service}: downloads`}
        >
          {(["on", "ask", "off"] as GroupSetting[]).map((s) => (
            <option key={s} value={s}>
              {SETTING_LABELS[s]}
            </option>
          ))}
        </select>
        {locked && " 🔒"}
      </label>
      {notice && (
        <div className="system-notice" role="alertdialog" aria-label={row.label}>
          <p>
            <Trans>
              Google and Microsoft offer their map imagery to other programs only through their own paid, keyed APIs. MCS would download from the tile servers
              their own maps use, as Mission Planner does; their terms of service do not allow that.{" "}
              <b>You are responsible for complying with Google's and Microsoft's terms.</b> These downloads may also stop working at any time.
            </Trans>
          </p>
          <div className="system-notice-buttons">
            <button onClick={() => save(notice)}>
              <Trans>I understand, turn on</Trans>
            </button>
            <button onClick={() => setNotice(null)}>
              <Trans>Cancel</Trans>
            </button>
          </div>
        </div>
      )}
    </span>
  );
}
