// What the recovery page shows (main.tsx): why MCS's page stopped, the ways back, and the vehicle's
// basic flight data. RTL is the only vehicle command here.
import type { ReactNode } from "react";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../core/api";
import { formatPosition } from "../core/coords";
import { FIELD_BY_ID, fieldUnit, formatField } from "../core/fields";
import { useStore, useThrottledStore } from "../core/store";
import { linkStore, logMessage, messagesStore, selectedSysidStore, snapshotStore, vehicleStore } from "../core/telemetry";
import type { PageCrash, VehicleState } from "../core/types";
import { useUnits } from "../core/units";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { reasonText } from "../shell/pageCrashNote";
import { PanelErrorBoundary } from "../shell/PanelErrorBoundary";
import { AttitudeIndicator } from "./AttitudeIndicator";
import { forgetLayouts } from "./defaultLayouts";
import "./recovery.css";

const MESSAGES_SHOWN = 50;

export function RecoveryPage({ crash, openMcs }: { crash: PageCrash | null; openMcs: () => void }) {
  const why = crash?.reason ? reasonText(crash.reason) : null;
  const times = crash?.inARow ?? 0;
  return (
    <div className="recovery">
      <header className="recovery-head">
        <div>
          <h1>
            <Trans>MCS recovery page</Trans>
          </h1>
          <p>
            <Trans>The MCS window kept crashing, so this simple page opened instead. The vehicle link is still handled in the background.</Trans>
          </p>
          <p className="muted">
            {times > 0 && plural(times, { one: "Crashed # time in a row.", other: "Crashed # times in a row." })} {why && t`Last reason: ${why}.`}{" "}
            <Trans>
              Details are in the log: <span className="ltr">%LOCALAPPDATA%\MCS\mcs.log</span>
            </Trans>
          </p>
        </div>
        <div className="recovery-actions">
          <button className="big primary" onClick={openMcs}>
            <Trans>Reload MCS</Trans>
          </button>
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
        </div>
      </header>
      <PanelErrorBoundary name={t`Flight data`}>
        <FlightData />
      </PanelErrorBoundary>
    </div>
  );
}

function FlightData() {
  const v = useThrottledStore(vehicleStore, 100);
  const link = useStore(linkStore);
  const vehicles = useThrottledStore(snapshotStore, 500).vehicles;
  const messages = useThrottledStore(messagesStore, 250).slice(0, MESSAGES_SHOWN);
  const silent = v ? Math.round(v.msSinceHeartbeat / 1000) : 0;
  return (
    <main className="recovery-body">
      <div className="recovery-status">
        <span>{link.connected ? link.description : link.reconnecting ? <Trans>Link lost, reconnecting…</Trans> : <Trans>Not connected</Trans>}</span>
        {link.playback && (
          <b className="recovery-warn">
            <Trans>Playing a log: not a live vehicle</Trans>
          </b>
        )}
        {vehicles.length > 1 && (
          <label>
            <Trans>Vehicle</Trans>{" "}
            <select value={v?.sysid ?? ""} onChange={(e) => selectedSysidStore.set(Number(e.target.value))}>
              {vehicles.map((x) => (
                <option key={x.sysid} value={x.sysid}>
                  {`${x.sysid} ${x.firmware}`}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>
      {v && !v.connected && (
        <div className="recovery-stale" role="alert">
          <Trans>No data from the vehicle for {silent} s. These are the last values received.</Trans>
        </div>
      )}
      {v ? (
        <Vehicle v={v} several={vehicles.length > 1} playback={link.playback} />
      ) : (
        <div className="panel-empty">
          <Trans>No vehicle.</Trans>
        </div>
      )}
      <section className="recovery-messages">
        <h2>
          <Trans>Messages since this page opened</Trans>
        </h2>
        {messages.length === 0 && (
          <div className="muted">
            <Trans>No messages.</Trans>
          </div>
        )}
        {messages.map((m) => (
          <div key={m.id} className={`msg sev-${m.severity} src-${m.source}`}>
            <span className="msg-time">{new Date(m.time).toLocaleTimeString()}</span> <span className="msg-text">{m.text}</span>
          </div>
        ))}
      </section>
    </main>
  );
}

/** RTL as the Actions tab sends it, asking as set for it on SETTINGS > Confirmations. With several
 *  vehicles it names its own: this page starts on the first one, not the one MCS had selected. */
function RtlButton({ v, several, playback }: { v: VehicleState; several: boolean; playback: boolean }) {
  const sysid = v.sysid;
  const send = async () => {
    const what = "RTL";
    try {
      await api.rtl(sysid);
      logMessage(t`Sent: ${what}`, 6, sysid);
    } catch (e) {
      const error = String(e);
      logMessage(t`${what} failed: ${error}`, 3, sysid);
      toast(t`${what} failed: ${error}`);
    }
  };
  return (
    <ConfirmButton
      key={sysid} // another vehicle picked while it asks: ask again
      className="big recovery-rtl"
      confirmId="rtl"
      armed={v.armed}
      disabled={playback}
      label={several ? t`RTL vehicle ${sysid}` : "RTL"}
      confirmLabel={several ? t`Confirm RTL vehicle ${sysid}?` : t`Confirm RTL?`}
      onConfirm={() => void send()}
    />
  );
}

function Vehicle({ v, several, playback }: { v: VehicleState; several: boolean; playback: boolean }) {
  const units = useUnits();
  const field = (id: string) => {
    const f = FIELD_BY_ID.get(id)!;
    const text = formatField(f, v, units);
    const u = fieldUnit(f, units);
    return text === "--" || !u ? text : `${text}${u === "°" ? "" : " "}${u}`;
  };
  const rows: [id: string, label: string, value: string][] = [
    ["alt", t`Altitude above home`, field("altRel")],
    ["gs", t`Ground speed`, field("groundspeed")],
    ["as", t`Airspeed`, field("airspeed")],
    ["climb", t`Climb rate`, field("climb")],
    ["hdg", t`Heading`, field("heading")],
    ["home", t`Distance to home`, field("distHome")],
    ["battery", t`Battery`, `${field("batteryVoltage")} · ${field("batteryRemaining")}`],
    ["current", t({ message: "Current", context: "battery current" }), field("batteryCurrent")],
    ["gps", t`GPS`, field("gpsFix")],
    ["sats", t`Satellites`, field("gpsSats")],
    ["link", t`Link quality`, field("linkQuality")],
    ["pos", t`Position`, v.hasPosition ? formatPosition(v.lat, v.lon) : "--"],
  ];
  return (
    <div className={`recovery-vehicle${v.connected ? "" : " stale"}`}>
      <div className="recovery-attitude">
        <div className="recovery-mode">
          <b className={v.armed ? "recovery-armed" : ""}>{v.armed ? t`ARMED` : t`DISARMED`}</b>
          <b>{v.modeName}</b>
          <RtlButton v={v} several={several} playback={playback} />
        </div>
        <AttitudeIndicator roll={v.roll} pitch={v.pitch} />
      </div>
      <dl className="recovery-values">
        {rows.map(([id, label, value]) => (
          <Value key={id} label={label}>
            {value}
          </Value>
        ))}
      </dl>
    </div>
  );
}

function Value({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd dir="ltr">{children}</dd>
    </div>
  );
}
