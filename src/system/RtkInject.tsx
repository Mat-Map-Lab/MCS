// SETTINGS > RTK / GPS Inject: RTK corrections for the vehicle's GPS (core/rtk.ts; Rust reads the
// source, mcs_rtk, and the Hub sends GPS_RTCM_DATA). As Mission Planner's RTK / GPS Inject does it
// (ardupilot.org, "RTK GPS Correction (Fixed Baseline)"): a base GPS on a serial port surveyed in
// to an accuracy and a time, its position saved and used again later; or an NTRIP caster's
// stream; or TCP / UDP. Sending to the vehicle can be turned off while the stream is still shown.
import { useEffect, useState } from "react";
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
import { formatQ, useUnits } from "../core/units";
import { ConfirmButton } from "../shell/ConfirmButton";
import { UnitInput } from "../shell/UnitInput";
import { toast } from "../shell/toast";
import { NumberField, TextField } from "./GcsRelay";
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

  const run = (what: string, p: Promise<RtkStatus>, doc?: Document) => {
    setBusy(true);
    p.then(setStatus)
      .catch((e) => toast(`${what}: ${String(e)}`, { doc }))
      .finally(() => setBusy(false));
  };
  const connect = (doc: Document) => run("Couldn't connect", api.rtkConnect(toConnect(settings), settings.inject), doc);
  const disconnect = (doc: Document) => run("Couldn't disconnect", api.rtkDisconnect(), doc);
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
      <h2>RTK / GPS Inject</h2>
      <p className="muted">
        Corrections for an RTK GPS on the vehicle, sent over the vehicle link (GPS_RTCM_DATA). They come from a base GPS plugged into this PC, from an NTRIP
        caster on the internet, or from another program over TCP or UDP. The vehicle needs a 3D fix first; then it goes to RTK Float and RTK Fixed.
      </p>

      <section className="relay-endpoint">
        <div className="relay-row">
          <span className="relay-label">Source</span>
          <span className="relay-access" role="group" aria-label="Source">
            {(Object.keys(KIND_LABEL) as RtkKind[]).map((k) => (
              <button
                key={k}
                className={settings.kind === k ? "active" : ""}
                aria-pressed={settings.kind === k}
                disabled={connected}
                title={connected ? "Disconnect to change the source" : undefined}
                onClick={() => update({ kind: k })}
              >
                {KIND_LABEL[k]}
              </button>
            ))}
          </span>
        </div>
        <SourceFields settings={settings} ports={ports} disabled={connected} update={update} />
        <div className="relay-row">
          <button
            className={connected ? "" : "primary"}
            disabled={busy}
            onClick={(e) => (connected ? disconnect(e.currentTarget.ownerDocument) : connect(e.currentTarget.ownerDocument))}
          >
            <span className="size-stack">
              <span className={connected ? "size-hidden" : ""} aria-hidden={connected}>
                Connect
              </span>
              <span className={connected ? "" : "size-hidden"} aria-hidden={!connected}>
                Disconnect
              </span>
            </span>
          </button>
          <label className="relay-check">
            <input type="checkbox" checked={settings.inject} onChange={(e) => setInject(e.target.checked)} />
            Send corrections to the vehicle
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
          onUse={(p, doc) => run("Couldn't set the base", api.rtkUsePosition(p), doc)}
          onRemove={(id) => setPositions(positions.filter((p) => p.id !== id))}
        />
      )}
    </div>
  );
}

function newId(existing: SavedBase[]): string {
  let n = existing.length + 1;
  while (existing.some((p) => p.id === `base${n}`)) n++;
  return `base${n}`;
}

function StateText({ status }: { status: RtkStatus | null }) {
  if (!status || status.state === "off") return <span className="relay-state muted">Not connected</span>;
  if (status.state === "connecting") return <span className="relay-state muted">Connecting to {status.source}…</span>;
  if (status.state === "retrying") return <span className="relay-state bad">{status.error ?? "Lost"}: trying again…</span>;
  return <span className="relay-state good">Connected to {status.source}</span>;
}

function SourceFields(props: { settings: RtkSettings; ports: PortInfo[]; disabled: boolean; update: (p: Partial<RtkSettings>) => void }) {
  const { settings: s, disabled, update } = props;
  if (s.kind === "serial") {
    const set = (p: Partial<RtkSettings["serial"]>) => update({ serial: { ...s.serial, ...p } });
    return (
      <>
        <div className="relay-row">
          <span className="relay-label">Port</span>
          <select aria-label="Serial port" value={s.serial.port} disabled={disabled} onChange={(e) => set({ port: e.target.value })}>
            <option value="">Pick a port…</option>
            {s.serial.port && !props.ports.some((p) => p.name === s.serial.port) && <option value={s.serial.port}>{s.serial.port} (not present)</option>}
            {props.ports.map((p) => (
              <option key={p.name} value={p.name}>
                {p.name} {p.description && `(${p.description})`}
              </option>
            ))}
          </select>
          <span className="relay-label">Baud</span>
          <select aria-label="Baud rate" value={s.serial.baud} disabled={disabled} onChange={(e) => set({ baud: Number(e.target.value) })}>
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
            <span>Set up a u-blox base (M8P, F9P) when it connects</span>
            <span className="muted small">
              It is told to send RTCM 3 corrections (base position, GPS, GLONASS, Galileo and BeiDou MSM4) and its survey-in progress, and a survey-in starts.
              Off: the base sends what it was set up to send.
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
        <span className="relay-label">Address</span>
        <TextField
          value={s.tcp.host}
          placeholder="192.168.1.30"
          className="relay-host"
          label="Address"
          disabled={disabled}
          onCommit={(host) => set({ host: host.trim() })}
        />
        <span className="relay-label">Port</span>
        <NumberField value={s.tcp.port} label="Port" disabled={disabled} onCommit={(port) => set({ port })} />
        <span className="muted small">A TCP server that streams RTCM 3 (a base on the network, another program).</span>
      </div>
    );
  }
  const set = (p: Partial<RtkSettings["udp"]>) => update({ udp: { ...s.udp, ...p } });
  return (
    <div className="relay-row">
      <span className="relay-label">Port</span>
      <NumberField value={s.udp.port} label="Port" disabled={disabled} onCommit={(port) => set({ port })} />
      <label className="relay-check">
        <input type="checkbox" checked={s.udp.localOnly} disabled={disabled} onChange={(e) => set({ localOnly: e.target.checked })} />
        This PC only (127.0.0.1)
      </label>
      <span className="muted small">RTCM 3 sent to this port.</span>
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
  const vehicle = useStore(vehicleStore);
  const here = vehicle?.hasPosition ? { lat: vehicle.lat, lon: vehicle.lon } : null;

  const getList = (doc: Document) => {
    setLoading(true);
    api
      .ntripMountpoints({ ...n.caster, host: n.caster.host.trim() })
      .then((m) => {
        setList(m);
        if (m.length === 0) toast("The caster listed no streams", { severity: "warn", doc });
      })
      .catch((e) => toast(`Couldn't get the mountpoints: ${String(e)}`, { doc }))
      .finally(() => setLoading(false));
  };

  return (
    <>
      <div className="relay-row">
        <span className="relay-label">Paste</span>
        <TextField
          value=""
          placeholder="http://user:password@caster:2101/MOUNT (fills in the fields)"
          className="relay-ips"
          label="Caster address to paste"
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
        <span className="relay-label">Caster</span>
        <TextField
          value={n.caster.host}
          placeholder="caster.example.com"
          className="relay-host"
          label="Caster"
          disabled={disabled}
          onCommit={(host) => setCaster({ host: host.trim() })}
        />
        <span className="relay-label">Port</span>
        <NumberField value={n.caster.port} label="Caster port" disabled={disabled} onCommit={(port) => setCaster({ port })} />
      </div>
      <div className="relay-row">
        <span className="relay-label">User</span>
        <TextField
          value={n.caster.username}
          placeholder="(none)"
          className="relay-host"
          label="Username"
          disabled={disabled}
          onCommit={(username) => setCaster({ username })}
        />
        <span className="relay-label">Password</span>
        <TextField
          value={n.caster.password}
          type="password"
          className="relay-host"
          label="Password"
          disabled={disabled}
          onCommit={(password) => setCaster({ password })}
        />
      </div>
      <div className="relay-row">
        <span className="relay-label">Mount</span>
        <TextField
          value={n.mountpoint}
          placeholder="MOUNTPOINT"
          className="relay-host"
          label="Mountpoint"
          disabled={disabled}
          onCommit={(mountpoint) => set({ mountpoint: mountpoint.trim() })}
        />
        <button disabled={loading || !n.caster.host.trim()} onClick={(e) => getList(e.currentTarget.ownerDocument)} title="Ask the caster for its source table">
          <span className="size-stack">
            <span className={loading ? "size-hidden" : ""}>List mountpoints</span>
            <span className={loading ? "" : "size-hidden"} aria-hidden={!loading}>
              Asking…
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
          <span>Send the vehicle's position to the caster</span>
          <span className="muted small">
            Needed by network streams (a virtual reference station, the nearest base): they send nothing without it. The caster then knows where the vehicle is.
            Sent every 10 s.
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
            <th>Mountpoint</th>
            <th>Where</th>
            <th>Format</th>
            <th>Systems</th>
            <th>{props.here ? "Distance" : "Country"}</th>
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
                    <span className="muted small" title="Needs the vehicle's position (a network stream)">
                      {" "}
                      (network)
                    </span>
                  )}
                </td>
                <td>{m.identifier}</td>
                <td title={m.formatDetails}>{m.format}</td>
                <td>{m.navSystem}</td>
                <td>{props.here ? (d === null ? "–" : formatQ("dist", d, 0, units)) : m.country}</td>
                <td>
                  <button disabled={props.disabled} onClick={() => props.onPick(m)}>
                    Use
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
  return (
    <section className="rtk-stream" aria-label="Corrections received">
      <h3>Received</h3>
      <div className="rtk-systems" aria-label="Satellite systems">
        {ALL_SYSTEMS.map((c) => (
          <span key={c} className={`rtk-system ${s.constellations.includes(c) ? "on" : ""}`}>
            {SYSTEM_LABEL[c]}
          </span>
        ))}
      </div>
      <div className="system-status">
        <span>
          {(s.bytesPerS / 1000).toFixed(2)} kB/s · {s.frames} messages
          {s.lastFrameMsAgo !== null && ` · last ${s.lastFrameMsAgo < 1500 ? "now" : `${Math.round(s.lastFrameMsAgo / 1000)} s ago`}`}
          {s.badFrames > 0 && ` · ${s.badFrames} damaged`}
        </span>
        <span className={s.inject ? "good" : "muted"}>
          {s.inject ? `${s.sent} sent to the vehicle` : "Not sent to the vehicle (Send corrections to the vehicle is off)"}
          {s.inject && s.notSent > 0 && ` · ${s.notSent} not sent`}
          {s.inject && s.tooLong > 0 && ` · ${s.tooLong} too long`}
        </span>
        {s.inject && s.sendError && <span className="warn">{s.sendError}</span>}
        {s.waitingForPosition && <span className="warn">The caster waits for the vehicle's position: none yet (connect the vehicle; it needs a GPS fix).</span>}
        {s.naks > 0 && <span className="warn">The base refused {s.naks} setting(s): it may not have some messages (an M8P has no Galileo).</span>}
      </div>
      {s.messages.length > 0 && (
        <table className="relay-clients rtk-messages">
          <thead>
            <tr>
              <th>Message</th>
              <th>What</th>
              <th>Count</th>
              <th>Last</th>
            </tr>
          </thead>
          <tbody>
            {s.messages.map((m) => (
              <tr key={m.number}>
                <td>{m.number}</td>
                <td>{m.name}</td>
                <td>{m.count}</td>
                <td>{m.msAgo < 1500 ? "now" : `${Math.round(m.msAgo / 1000)} s ago`}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}

function PositionText({ p }: { p: BasePosition }) {
  const units = useUnits();
  const format = useCoordFormat();
  return (
    <span>
      {formatPosition(p.lat, p.lon, 7, format)} · {formatQ("alt", p.heightM, 3, units)} (ellipsoid) · ±{formatQ("short", p.accuracyM, 2, units)}
    </span>
  );
}

function SurveyIn(props: {
  settings: RtkSettings;
  status: RtkStatus | null;
  update: (p: Partial<RtkSettings>) => void;
  onRun: (what: string, p: Promise<RtkStatus>, doc?: Document) => void;
  onSave: (name: string, p: BasePosition) => void;
}) {
  const s = props.settings.surveyIn;
  const sv = props.status?.surveyIn ?? null;
  const base = props.status?.base ?? null;
  const [name, setName] = useState("");
  const set = (p: Partial<RtkSettings["surveyIn"]>) => props.update({ surveyIn: { ...s, ...p } });
  return (
    <section className="rtk-stream" aria-label="Survey-in">
      <h3>Survey-in</h3>
      <p className="muted small">
        The base averages its position until it is within the accuracy and has run the time; then corrections start. u-blox recommends 5 m or less; 2 m and 60 s
        are usual. Save the position to use it again at this spot without waiting.
      </p>
      <div className="relay-row">
        <span className="relay-label">Accuracy</span>
        <UnitInput q="short" value={s.accuracyM} decimals={2} onChange={(v) => v !== null && v > 0 && set({ accuracyM: v })} style={{ width: 70 }} />
        <span className="relay-label">Time (s)</span>
        <TextField
          value={String(s.durationS)}
          className="relay-port"
          label="Survey-in time"
          onCommit={(t) => {
            const v = Number(t);
            if (!Number.isInteger(v) || v < 1 || v > 86400) return false;
            set({ durationS: v });
          }}
        />
        <button
          disabled={!props.status?.canConfigure}
          title={props.status?.canConfigure ? "Start the survey-in again with these limits" : "Connect the base GPS first"}
          onClick={(e) => props.onRun("Couldn't start the survey-in", api.rtkSurveyIn(s), e.currentTarget.ownerDocument)}
        >
          Restart survey-in
        </button>
      </div>
      <div className="system-status">
        {sv ? (
          <>
            <span className={sv.valid ? "good" : ""}>
              {sv.valid ? "Position is valid" : sv.active ? "Surveying in…" : "Not surveying"} · {sv.durationS} s · {sv.observations} observations
            </span>
            <PositionText p={sv.position} />
          </>
        ) : (
          <span className="muted">{props.status?.canConfigure ? "No survey-in reported yet." : "Connect the base GPS to survey in."}</span>
        )}
        {base && !sv && (
          <span className="good">
            Fixed base at <PositionText p={base} />
          </span>
        )}
      </div>
      {base && (sv?.valid ?? true) && (
        <div className="relay-row">
          <span className="relay-label">Save as</span>
          <TextField value={name} placeholder="Field name" className="relay-host" label="Name for this position" onCommit={(t) => setName(t)} />
          <button
            onClick={() => {
              props.onSave(name.trim() || `Base ${new Date().toLocaleDateString()}`, base);
              setName("");
            }}
          >
            Save position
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
  onUse: (p: BasePosition, doc: Document) => void;
  onRemove: (id: string) => void;
}) {
  return (
    <section className="rtk-stream" aria-label="Saved base positions">
      <h3>Saved base positions</h3>
      {props.positions.length === 0 ? (
        <p className="muted small">None yet: survey in, then Save position. Use one only with the base's antenna at exactly that spot.</p>
      ) : (
        <table className="relay-clients">
          <thead>
            <tr>
              <th>Name</th>
              <th>Position</th>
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
                    <button
                      disabled={!props.canUse}
                      title={props.canUse ? "Make the base a fixed station here: corrections start at once" : "Connect the base GPS first"}
                      onClick={(e) => props.onUse({ lat: p.lat, lon: p.lon, heightM: p.heightM, accuracyM: p.accuracyM }, e.currentTarget.ownerDocument)}
                    >
                      Use
                    </button>
                  </td>
                  <td>
                    <ConfirmButton label="Remove" confirmLabel="Remove it?" confirmId="delete" onConfirm={() => props.onRemove(p.id)} />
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
