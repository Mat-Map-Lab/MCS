// SYSTEM > GCS Relay: other ground stations (Mission Planner, QGroundControl, MAVProxy, another MCS…)
// on another PC connect to MCS instead of the vehicle (core/relay.ts; Rust does the relaying,
// mcs_vehicle::relay), and web browsers show the MCS screens (a Web browser endpoint: Rust's
// remote module serves them). Each endpoint decides whether those on it may command the vehicle;
// a MAVLink one also whether MCS answers their parameter and mission reads itself.
import { useEffect, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../core/api";
import {
  BAUD_RATES,
  KIND_LABEL,
  RELAY_DEFAULT,
  RELAY_KEY,
  type RelayKind,
  describeTransport,
  howToConnect,
  isServer,
  newEndpoint,
  parseAllowedIps,
  setRelay,
} from "../core/relay";
import { useSetting } from "../core/settings";
import type { PortInfo, RelayClientStatus, RelayConfig, RelayEndpoint, RelayEndpointStatus, RelayStatus, RelayTransport } from "../core/types";
import { ConfirmButton } from "../shell/ConfirmButton";
import "./system.css";

/** How often the page asks Rust who is connected. */
const POLL_MS = 1000;

export function GcsRelay() {
  const [config] = useSetting<RelayConfig>(RELAY_KEY, RELAY_DEFAULT);
  const [status, setStatus] = useState<RelayStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [ports, setPorts] = useState<PortInfo[]>([]);

  useEffect(() => {
    let live = true;
    // One status call at a time: a slow answer never stacks up more.
    let pending = false;
    const tick = () => {
      if (pending) return;
      pending = true;
      api
        .relayStatus()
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

  const apply = (next: RelayConfig) => {
    setError(null);
    setRelay(next)
      .then(setStatus)
      .catch((e) => setError(String(e)));
  };
  const update = (id: string, patch: Partial<RelayEndpoint>) =>
    apply({ ...config, endpoints: config.endpoints.map((e) => (e.id === id ? { ...e, ...patch } : e)) });
  const add = (kind: RelayKind) => apply({ ...config, endpoints: [...config.endpoints, newEndpoint(kind, config.endpoints)] });
  const remove = (id: string) => apply({ ...config, endpoints: config.endpoints.filter((e) => e.id !== id) });
  const kick = (endpoint: string, client: number) => {
    setError(null);
    api
      .relayKick(endpoint, client)
      .then(() => api.relayStatus().then(setStatus))
      .catch((e) => setError(String(e)));
  };

  return (
    <div className="system-settings">
      <h2>
        <Trans>GCS Relay</Trans>
      </h2>
      <p className="muted">
        <Trans>
          Another ground station (Mission Planner, QGroundControl, MAVProxy, another MCS…) on another PC connects to MCS instead of the vehicle and sees
          everything the vehicle sends; a web browser on another device shows the MCS screens. Each endpoint decides whether those on it may command the
          vehicle. MCS keeps its own control either way.
        </Trans>
      </p>
      <div className="system-choices">
        <label className="system-choice">
          <input type="checkbox" checked={config.enabled} onChange={(e) => apply({ ...config, enabled: e.target.checked })} />
          <span className="system-choice-text">
            <b>
              <Trans>Share the vehicle link with other ground stations and web browsers</Trans>
            </b>
            <span className="muted small">
              <Trans>Off: no endpoint is open (they keep their settings). Telemetry logs being played back aren't shared.</Trans>
            </span>
          </span>
        </label>
      </div>
      {error && (
        <div className="system-status bad">
          <Trans>Could not change it: {error}</Trans>
        </div>
      )}

      <div className="relay-endpoints">
        {config.endpoints.map((e) => (
          <EndpointCard
            key={e.id}
            endpoint={e}
            relayOn={config.enabled}
            status={status?.endpoints.find((s) => s.id === e.id)}
            ports={ports}
            onChange={(patch) => update(e.id, patch)}
            onRemove={() => remove(e.id)}
            onKick={(client) => kick(e.id, client)}
          />
        ))}
        {config.endpoints.length === 0 && (
          <div className="muted">
            <Trans>No endpoints yet: add one below.</Trans>
          </div>
        )}
      </div>
      <div className="relay-add">
        {(Object.keys(KIND_LABEL) as RelayKind[]).map((kind) => (
          <button key={kind} onClick={() => add(kind)}>
            + {KIND_LABEL[kind]}
          </button>
        ))}
      </div>
    </div>
  );
}

function EndpointCard(props: {
  endpoint: RelayEndpoint;
  relayOn: boolean;
  status: RelayEndpointStatus | undefined;
  ports: PortInfo[];
  onChange: (patch: Partial<RelayEndpoint>) => void;
  onRemove: () => void;
  onKick: (client: number) => void;
}) {
  const { endpoint: e, status: s } = props;
  const tr = e.transport;
  const setTransport = (patch: Partial<RelayTransport>) => props.onChange({ transport: { ...tr, ...patch } as RelayTransport });
  const server = isServer(tr);
  const web = tr.kind === "web";
  const missing = (tr.kind === "udpClient" && !tr.host.trim()) || (tr.kind === "serial" && !tr.port);
  const [ipError, setIpError] = useState<string | null>(null);
  const current = tr.kind === "serial" ? tr.port : "";

  let state: { text: string; cls: string };
  if (!props.relayOn || !e.enabled) state = { text: t({ message: "Off", context: "relay endpoint state" }), cls: "muted" };
  else if (s?.running) state = { text: t({ message: "Open", context: "relay endpoint state" }), cls: "good" };
  else if (s?.error) {
    const error = s.error;
    state = { text: t`Could not open: ${error}`, cls: "bad" };
  } else state = { text: "…", cls: "muted" };

  return (
    <section className={`relay-endpoint ${e.enabled ? "" : "off"}`} aria-label={describeTransport(tr)}>
      <div className="relay-row">
        <label className="relay-title">
          <input
            type="checkbox"
            checked={e.enabled}
            disabled={missing && !e.enabled}
            title={missing ? t`Fill in where it connects first` : t`Open this endpoint`}
            onChange={(ev) => props.onChange({ enabled: ev.target.checked })}
          />{" "}
          {describeTransport(tr)}
        </label>
        <span className={`relay-state ${state.cls}`}>{state.text}</span>
        <ConfirmButton label={t`Remove`} confirmLabel={t`Remove it?`} confirmId="delete" onConfirm={props.onRemove} />
      </div>

      <div className="relay-row">
        {server && (
          <>
            <span className="relay-label">
              <Trans context="network port">Port</Trans>
            </span>
            <NumberField value={tr.port} onCommit={(port) => setTransport({ port })} label={t({ message: "Port", context: "network port" })} />
            <label className="relay-check">
              <input type="checkbox" checked={tr.localOnly} onChange={(ev) => setTransport({ localOnly: ev.target.checked })} />
              <Trans>This PC only (127.0.0.1)</Trans>
            </label>
          </>
        )}
        {tr.kind === "udpClient" && (
          <>
            <span className="relay-label">
              <Trans>Address</Trans>
            </span>
            <TextField
              value={tr.host}
              placeholder="192.168.1.20"
              className="relay-host"
              label={t`Address`}
              onCommit={(host) => setTransport({ host: host.trim() })}
            />
            <span className="relay-label">
              <Trans context="network port">Port</Trans>
            </span>
            <NumberField value={tr.port} onCommit={(port) => setTransport({ port })} label={t({ message: "Port", context: "network port" })} />
          </>
        )}
        {tr.kind === "serial" && (
          <>
            <span className="relay-label">
              <Trans context="serial port">Port</Trans>
            </span>
            <select aria-label={t`Serial port`} value={tr.port} onChange={(ev) => setTransport({ port: ev.target.value })}>
              <option value="">{t`Pick a port…`}</option>
              {tr.port && !props.ports.some((p) => p.name === tr.port) && <option value={tr.port}>{t`${current} (not present)`}</option>}
              {props.ports.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name} {p.description && `(${p.description})`}
                </option>
              ))}
            </select>
            <span className="relay-label">
              <Trans>Baud</Trans>
            </span>
            <select aria-label={t`Baud rate`} value={tr.baud} onChange={(ev) => setTransport({ baud: Number(ev.target.value) })}>
              {BAUD_RATES.map((b) => (
                <option key={b} value={b}>
                  {b}
                </option>
              ))}
            </select>
          </>
        )}
      </div>
      <div className="muted small relay-help">{howToConnect(tr)}</div>

      <div className="relay-row">
        <span className="relay-label">
          <Trans>Access</Trans>
        </span>
        <span className="relay-access" role="group" aria-label={t`Access`}>
          <button
            className={e.access === "monitor" ? "active" : ""}
            aria-pressed={e.access === "monitor"}
            onClick={() => props.onChange({ access: "monitor" })}
          >
            <Trans>Monitor only</Trans>
          </button>
          <ConfirmButton
            label={t`Full control`}
            confirmLabel={t`Allow control?`}
            confirmId="relayControl"
            className={e.access === "control" ? "active control" : ""}
            needsConfirm={e.access !== "control"}
            onConfirm={() => e.access !== "control" && props.onChange({ access: "control" })}
          />
        </span>
        <span className="muted small">
          {web
            ? e.access === "monitor"
              ? t`The browser shows what MCS shows; whatever would command the vehicle is refused.`
              : t`The browser runs MCS as this PC does: arming, modes, missions, parameters. MCS's own settings stay on this PC.`
            : e.access === "monitor"
              ? t`Nothing they send reaches the vehicle: their commands are refused at once.`
              : t`Everything they send goes to the vehicle: arming, modes, missions, parameters.`}
        </span>
      </div>

      {web && s?.running && s.pairingCode && (
        <div className="relay-row">
          <span className="relay-label">
            <Trans>Pairing code</Trans>
          </span>
          <span className="relay-code ltr" aria-label={t`Pairing code`}>
            {s.pairingCode.slice(0, 3)} {s.pairingCode.slice(3)}
          </span>
          <span className="muted small">
            <Trans>A browser enters it once. Five wrong codes in a row and it changes.</Trans>
          </span>
        </div>
      )}

      {!web && (
        <label className="system-choice">
          <input type="checkbox" checked={e.answerReads} onChange={(ev) => props.onChange({ answerReads: ev.target.checked })} />
          <span className="system-choice-text">
            <span>
              <Trans>Answer their parameter and mission reads from MCS</Trans>
            </span>
            <span className="muted small">
              {e.access === "control" ? (
                <Trans>
                  They get the parameters, mission, fence and rally points MCS has read or written, without asking the vehicle again over the radio. What MCS
                  hasn't read yet (read the parameters on VEHICLE first) is asked of the vehicle.
                </Trans>
              ) : (
                <Trans>
                  They get the parameters, mission, fence and rally points MCS has read or written, without asking the vehicle again over the radio. What MCS
                  hasn't read yet (read the parameters on VEHICLE first) can't be answered.
                </Trans>
              )}
            </span>
          </span>
        </label>
      )}

      {server && (
        <div className="relay-row">
          <span className="relay-label">
            <Trans context="allowed addresses">Allowed</Trans>
          </span>
          <TextField
            value={e.allowedIps.join(", ")}
            placeholder={t`Any address (or e.g. 192.168.1.20, 192.168.1.21)`}
            className="relay-ips"
            label={t`Allowed addresses`}
            onCommit={(text) => {
              const parsed = parseAllowedIps(text);
              if ("bad" in parsed) {
                const bad = parsed.bad;
                setIpError(t`${bad} is not an IP address`);
                return false;
              }
              setIpError(null);
              props.onChange({ allowedIps: parsed.ips });
            }}
          />
        </div>
      )}
      {server && ipError && <p className="relay-error small">{ipError}</p>}

      {s &&
        s.clients.length > 0 &&
        (web ? <Browsers clients={s.clients} onKick={props.onKick} /> : <Clients clients={s.clients} canKick={server} onKick={props.onKick} />)}
    </section>
  );
}

function Clients(props: { clients: RelayClientStatus[]; canKick: boolean; onKick: (id: number) => void }) {
  return (
    <table className="relay-clients">
      <thead>
        <tr>
          <th>
            <Trans>Ground station</Trans>
          </th>
          <th>
            <Trans>System id</Trans>
          </th>
          <th>
            <Trans>Last heard</Trans>
          </th>
          <th>
            <Trans>To vehicle</Trans>
          </th>
          <th>
            <Trans>Kept back</Trans>
          </th>
          <th>
            <Trans>Answered by MCS</Trans>
          </th>
          {props.canKick && <th />}
        </tr>
      </thead>
      <tbody>
        {props.clients.map((c) => (
          <tr key={c.id}>
            <td>{c.address}</td>
            <td>
              {c.sysid ?? "–"}
              {c.sameSysidAsMcs && (
                <span
                  className="relay-warn"
                  title={t`It uses MCS's own system id (SETTINGS > General > This GCS ID): the vehicle's answers to either ground station go to both. Give it another MAVLink system id in its settings.`}
                >
                  {" "}
                  ⚠ <Trans>same as MCS</Trans>
                </span>
              )}
            </td>
            <td>{heard(c.heardMsAgo)}</td>
            <td>{c.toVehicle}</td>
            <td>{c.blocked}</td>
            <td>{c.answered}</td>
            {props.canKick && (
              <td>
                <button title={t`Disconnect it; its address can't connect again until the endpoint is turned off and on`} onClick={() => props.onKick(c.id)}>
                  <Trans context="disconnect a ground station">Disconnect</Trans>
                </button>
              </td>
            )}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** "12 s ago". */
function secondsAgo(ms: number): string {
  const seconds = Math.round(ms / 1000);
  return t`${seconds} s ago`;
}

const heard = (ms: number | null) => (ms == null ? "–" : ms < 2000 ? t({ message: "now", context: "last heard" }) : secondsAgo(ms));

/** The browsers paired with a web endpoint (the same client status as a ground station's). */
function Browsers(props: { clients: RelayClientStatus[]; onKick: (id: number) => void }) {
  return (
    <table className="relay-clients">
      <thead>
        <tr>
          <th>
            <Trans>Browser</Trans>
          </th>
          <th>
            <Trans>Last heard</Trans>
          </th>
          <th>
            <Trans>Commands</Trans>
          </th>
          <th>
            <Trans context="commands a browser sent that were refused">Refused</Trans>
          </th>
          <th />
        </tr>
      </thead>
      <tbody>
        {props.clients.map((c) => (
          <tr key={c.id}>
            <td>{c.address}</td>
            <td>{heard(c.heardMsAgo)}</td>
            <td>{c.toVehicle}</td>
            <td>{c.blocked}</td>
            <td>
              <button title={t`Disconnect it; its address can't connect again until the endpoint is turned off and on`} onClick={() => props.onKick(c.id)}>
                <Trans context="disconnect a web browser">Disconnect</Trans>
              </button>
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** A text box applied on Enter or leaving it
 (Escape puts the saved value back, and so does
 *  `onCommit` returning false: a value it refused). */
export function TextField(props: {
  value: string;
  placeholder?: string;
  className?: string;
  label: string;
  onCommit: (v: string) => boolean | void;
  disabled?: boolean;
  type?: "text" | "password";
}) {
  const [draft, setDraft] = useState(props.value);
  useEffect(() => setDraft(props.value), [props.value]);
  const commit = () => {
    if (draft !== props.value && props.onCommit(draft) === false) setDraft(props.value);
  };
  return (
    <input
      type={props.type ?? "text"}
      aria-label={props.label}
      disabled={props.disabled}
      className={props.className}
      value={draft}
      placeholder={props.placeholder}
      spellCheck={false}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit();
        if (e.key === "Escape") setDraft(props.value);
      }}
    />
  );
}

/** A port number, 1-65535, applied like TextField. */
export function NumberField(props: { value: number; label: string; onCommit: (v: number) => void; disabled?: boolean }) {
  return (
    <TextField
      value={String(props.value)}
      className="relay-port"
      label={props.label}
      disabled={props.disabled}
      onCommit={(text) => {
        const n = Number(text);
        if (!Number.isInteger(n) || n < 1 || n > 65535) return false;
        props.onCommit(n);
      }}
    />
  );
}
