// SETTINGS > RTK / GPS Inject: RTK corrections for the vehicle's GPS (core/rtk.ts; Rust reads the
// source, mcs_rtk, and the Hub sends GPS_RTCM_DATA). As Mission Planner's RTK / GPS Inject does it
// (ardupilot.org, "RTK GPS Correction (Fixed Baseline)"): a base GPS on a serial port surveyed in
// to an accuracy and a time, its position saved and used again later; or an NTRIP caster's
// stream; or TCP / UDP. Sending to the vehicle can be turned off while the stream is still shown.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useEffect, useRef, useState } from "react";
import { api } from "../core/api";
import { formatPosition, useCoordFormat } from "../core/coords";
import { distanceM } from "../core/fields";
import {
  KIND_LABEL,
  RTK_BAUD_RATES,
  RTK_DEFAULT,
  RTK_KEY,
  RTK_POSITIONS_KEY,
  type RtkKind,
  type RtkSettings,
  type SavedBase,
  parseNtripUrl,
  toConnect,
  withDefaults,
} from "../core/rtk";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { BasePosition, Constellation, Mountpoint, PortInfo, RtkStatus } from "../core/types";
import { formatQ, unit, useUnits } from "../core/units";
import { ConfirmButton } from "../shell/ConfirmButton";
import { UnitInput } from "../shell/UnitInput";
import { toast } from "../shell/toast";
import { NumberField, TextField } from "./GcsRelay";
import { BasePlot } from "./BasePlot";
import { GpsPlot } from "./GpsPlot";
import "./system.css";

/** How often the page asks Rust about the connection. */
const POLL_MS = 1000;

const SYSTEM_LABEL: Record<Constellation, string> = { gps: "GPS", glonass: "GLONASS", galileo: "Galileo", beidou: "BeiDou" };
const ALL_SYSTEMS: Constellation[] = ["gps", "glonass", "galileo", "beidou"];

export function RtkInject() {
  const [saved, setSaved] = useSetting<RtkSettings>(RTK_KEY, RTK_DEFAULT);
  const settings = withDefaults(saved);
  const [positions, setPositions] = useSetting<SavedBase[]>(RTK_POSITIONS_KEY, []);
  const [status, setStatus] = useState<RtkStatus | null>(null);
  const [ports, setPorts] = useState<PortInfo[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    let pending = false;
    const tick = () => {
      if (pending) return;
      pending = true;
      api
        .rtkStatus()
        .then((s) => live && setStatus(s))
        .catch(() => {})
        .finally(() => (pending = false));
    };
    tick();
    const timer = setInterval(tick, POLL_MS);
    api
      .listPorts()
      .then((p) => live && setPorts(p))
      .catch(() => {});
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, []);

  const connected = !!status && status.state !== "off";
  const update = (patch: Partial<RtkSettings>) => setSaved({ ...settings, ...patch });

  /** `failed` is the toast for an error (one message per sentence, so each caller writes its own). */
  const run = (failed: (error: string) => string, p: Promise<RtkStatus>, doc?: Document) => {
    setBusy(true);
    p.then(setStatus)
      .catch((e) => toast(failed(String(e)), { doc }))
      .finally(() => setBusy(false));
  };
  const connect = (doc: Document) => run((error) => t`Couldn't connect: ${error}`, api.rtkConnect(toConnect(settings), settings.inject), doc);
  const disconnect = (doc: Document) => run((error) => t`Couldn't disconnect: ${error}`, api.rtkDisconnect(), doc);
  const setInject = (on: boolean) => {
    update({ inject: on });
    if (connected)
      api
        .rtkSetInject(on)
        .then(setStatus)
        .catch(() => {});
  };

  return (
    <div className="system-settings rtk-page">
      <h2>
        <Trans>RTK / GPS Inject</Trans>
      </h2>
      <p className="muted">
        <Trans>
          Corrections for an RTK GPS on the vehicle, sent over the vehicle link (GPS_RTCM_DATA). They come from a base GPS plugged into this PC, from an NTRIP
          caster on the internet, or from another program over TCP or UDP. The vehicle needs a 3D fix first; then it goes to RTK Float and RTK Fixed.
        </Trans>
      </p>

      <section className="relay-endpoint">
        <div className="relay-row">
          <span className="relay-label">
            <Trans context="where RTK corrections come from">Source</Trans>
          </span>
          <span className="relay-access" role="group" aria-label={t({ message: "Source", context: "where RTK corrections come from" })}>
            {(Object.keys(KIND_LABEL) as RtkKind[]).map((k) => (
              <button
                key={k}
                className={settings.kind === k ? "active" : ""}
                aria-pressed={settings.kind === k}
                disabled={connected || busy}
                title={connected ? t`Disconnect to change the source` : undefined}
                onClick={() => update({ kind: k })}
              >
                {KIND_LABEL[k]}
              </button>
            ))}
          </span>
        </div>
        <SourceFields settings={settings} ports={ports} disabled={connected || busy} update={update} />
        <div className="relay-row">
          <button
            className={connected ? "" : "primary"}
            disabled={busy}
            onClick={(e) => (connected ? disconnect(e.currentTarget.ownerDocument) : connect(e.currentTarget.ownerDocument))}
          >
            <span className="size-stack">
              <span className={connected ? "size-hidden" : ""} aria-hidden={connected}>
                <Trans context="button: connect to the RTK source">Connect</Trans>
              </span>
              <span className={connected ? "" : "size-hidden"} aria-hidden={!connected}>
                <Trans context="button: disconnect from the RTK source">Disconnect</Trans>
              </span>
            </span>
          </button>
          <label className="relay-check">
            <input type="checkbox" checked={settings.inject} disabled={busy} onChange={(e) => setInject(e.target.checked)} />
            <Trans>Send corrections to the vehicle</Trans>
          </label>
          <StateText status={status} />
        </div>
      </section>

      {status && connected && <Stream status={status} />}

      <GpsPlot />

      {settings.kind === "serial" && (
        <SurveyIn
          settings={settings}
          status={status}
          update={update}
          onRun={run}
          onSave={(name, p) => setPositions([...positions, { ...p, name, id: newId(positions) }])}
        />
      )}
      {settings.kind === "serial" && (
        <SavedPositions
          positions={positions}
          canUse={!!status?.canConfigure}
          inUse={status?.base ?? null}
          onUse={(p, doc) => run((error) => t`Couldn't set the base: ${error}`, api.rtkUsePosition(p), doc)}
          onRemove={(id) => setPositions(positions.filter((p) => p.id !== id))}
        />
      )}
    </div>
  );
}

/** "COM5 (not present)": a saved port that isn't plugged in. */
function notPresent(port: string): string {
  return t`${port} (not present)`;
}

function newId(existing: SavedBase[]): string {
  let n = existing.length + 1;
  while (existing.some((p) => p.id === `base${n}`)) n++;
  return `base${n}`;
}

function StateText({ status }: { status: RtkStatus | null }) {
  if (!status || status.state === "off")
    return (
      <span className="relay-state muted">
        <Trans>Not connected</Trans>
      </span>
    );
  const source = status.source;
  if (status.state === "connecting")
    return (
      <span className="relay-state muted">
        <Trans>Connecting to {source}…</Trans>
      </span>
    );
  if (status.state === "retrying") {
    const error = status.error;
    return <span className="relay-state bad">{error ? t`${error}: trying again…` : t`Lost: trying again…`}</span>;
  }
  return (
    <span className="relay-state good">
      <Trans>Connected to {source}</Trans>
    </span>
  );
}

function SourceFields(props: { settings: RtkSettings; ports: PortInfo[]; disabled: boolean; update: (p: Partial<RtkSettings>) => void }) {
  const { settings: s, disabled, update } = props;
  if (s.kind === "serial") {
    const set = (p: Partial<RtkSettings["serial"]>) => update({ serial: { ...s.serial, ...p } });
    return (
      <>
        <div className="relay-row">
          <span className="relay-label">
            <Trans context="serial port">Port</Trans>
          </span>
          <select aria-label={t`Serial port`} value={s.serial.port} disabled={disabled} onChange={(e) => set({ port: e.target.value })}>
            <option value="">{t`Pick a port…`}</option>
            {s.serial.port && !props.ports.some((p) => p.name === s.serial.port) && <option value={s.serial.port}>{notPresent(s.serial.port)}</option>}
            {props.ports.map((p) => (
              <option key={p.name} value={p.name}>
                {p.name} {p.description && `(${p.description})`}
              </option>
            ))}
          </select>
          <span className="relay-label">
            <Trans>Baud</Trans>
          </span>
          <select aria-label={t`Baud rate`} value={s.serial.baud} disabled={disabled} onChange={(e) => set({ baud: Number(e.target.value) })}>
            {RTK_BAUD_RATES.map((b) => (
              <option key={b} value={b}>
                {b}
              </option>
            ))}
          </select>
        </div>
        <label className="system-choice">
          <input type="checkbox" checked={s.ubloxSetup} disabled={disabled} onChange={(e) => update({ ubloxSetup: e.target.checked })} />
          <span className="system-choice-text">
            <span>
              <Trans>Set up a u-blox base (M8P, F9P) when it connects</Trans>
            </span>
            <span className="muted small">
              <Trans>
                It is told to send RTCM 3 corrections (base position, GPS, GLONASS, Galileo and BeiDou MSM4) and its survey-in progress, and a survey-in starts.
                Off: the base sends what it was set up to send.
              </Trans>
            </span>
          </span>
        </label>
      </>
    );
  }
  if (s.kind === "ntrip") return <NtripFields settings={s} disabled={disabled} update={update} />;
  if (s.kind === "tcp") {
    const set = (p: Partial<RtkSettings["tcp"]>) => update({ tcp: { ...s.tcp, ...p } });
    return (
      <div className="relay-row">
        <span className="relay-label">
          <Trans context="network address">Address</Trans>
        </span>
        <TextField
          value={s.tcp.host}
          placeholder="192.168.1.30"
          className="relay-host"
          label={t({ message: "Address", context: "network address" })}
          disabled={disabled}
          onCommit={(host) => set({ host: host.trim() })}
        />
        <span className="relay-label">
          <Trans context="network port">Port</Trans>
        </span>
        <NumberField value={s.tcp.port} label={t({ message: "Port", context: "network port" })} disabled={disabled} onCommit={(port) => set({ port })} />
        <span className="muted small">
          <Trans>A TCP server that streams RTCM 3 (a base on the network, another program).</Trans>
        </span>
      </div>
    );
  }
  const set = (p: Partial<RtkSettings["udp"]>) => update({ udp: { ...s.udp, ...p } });
  return (
    <div className="relay-row">
      <span className="relay-label">
        <Trans context="network port">Port</Trans>
      </span>
      <NumberField value={s.udp.port} label={t({ message: "Port", context: "network port" })} disabled={disabled} onCommit={(port) => set({ port })} />
      <label className="relay-check">
        <input type="checkbox" checked={s.udp.localOnly} disabled={disabled} onChange={(e) => set({ localOnly: e.target.checked })} />
        <Trans>This PC only (127.0.0.1)</Trans>
      </label>
      <span className="muted small">
        <Trans>RTCM 3 sent to this port.</Trans>
      </span>
    </div>
  );
}

function NtripFields(props: { settings: RtkSettings; disabled: boolean; update: (p: Partial<RtkSettings>) => void }) {
  const { settings: s, disabled, update } = props;
  const n = s.ntrip;
  const set = (p: Partial<RtkSettings["ntrip"]>) => update({ ntrip: { ...n, ...p } });
  const setCaster = (p: Partial<RtkSettings["ntrip"]["caster"]>) => set({ caster: { ...n.caster, ...p } });
  const [list, setList] = useState<Mountpoint[] | null>(null);
  const [loading, setLoading] = useState(false);
  /** Counts caster changes and requests: an answer for an earlier one is dropped. */
  const asked = useRef(0);
  const { host, port, username, password } = n.caster;
  useEffect(() => {
    asked.current++;
    setList(null);
    setLoading(false);
  }, [host, port, username, password]);
  const vehicle = useStore(vehicleStore);
  const here = vehicle?.hasPosition ? { lat: vehicle.lat, lon: vehicle.lon } : null;

  const getList = (doc: Document) => {
    const request = ++asked.current;
    setLoading(true);
    api
      .ntripMountpoints({ ...n.caster, host: n.caster.host.trim() })
      .then((m) => {
        if (request !== asked.current) return;
        setList(m);
        if (m.length === 0) toast(t`The caster listed no streams`, { severity: "warn", doc });
      })
      .catch((e) => {
        if (request !== asked.current) return;
        const error = String(e);
        toast(t`Couldn't get the mountpoints: ${error}`, { doc });
      })
      .finally(() => request === asked.current && setLoading(false));
  };

  return (
    <>
      <div className="relay-row">
        <span className="relay-label">
          <Trans comment="label: a box to paste a whole caster address into">Paste</Trans>
        </span>
        <TextField
          value=""
          placeholder={t({
            message: "http://user:password@caster:2101/MOUNT (fills in the fields)",
            comment: "an example address: the words user, password, caster and MOUNT and the note may be translated, keep the rest",
          })}
          className="relay-ips"
          label={t`Caster address to paste`}
          disabled={disabled}
          onCommit={(text) => {
            const parsed = parseNtripUrl(text);
            if (!parsed) return false;
            set({ caster: parsed.caster, mountpoint: parsed.mountpoint || n.mountpoint });
            return false; // the box empties again
          }}
        />
      </div>
      <div className="relay-row">
        <span className="relay-label">
          <Trans comment="an NTRIP caster: the server that sends the corrections">Caster</Trans>
        </span>
        <TextField
          value={n.caster.host}
          placeholder="caster.example.com"
          className="relay-host"
          label={t({ message: "Caster", comment: "an NTRIP caster: the server that sends the corrections" })}
          disabled={disabled}
          onCommit={(host) => setCaster({ host: host.trim() })}
        />
        <span className="relay-label">
          <Trans context="network port">Port</Trans>
        </span>
        <NumberField value={n.caster.port} label={t`Caster port`} disabled={disabled} onCommit={(port) => setCaster({ port })} />
      </div>
      <div className="relay-row">
        <span className="relay-label">
          <Trans context="label: user name">User</Trans>
        </span>
        <TextField
          value={n.caster.username}
          placeholder={t({ message: "(none)", context: "no user name" })}
          className="relay-host"
          label={t`Username`}
          disabled={disabled}
          onCommit={(username) => setCaster({ username })}
        />
        <span className="relay-label">
          <Trans>Password</Trans>
        </span>
        <TextField
          value={n.caster.password}
          type="password"
          className="relay-host"
          label={t`Password`}
          disabled={disabled}
          onCommit={(password) => setCaster({ password })}
        />
      </div>
      <div className="relay-row">
        <span className="relay-label">
          <Trans comment="short for mountpoint: the caster's name for one stream">Mount</Trans>
        </span>
        <TextField
          value={n.mountpoint}
          placeholder={t({ message: "MOUNTPOINT", comment: "an example mountpoint name" })}
          className="relay-host"
          label={t({ message: "Mountpoint", comment: "the caster's name for one stream" })}
          disabled={disabled}
          onCommit={(mountpoint) => set({ mountpoint: mountpoint.trim() })}
        />
        <button
          disabled={loading || !n.caster.host.trim()}
          onClick={(e) => getList(e.currentTarget.ownerDocument)}
          title={t`Ask the caster for its source table`}
        >
          <span className="size-stack">
            <span className={loading ? "size-hidden" : ""}>
              <Trans>List mountpoints</Trans>
            </span>
            <span className={loading ? "" : "size-hidden"} aria-hidden={!loading}>
              <Trans context="waiting for the caster's answer">Asking…</Trans>
            </span>
          </span>
        </button>
      </div>
      {list && list.length > 0 && (
        <MountpointTable
          list={list}
          here={here}
          current={n.mountpoint}
          disabled={disabled}
          onPick={(m) => {
            set({ mountpoint: m.name, sendPosition: m.needsPosition || n.sendPosition });
            setList(null);
          }}
        />
      )}
      <label className="system-choice">
        <input type="checkbox" checked={n.sendPosition} disabled={disabled} onChange={(e) => set({ sendPosition: e.target.checked })} />
        <span className="system-choice-text">
          <span>
            <Trans>Send the vehicle's position to the caster</Trans>
          </span>
          <span className="muted small">
            <Trans>
              Needed by network streams (a virtual reference station, the nearest base): they send nothing without it. The caster then knows where the vehicle
              is. Sent every 10 s.
            </Trans>
          </span>
        </span>
      </label>
    </>
  );
}

function MountpointTable(props: {
  list: Mountpoint[];
  here: { lat: number; lon: number } | null;
  current: string;
  disabled: boolean;
  onPick: (m: Mountpoint) => void;
}) {
  const units = useUnits();
  const km = (m: Mountpoint) => (props.here && (m.lat || m.lon) ? distanceM(props.here.lat, props.here.lon, m.lat, m.lon) : null);
  const rows = [...props.list].sort((a, b) => (km(a) ?? Infinity) - (km(b) ?? Infinity) || a.name.localeCompare(b.name));
  return (
    <div className="rtk-table-wrap">
      <table className="relay-clients rtk-mounts">
        <thead>
          <tr>
            <th>{t({ message: "Mountpoint", comment: "the caster's name for one stream" })}</th>
            <th>
              <Trans comment="table column: the place a stream comes from">Where</Trans>
            </th>
            <th>
              <Trans context="table column: the stream's data format">Format</Trans>
            </th>
            <th>
              <Trans comment="table column: satellite systems (GPS, GLONASS…)">Systems</Trans>
            </th>
            <th>{props.here ? t({ message: "Distance", context: "table column: from the vehicle" }) : t`Country`}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((m) => {
            const d = km(m);
            return (
              <tr key={m.name} className={m.name === props.current ? "active" : ""}>
                <td>
                  {m.name}
                  {m.needsPosition && (
                    <span className="muted small" title={t`Needs the vehicle's position (a network stream)`}>
                      {" "}
                      <Trans comment="after a mountpoint's name: a network stream">(network)</Trans>
                    </span>
                  )}
                </td>
                <td>{m.identifier}</td>
                <td title={m.formatDetails}>{m.format}</td>
                <td>{m.navSystem}</td>
                <td>{props.here ? (d === null ? "–" : formatQ("dist", d, 0, units)) : m.country}</td>
                <td>
                  <button disabled={props.disabled} onClick={() => props.onPick(m)}>
                    <Trans context="button: use this mountpoint">Use</Trans>
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

function Stream({ status: s }: { status: RtkStatus }) {
  const naks = s.naks;
  return (
    <section className="rtk-stream" aria-label={t`Corrections received`}>
      <h3>
        <Trans context="heading: corrections received">Received</Trans>
      </h3>
      <div className="rtk-systems" aria-label={t`Satellite systems`}>
        {ALL_SYSTEMS.map((c) => (
          <span key={c} className={`rtk-system ${s.constellations.includes(c) ? "on" : ""}`}>
            {SYSTEM_LABEL[c]}
          </span>
        ))}
      </div>
      <div className="system-status">
        <span>{received(s).join(" · ")}</span>
        <span className={s.inject ? "good" : "muted"}>
          {s.inject ? sent(s).join(" · ") : t`Not sent to the vehicle (Send corrections to the vehicle is off)`}
        </span>
        {s.inject && s.sendError && <span className="warn">{s.sendError}</span>}
        {s.waitingForPosition && (
          <span className="warn">
            <Trans>The caster waits for the vehicle's position: none yet (connect the vehicle; it needs a GPS fix).</Trans>
          </span>
        )}
        {s.naks > 0 && (
          <span className="warn">
            {plural(naks, {
              one: "The base refused # setting: it may not have some messages (an M8P has no Galileo).",
              other: "The base refused # settings: it may not have some messages (an M8P has no Galileo).",
            })}
          </span>
        )}
      </div>
      {s.messages.length > 0 && (
        <table className="relay-clients rtk-messages">
          <thead>
            <tr>
              <th>
                <Trans context="table column: RTCM message number">Message</Trans>
              </th>
              <th>
                <Trans comment="table column: what the message holds">What</Trans>
              </th>
              <th>
                <Trans context="table column: how many received">Count</Trans>
              </th>
              <th>
                <Trans context="table column: when last received">Last</Trans>
              </th>
            </tr>
          </thead>
          <tbody>
            {s.messages.map((m) => (
              <tr key={m.number}>
                <td>{m.number}</td>
                <td>{m.name}</td>
                <td>{m.count}</td>
                <td>{msAgo(m.msAgo)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}

/** How long ago, short: "now" within a second and a half. */
function msAgo(ms: number): string {
  if (ms < 1500) return t({ message: "now", context: "how long ago: just now" });
  const s = Math.round(ms / 1000);
  return t`${s} s ago`;
}

/** The stream's line: rate, messages, the last one, damaged ones. */
function received(s: RtkStatus): string[] {
  const rate = (s.bytesPerS / 1000).toFixed(2);
  const messages = s.frames;
  const parts = [t`${rate} kB/s`, plural(messages, { one: "# message", other: "# messages" })];
  if (s.lastFrameMsAgo !== null) {
    const ago = msAgo(s.lastFrameMsAgo);
    parts.push(t`last: ${ago}`);
  }
  const damaged = s.badFrames;
  if (damaged > 0) parts.push(plural(damaged, { one: "# damaged", other: "# damaged" }));
  return parts;
}

/** What went to the vehicle: sent, not sent, too long. */
function sent(s: RtkStatus): string[] {
  const { sent, notSent, tooLong } = s;
  const parts = [plural(sent, { one: "# sent to the vehicle", other: "# sent to the vehicle" })];
  if (notSent > 0) parts.push(plural(notSent, { one: "# not sent", other: "# not sent" }));
  if (tooLong > 0) parts.push(plural(tooLong, { one: "# too long", other: "# too long" }));
  return parts;
}

function PositionText({ p }: { p: BasePosition }) {
  const units = useUnits();
  const format = useCoordFormat();
  const position = formatPosition(p.lat, p.lon, 7, format);
  const height = formatQ("alt", p.heightM, 3, units);
  const accuracy = formatQ("short", p.accuracyM, 2, units);
  return (
    <span>{t({ message: `${position} · ${height} (ellipsoid) · ±${accuracy}`, comment: "a base position: where, height above the ellipsoid, accuracy" })}</span>
  );
}

function SurveyIn(props: {
  settings: RtkSettings;
  status: RtkStatus | null;
  update: (p: Partial<RtkSettings>) => void;
  onRun: (failed: (error: string) => string, p: Promise<RtkStatus>, doc?: Document) => void;
  onSave: (name: string, p: BasePosition) => void;
}) {
  const s = props.settings.surveyIn;
  const sv = props.status?.surveyIn ?? null;
  const base = props.status?.base ?? null;
  const [name, setName] = useState("");
  const observations = sv?.observations ?? 0;
  /** For the toast's window (the page may be in a pop-out). */
  const section = useRef<HTMLElement>(null);
  const set = (p: Partial<RtkSettings["surveyIn"]>) => props.update({ surveyIn: { ...s, ...p } });
  const accuracyUnit = unit("short", useUnits()).label;
  return (
    <section className="rtk-stream" aria-label={t`Survey-in`} ref={section}>
      <h3>
        <Trans>Survey-in</Trans>
      </h3>
      <p className="muted small">
        <Trans>
          The base averages its position until it is within the accuracy and has run the time; then corrections start. u-blox recommends 5 m or less; 2 m and 60
          s are usual. Once both are met the base stops averaging and keeps that position: for a better one, lower the accuracy or lengthen the time and
          restart. Save the position to use it again at this spot without waiting.
        </Trans>
      </p>
      <div className="relay-row">
        <span className="relay-label">
          {t({ message: `Accuracy (${accuracyUnit})`, context: "survey-in: the position's accuracy, with its unit (m, ft)" })}
        </span>
        <UnitInput q="short" value={s.accuracyM} decimals={2} onChange={(v) => v !== null && v > 0 && set({ accuracyM: v })} style={{ width: 70 }} />
        <span className="relay-label">
          <Trans>Time (s)</Trans>
        </span>
        <TextField
          value={String(s.durationS)}
          className="relay-port"
          label={t`Survey-in time`}
          onCommit={(text) => {
            const v = Number(text);
            if (!Number.isInteger(v) || v < 1 || v > 86400) return false;
            set({ durationS: v });
          }}
        />
        <ConfirmButton
          label={t`Restart survey-in`}
          confirmLabel={t`Restart it?`}
          confirmId="rtkBase"
          disabled={!props.status?.canConfigure}
          title={props.status?.canConfigure ? t`Start the survey-in again with these limits` : t`Connect the base GPS first`}
          onConfirm={() => props.onRun((error) => t`Couldn't start the survey-in: ${error}`, api.rtkSurveyIn(s), section.current?.ownerDocument)}
        />
      </div>
      <div className="system-status">
        {props.status?.surveyInError && <span className="warn">{t`The survey-in didn't start: ${props.status.surveyInError}`}</span>}
        {props.status?.surveyInStarting ? (
          <span>{t`Starting the survey-in…`}</span>
        ) : sv ? (
          <>
            <span className={sv.valid ? "good" : ""}>
              {[
                sv.valid ? t`Position is valid` : sv.active ? t`Surveying in…` : t`Not surveying`,
                `${sv.durationS} s`,
                plural(observations, { one: "# observation", other: "# observations" }),
              ].join(" · ")}
            </span>
            {sv.position && <PositionText p={sv.position} />}
          </>
        ) : (
          <span className="muted">{props.status?.canConfigure ? t`No survey-in reported yet.` : t`Connect the base GPS to survey in.`}</span>
        )}
        {base && !sv && !props.status?.surveyInStarting && (
          <span className="good">
            <Trans>
              Fixed base at <PositionText p={base} />
            </Trans>
          </span>
        )}
      </div>
      <BasePlot status={props.status} />
      {base && (sv?.valid ?? true) && (
        <div className="relay-row">
          <span className="relay-label">
            <Trans context="label: a name to save the position as">Save as</Trans>
          </span>
          <TextField
            value={name}
            placeholder={t({ message: "Field name", comment: "an example name for a base position: the field (farmland, airfield) it stands in" })}
            className="relay-host"
            label={t`Name for this position`}
            onCommit={(text) => setName(text)}
          />
          <button
            onClick={() => {
              props.onSave(name.trim() || `Base ${new Date().toLocaleDateString()}`, base);
              setName("");
            }}
          >
            <Trans>Save position</Trans>
          </button>
        </div>
      )}
    </section>
  );
}

function SavedPositions(props: {
  positions: SavedBase[];
  canUse: boolean;
  inUse: BasePosition | null;
  onUse: (p: BasePosition, doc?: Document) => void;
  onRemove: (id: string) => void;
}) {
  /** For the toast's window (the page may be in a pop-out). */
  const section = useRef<HTMLElement>(null);
  return (
    <section className="rtk-stream" aria-label={t`Saved base positions`} ref={section}>
      <h3>
        <Trans>Saved base positions</Trans>
      </h3>
      {props.positions.length === 0 ? (
        <p className="muted small">
          <Trans>None yet: survey in, then Save position. Use one only with the base's antenna at exactly that spot.</Trans>
        </p>
      ) : (
        <table className="relay-clients">
          <thead>
            <tr>
              <th>
                <Trans context="table column: a saved position's name">Name</Trans>
              </th>
              <th>
                <Trans context="table column: a saved base position">Position</Trans>
              </th>
              <th />
              <th />
            </tr>
          </thead>
          <tbody>
            {props.positions.map((p) => {
              const active = !!props.inUse && props.inUse.lat === p.lat && props.inUse.lon === p.lon && props.inUse.heightM === p.heightM;
              return (
                <tr key={p.id} className={active ? "active" : ""}>
                  <td>{p.name}</td>
                  <td>
                    <PositionText p={p} />
                  </td>
                  <td>
                    <ConfirmButton
                      label={t({ message: "Use", context: "button: use this base position" })}
                      confirmLabel={t`Use it?`}
                      confirmId="rtkBase"
                      disabled={!props.canUse}
                      title={props.canUse ? t`Make the base a fixed station here: corrections start at once` : t`Connect the base GPS first`}
                      onConfirm={() => props.onUse({ lat: p.lat, lon: p.lon, heightM: p.heightM, accuracyM: p.accuracyM }, section.current?.ownerDocument)}
                    />
                  </td>
                  <td>
                    <ConfirmButton label={t`Remove`} confirmLabel={t`Remove it?`} confirmId="delete" onConfirm={() => props.onRemove(p.id)} />
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </section>
  );
}
