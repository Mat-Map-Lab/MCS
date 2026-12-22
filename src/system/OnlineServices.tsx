// SYSTEM > Online services (RFC #148): the network state, every outside service MCS knows
// (grouped by who runs it, ArduPilot's terrain apart from its downloads) with each group's setting,
// each service's mirror, and what was sent or held back since MCS started; the proxy, a metered
// connection and the administrator's policy. Rust owns all of it (mcs-net). Also what decides what
// MCS downloads: Google / Bing (their groups, with the terms notice), the user's own tile servers
// (TileServersEditor, in their group) and ArduPilot's parameter dictionaries for offline use.
import { useEffect, useState } from "react";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../core/api";
import { networkStore } from "../core/network";
import { useStore } from "../core/store";
import type { ProxySource, ServiceRow } from "../core/types";
import { toast } from "../shell/toast";
import { GroupSettingField, NetworkStateChoice, netOverviewStore, refreshNetOverview } from "./netSettings";
import { ParamDocsSettings } from "./ParamDocsSettings";
import { TileServersEditor } from "./TileServersEditor";
import "./system.css";

/** "Proxy: <address> from …". */
function proxyFrom(source: ProxySource): string {
  switch (source) {
    case "none":
      return t`none (direct)`;
    case "policy":
      return t`your organization's policy`;
    case "environment":
      return t`the HTTPS_PROXY / HTTP_PROXY variables`;
    case "system":
      return t`Windows (Settings > Network & internet > Proxy)`;
  }
}

export function OnlineServices() {
  const overview = useStore(netOverviewStore);
  const status = useStore(networkStore) ?? overview?.status;
  useEffect(() => {
    void refreshNetOverview();
    const timer = window.setInterval(() => void refreshNetOverview(), 5000);
    return () => window.clearInterval(timer);
  }, []);
  const proxy = overview?.proxy;
  const from = overview ? proxyFrom(overview.proxySource) : "";
  const policy = status?.policy.join(", ") ?? "";
  const mirrorHosts = overview?.mirrorHosts.join(", ") ?? "";
  return (
    <div className="system-settings net-page">
      <h2>
        <Trans>Online services</Trans>
      </h2>
      <p className="muted">
        <Trans>
          What MCS may reach outside this PC: map tiles, weather radar, terrain, ArduPilot's parameter docs, simulators and firmware. Offline, maps and terrain
          come from what is already on this PC.
        </Trans>
      </p>
      <div className="system-choices">
        <NetworkStateChoice />
      </div>
      <div className="net-facts">
        {status?.noConnection && (
          <div className="warn">
            ⚠ <Trans>No connection: requests are failing (the network seems down).</Trans>
          </div>
        )}
        {status?.metered && (
          <div>
            <Trans>Metered connection: large downloads (simulators, firmware, radar loops) ask first.</Trans>
          </div>
        )}
        {overview && (
          <div>
            {proxy ? (
              <Trans>
                Proxy: <code>{proxy}</code> from {from}
              </Trans>
            ) : (
              <Trans>Proxy: none</Trans>
            )}
          </div>
        )}
        {status && status.policy.length > 0 && (
          <div>
            <Trans>Policy: {policy}</Trans>
          </div>
        )}
        {overview && overview.mirrorHosts.length > 0 && (
          <div>
            <Trans>Mirror hosts allowed: {mirrorHosts}</Trans>
          </div>
        )}
      </div>

      <section className="system-section">
        <div className="system-head">
          <h3>
            <Trans>Services</Trans>
          </h3>
        </div>
        <p className="muted small">
          <Trans>
            <b>Ask first</b> asks the first time a service is needed (allow it, or just until MCS closes). A <b>mirror</b> is your own copy of a service: its
            requests go there instead, with the same paths, Online and in Mirrors only. Counts are since MCS started.
          </Trans>
        </p>
        {!overview ? (
          <div className="muted small">
            <Trans>Loading…</Trans>
          </div>
        ) : (
          <div className="net-groups">
            {overview.groups.map((g) => (
              <GroupCard key={g.group} group={g.group} label={g.label} services={g.services} />
            ))}
          </div>
        )}
      </section>
      <ParamDocsSettings />
    </div>
  );
}

/** Google's and Bing's terms don't cover other programs: what their setting means. */
const commercialNote = () =>
  t`Not offered to other programs: their cached tiles (from Mission Planner or MPDataFetcher) always show, and they are in the map menus only when the cache has them or downloading is on. Turning it on asks you to accept their terms.`;

function GroupCard({ group, label, services }: { group: Parameters<typeof GroupSettingField>[0]["group"]; label: string; services: ServiceRow[] }) {
  return (
    <section className="net-group" aria-label={label}>
      <div className="net-group-head">
        <b>{label}</b>
        <GroupSettingField group={group} />
      </div>
      {(group === "google" || group === "bing") && <p className="muted small net-group-note">{commercialNote()}</p>}
      {services.map((s) => (
        <ServiceLine key={s.service} row={s} />
      ))}
      {group === "userServers" && <TileServersEditor />}
    </section>
  );
}

function ServiceLine({ row: s }: { row: ServiceRow }) {
  const [mirrorOpen, setMirrorOpen] = useState(false);
  const showMirror = s.hosts.length > 0 && (mirrorOpen || !!s.mirror);
  return (
    <div className="net-service">
      <div className="net-service-main">
        <span className="net-service-name">
          {s.label}
          {s.revealsLocation && (
            <span className="net-tag" title={t`Its requests show the provider where the map or vehicle is`}>
              <Trans context="tag: the service learns the location">location</Trans>
            </span>
          )}
          {s.largeDownload && (
            <span className="net-tag" title={t`Asks first on a metered connection`}>
              <Trans context="tag: large downloads">large</Trans>
            </span>
          )}
        </span>
        {s.hosts.length > 0 && <span className="muted small system-path-text net-hosts">{s.hosts.join(", ")}</span>}
      </div>
      <span className="muted small net-counts" title={t`Sent · failed · held back by MCS`}>
        {plural(s.stats.requests, { other: "# sent" })}
        {s.stats.failed > 0 && ` · ${plural(s.stats.failed, { other: "# failed" })}`}
        {s.stats.refused > 0 && ` · ${plural(s.stats.refused, { other: "# held back" })}`}
      </span>
      {s.hosts.length > 0 && !showMirror && (
        <button className="net-mirror-open" onClick={() => setMirrorOpen(true)} title={t`Send this service's requests to your own copy of it`}>
          <Trans>Mirror…</Trans>
        </button>
      )}
      {showMirror && (
        <div className="net-mirror-row">
          <MirrorField row={s} />
        </div>
      )}
    </div>
  );
}

/** A service's mirror: its base address, or its own address when empty. */
function MirrorField({ row }: { row: ServiceRow }) {
  const saved = row.mirror?.value ?? "";
  const [draft, setDraft] = useState(saved);
  useEffect(() => setDraft(saved), [saved]);
  if (row.mirror?.locked) {
    return (
      <span className="muted small" title={t`Set by your organization's policy`}>
        🔒 <code>{saved}</code>
      </span>
    );
  }
  const save = () =>
    api
      .netSetMirror(row.service, draft.trim() || null)
      .then(() => refreshNetOverview())
      .catch((e) => toast(String(e), { severity: "warn" }));
  const service = row.label;
  return (
    <span className="net-mirror">
      <input
        type="text"
        className="system-path-text"
        placeholder={t`Mirror (optional): https://…`}
        aria-label={t`${service}: mirror`}
        spellCheck={false}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && save()}
      />
      <button disabled={draft.trim() === saved} onClick={save}>
        <Trans>Save</Trans>
      </button>
    </span>
  );
}
