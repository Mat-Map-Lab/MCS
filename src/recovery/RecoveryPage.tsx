// What the recovery page shows (main.tsx): FLIGHT's default layout, much simpler and fixed (HUD top
// left, Quick below it, the map's place on the right), with why MCS's page stopped and the ways back.
import type { ReactNode } from "react";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useStore, useThrottledStore } from "../core/store";
import { linkStore, messagesStore, selectedSysidStore, snapshotStore, vehicleStore } from "../core/telemetry";
import type { PageCrash, VehicleState } from "../core/types";
import { useUnits } from "../core/units";
import { ConfirmButton } from "../shell/ConfirmButton";
import { reasonText } from "../shell/pageCrashNote";
import { PanelErrorBoundary } from "../shell/PanelErrorBoundary";
import { DisarmButton, RtlButton } from "./commands";
import { forgetLayouts } from "./defaultLayouts";
import { Hud } from "./Hud";
import { PositionPlot } from "./PositionPlot";
import { type Show, showFor } from "./show";
import "./recovery.css";

const MESSAGES_SHOWN = 50;

export function RecoveryPage({ crash, openMcs }: { crash: PageCrash | null; openMcs: () => void }) {
  const v = useThrottledStore(vehicleStore, 100);
  const several = useThrottledStore(snapshotStore, 500).vehicles.length > 1;
  const { playback } = useStore(linkStore);
  const show = showFor(v, useUnits());
  return (
    <div className="recovery">
      <TopBar openMcs={openMcs} />
      <Notes crash={crash} v={v} playback={playback} />
      <main className={`recovery-body${v && !v.connected ? " stale" : ""}`}>
        <div className="recovery-side">
          <Panel title={t`HUD`} className="recovery-hud-panel">
            <Hud v={v} show={show} />
          </Panel>
          {v && (
            <div className="recovery-commands">
              <RtlButton v={v} several={several} playback={playback} />
              <DisarmButton v={v} several={several} playback={playback} />
            </div>
          )}
          <Panel title={t`Quick`} className="recovery-quick-panel">
            <Quick show={show} />
          </Panel>
        </div>
        <div className="recovery-main">
          <Panel title={t`Position`} className="recovery-plot-panel">
            <PositionPlot key={v?.sysid} v={v} />
          </Panel>
          <Panel title={t`Messages since this page opened`} className="recovery-messages-panel">
            <Messages />
          </Panel>
        </div>
      </main>
    </div>
  );
}

/** A titled box like a dock panel's. One that fails leaves the others, and the buttons, working. */
function Panel({ title, className, children }: { title: string; className: string; children: ReactNode }) {
  return (
    <section className={`recovery-panel ${className}`}>
      <h2>{title}</h2>
      <div className="recovery-panel-body">
        <PanelErrorBoundary name={title}>{children}</PanelErrorBoundary>
      </div>
    </section>
  );
}

function TopBar({ openMcs }: { openMcs: () => void }) {
  const link = useStore(linkStore);
  const vehicles = useThrottledStore(snapshotStore, 500).vehicles;
  const selected = useStore(selectedSysidStore);
  return (
    <header className="recovery-top">
      <h1>
        <Trans>MCS recovery page</Trans>
      </h1>
      <span className="recovery-link">
        <i className={link.connected ? "on" : ""} />
        {link.connected ? link.description : link.reconnecting ? <Trans>Link lost, reconnecting…</Trans> : <Trans>Not connected</Trans>}
      </span>
      {vehicles.length > 1 && (
        <select aria-label={t`Vehicle`} value={selected ?? ""} onChange={(e) => selectedSysidStore.set(Number(e.target.value))}>
          {vehicles.map((x) => (
            <option key={x.sysid} value={x.sysid}>
              {`${x.sysid} ${x.firmware}`}
            </option>
          ))}
        </select>
      )}
      {/* Works with the layout locked too: the lock guards against slips, and this may be the only way back. */}
      <ConfirmButton
        className="big"
        confirmId="recoveryDefaultLayouts"
        label={t`Reload with default layouts`}
        confirmLabel={t`Click again: resets the layouts`}
        title={t`Puts the built-in screens' panels back in their default places and every map in 2D. Screens you made and all other settings are kept.`}
        onConfirm={() => {
          forgetLayouts();
          openMcs();
        }}
      />
      <button className="big primary" onClick={openMcs}>
        <Trans>Reload MCS</Trans>
      </button>
    </header>
  );
}

/** Under the top bar: why this page is here, and what to know about the values. */
function Notes({ crash, v, playback }: { crash: PageCrash | null; v: VehicleState | null; playback: boolean }) {
  const why = crash?.reason ? reasonText(crash.reason) : null;
  const times = crash?.inARow ?? 0;
  const silent = v ? Math.round(v.msSinceHeartbeat / 1000) : 0;
  return (
    <>
      <div className="recovery-note">
        <Trans>The MCS window kept crashing, so this simple page opened instead. The vehicle link is still handled in the background.</Trans>{" "}
        <span className="muted">
          {times > 0 && plural(times, { one: "Crashed # time in a row.", other: "Crashed # times in a row." })} {why && t`Last reason: ${why}.`}{" "}
          <Trans>
            Details are in the log: <span className="ltr">%LOCALAPPDATA%\MCS\mcs.log</span>
          </Trans>
        </span>
      </div>
      {playback && (
        <div className="recovery-alert warn">
          <Trans>Playing a log: not a live vehicle</Trans>
        </div>
      )}
      {!v && (
        <div className="recovery-alert warn">
          <Trans>No vehicle.</Trans>
        </div>
      )}
      {v && !v.connected && (
        <div className="recovery-alert" role="alert">
          <Trans>No data from the vehicle for {silent} s. These are the last values received.</Trans>
        </div>
      )}
    </>
  );
}

/** FLIGHT's default Quick readouts, in its colors. */
function Quick({ show }: { show: Show }) {
  const cells: [id: string, label: string, color: string][] = [
    ["altRel", t`Altitude above home`, "#e8e05a"],
    ["groundspeed", t`Ground speed`, "#6fd3ff"],
    ["wpDist", t`Distance to waypoint`, "#ff9a5a"],
    ["heading", t`Heading`, "#9cff6f"],
    ["climb", t`Climb rate`, "#ff7ad9"],
    ["distHome", t`Distance to home`, "#c9a6ff"],
  ];
  return (
    <dl className="recovery-quick">
      {cells.map(([id, label, color]) => (
        <div key={id}>
          <dt>{label}</dt>
          <dd dir="ltr" style={{ color }}>
            {show(id)}
          </dd>
        </div>
      ))}
    </dl>
  );
}

function Messages() {
  const messages = useThrottledStore(messagesStore, 250).slice(0, MESSAGES_SHOWN);
  if (!messages.length)
    return (
      <div className="panel-empty">
        <Trans>No messages.</Trans>
      </div>
    );
  return (
    <div className="recovery-messages">
      {messages.map((m) => (
        <div key={m.id} className={`msg sev-${m.severity} src-${m.source}`}>
          <span className="msg-time">{new Date(m.time).toLocaleTimeString()}</span> <span className="msg-text">{m.text}</span>
        </div>
      ))}
    </div>
  );
}
