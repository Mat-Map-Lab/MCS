// VEHICLE > DroneCAN (after Mission Planner's DroneCAN / UAVCAN page): connect MCS to a CAN bus
// (SLCAN serial adapter or the autopilot's USB switched to SLCAN, MAVLink CAN1 / CAN2 through
// the autopilot, multicast for SITL) and see its nodes: name, mode, health, uptime, versions.
// Per node: parameters (read, edit, write, save to flash, reset to defaults, .param files,
// compare), restart, firmware update (file, or the published stable / beta), GPS passthroughs.
// Also the message inspector (decoded fields, graph, recent messages), bus statistics, the
// nodes' debug log and, for MAVLink CAN, the forwarding filter. Rust does the protocol
// (mcs-vehicle/src/dronecan, src-tauri/src/dronecan.rs); the page polls its state.
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { useSetting } from "../core/settings";
import { useThrottledStore } from "../core/store";
import { snapshotStore } from "../core/telemetry";
import type {
  CanFirmwareOffer,
  CanInspect,
  CanLogEntry,
  CanInterfaceKind,
  CanMessageEntry,
  CanNode,
  CanParam,
  CanParamValue,
  CanPassthroughKind,
  CanStatsRow,
  CanTypeInfo,
  DroneCanView,
  InspectField,
  PortInfo,
} from "../core/types";
import { useMenuDismiss } from "../panels/map/useMenuDismiss";
import { useLineColors } from "../panels/tuning/LivePlot";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { CompareDialog, ValueInput } from "./FullParamTree";
import type { CompareRow } from "./paramStore";
import {
  HEALTH_CLASS,
  HEALTH_LABEL,
  KINDS,
  KIND_LABEL,
  MODE_LABEL,
  fromFile,
  isMavCan,
  nodeLabel,
  outOfRange,
  sameValue,
  toFile,
  updateRunning,
  updateText,
  uptimeText,
  valueNumber,
  valueText,
  writeOrder,
} from "./dronecanUtil";
import "./droneCan.css";

interface Options {
  kind: CanInterfaceKind;
  baud: number;
  /** SLCAN: 0 = a CAN adapter; 1 / 2 = the autopilot's port, switched to SLCAN on that bus. */
  slcanBus: number;
  localNode: number;
  dna: boolean;
  log: boolean;
}
const DEFAULT_OPTIONS: Options = { kind: "mavCan1", baud: 115200, slcanBus: 0, localNode: 127, dna: false, log: false };
const BAUDS = [115200, 230400, 460800, 921600, 1000000, 1500000, 2000000];
const PARAM_FILTERS = [{ name: "Parameter file", extensions: ["param", "parm"] }];
const FW_FILTERS = [{ name: "Firmware", extensions: ["bin", "apj"] }];

type Tab = "nodes" | "params" | "inspector" | "stats" | "log" | "filter";
const TABS: { id: Tab; label: string; title: string }[] = [
  { id: "nodes", label: "Nodes", title: "Every node on the bus" },
  { id: "params", label: "Parameters", title: "A node's parameters" },
  { id: "inspector", label: "Inspector", title: "Every message on the bus, decoded; graph a field" },
  { id: "stats", label: "Stats", title: "Bus counters the nodes report" },
  { id: "log", label: "Debug log", title: "Messages the nodes log (debug.LogMessage)" },
  { id: "filter", label: "Filter", title: "MAVLink CAN: which messages the autopilot forwards" },
];

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** A firmware update chosen and waiting for its Update button. */
type UpdatePick = { node: number; label: string; from: { path: string } | { url: string; label: string } };

export function DroneCan() {
  const [opts, setOpts] = useSetting<Options>("dronecan.options.v1", DEFAULT_OPTIONS);
  const o = { ...DEFAULT_OPTIONS, ...opts };
  const set = (patch: Partial<Options>) => setOpts({ ...o, ...patch });
  const [port, setPort] = useSetting<string>("dronecan.port", "");
  const [iface, setIface] = useState("");
  const [tab, setTab] = useSetting<Tab>("dronecan.tab", "nodes");
  const [checkUpdates, setCheckUpdates] = useSetting<boolean>("dronecan.checkUpdates", false);
  const [view, setView] = useState<DroneCanView | null>(null);
  const [ports, setPorts] = useState<PortInfo[]>([]);
  const [busy, setBusy] = useState(false);
  const [selected, setSelected] = useState<number | null>(null);
  const [paramNode, setParamNode] = useState<number | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; node: number; doc: Document } | null>(null);
  const [updatePick, setUpdatePick] = useState<UpdatePick | null>(null);
  const pageRef = useRef<HTMLDivElement>(null);
  useMenuDismiss(!!menu, () => setMenu(null), pageRef);
  const snap = useThrottledStore(snapshotStore, 500);
  const vehicles = snap.vehicles;
  const armed = vehicles.some((v) => v.armed);

  // The state, 4 times a second while the page is open.
  useEffect(() => {
    let alive = true;
    const poll = () =>
      api
        .dronecanState()
        .then((v) => alive && setView(v))
        .catch(() => {});
    poll();
    const id = setInterval(poll, 250);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);
  const refreshPorts = () =>
    void api
      .listPorts()
      .then(setPorts)
      .catch(() => setPorts([]));
  useEffect(refreshPorts, []);

  const s = view?.session ?? null;
  const connected = !!s?.connected;
  const nodes = s?.nodes ?? [];
  const kind = view?.kind ?? null;
  const updating = updateRunning(s?.update);

  // Update checks: on connect and whenever a node tells its name.
  const names = nodes.map((n) => `${n.id}:${n.name ?? ""}:${n.hwVersion ?? ""}`).join(",");
  useEffect(() => {
    if (!connected || !checkUpdates || !nodes.some((n) => n.name)) return;
    api.dronecanCheckUpdates(true).catch((e) => toast(`Checking for DroneCAN firmware updates: ${errText(e)}`, { severity: "warn" }));
  }, [connected, checkUpdates, names]);

  const run = async (what: string, f: () => Promise<unknown>, doc?: Document) => {
    setBusy(true);
    try {
      await f();
    } catch (e) {
      toast(`${what}: ${errText(e)}`, { doc });
    } finally {
      setBusy(false);
    }
  };

  const onConnect = (doc: Document) =>
    run(
      "Connect DroneCAN",
      async () => {
        const sysid = vehicles[0]?.sysid;
        const v = await api.dronecanConnect({
          kind: o.kind,
          port: o.kind === "slcan" ? port : undefined,
          baud: o.baud,
          slcanBus: o.kind === "slcan" && o.slcanBus ? o.slcanBus : undefined,
          sysid,
          iface: iface || undefined,
          localNode: o.localNode,
          dna: o.dna,
          log: o.log,
        });
        setView(v);
        setTab("nodes");
        toast(`DroneCAN connected: ${v.session?.description ?? KIND_LABEL[o.kind]}`, { severity: "info", doc });
      },
      doc,
    );
  const onDisconnect = (doc: Document) =>
    run(
      "Disconnect DroneCAN",
      async () => {
        setView(await api.dronecanDisconnect());
        setUpdatePick(null);
      },
      doc,
    );

  const openMenu = (e: React.MouseEvent, node: number) => {
    e.preventDefault();
    const doc = e.currentTarget.ownerDocument;
    const win = doc.defaultView ?? window;
    setSelected(node);
    setMenu({ x: Math.min(e.clientX, win.innerWidth - 260), y: Math.min(e.clientY, win.innerHeight - 330), node, doc });
  };
  const showParams = (node: number) => {
    setParamNode(node);
    setTab("params");
  };
  const pickFile = (node: number, doc: Document) =>
    run(
      "Firmware file",
      async () => {
        const path = await open({ filters: FW_FILTERS, multiple: false, directory: false });
        if (typeof path === "string") setUpdatePick({ node, label: path.split(/[\\/]/).pop() ?? path, from: { path } });
      },
      doc,
    );
  const findOnline = (node: number, beta: boolean, doc: Document) =>
    run(
      beta ? "Find beta firmware" : "Find firmware",
      async () => {
        const offer: CanFirmwareOffer | null = await api.dronecanFindUpdate(node, beta);
        if (!offer) {
          toast(`No published ${beta ? "beta " : ""}firmware for node ${node}`, { severity: "warn", doc });
          return;
        }
        const label = `${offer.source} ${offer.version}${beta ? " (beta)" : ""}`;
        setUpdatePick({ node, label, from: { url: offer.url, label } });
      },
      doc,
    );
  const startUpdate = (p: UpdatePick, doc: Document) =>
    run(
      "Firmware update",
      async () => {
        await api.dronecanUpdate(p.node, p.from);
        setUpdatePick(null);
      },
      doc,
    );
  const restart = (node: number, doc: Document) =>
    run(
      `Restart node ${node}`,
      async () => {
        await api.dronecanRestart(node);
        toast(`Node ${node} restarting`, { severity: "info", doc });
      },
      doc,
    );

  const sel = nodes.find((n) => n.id === selected) ?? null;
  const pt = view?.passthrough ?? null;

  return (
    <div className="param-page dronecan" ref={pageRef}>
      <ConnectBar
        o={o}
        set={set}
        port={port}
        setPort={setPort}
        ports={ports}
        refreshPorts={refreshPorts}
        iface={iface}
        setIface={setIface}
        connected={connected}
        busy={busy || !!view?.reconnecting}
        armed={armed}
        hasVehicle={vehicles.length > 0}
        onConnect={onConnect}
        onDisconnect={onDisconnect}
        checkUpdates={checkUpdates}
        setCheckUpdates={(on) => {
          setCheckUpdates(on);
          api.dronecanCheckUpdates(on).catch((e) => toast(`Checking for DroneCAN firmware updates: ${errText(e)}`, { severity: "warn" }));
        }}
      />

      <div className="param-status">
        {s ? (
          <>
            <span className={connected ? "ok-text" : "bad-text"}>{connected ? "●" : "○"}</span>
            <span>{s.description}</span>
            <span className="muted">
              · MCS is node {s.localNode}
              {s.dna && " · allocating node ids"} · {nodes.length} node{nodes.length === 1 ? "" : "s"} · rx {s.rxFrames} · tx {s.txFrames}
              {s.rxErrors > 0 && ` · ${s.rxErrors} bad`}
            </span>
            {s.logFile && (
              <span className="muted" title={s.logFile}>
                · logging to {s.logFile.split(/[\\/]/).pop()}
              </span>
            )}
            {s.error && <span className="bad-text">· {s.error}</span>}
          </>
        ) : view?.reconnecting ? (
          <span className="muted">Waiting for the autopilot to return to MAVLink…</span>
        ) : (
          <span className="muted">Not connected: pick how MCS reaches the CAN bus and Connect.</span>
        )}
        {s?.update && (
          <span className="param-progress">
            <span className={s.update.phase === "failed" ? "bad-text" : s.update.phase === "done" ? "ok-text" : ""}>{updateText(s.update)}</span>
            {s.update.phase === "sending" && (
              <span className="bar">
                <span style={{ width: `${s.update.total ? (100 * s.update.sent) / s.update.total : 2}%` }} />
              </span>
            )}
            {updating && (
              <button
                className="ftp-cancel"
                onClick={() => void api.dronecanUpdateCancel()}
                title="Stop the update (the node keeps its old firmware, or waits in its bootloader)"
              >
                Cancel
              </button>
            )}
          </span>
        )}
        {pt && (
          <span className="param-progress">
            <span className={pt.error ? "bad-text" : ""}>
              {pt.kind === "rtcm" ? "RTCM injection" : `GPS tunnel to node ${pt.node}`} on 127.0.0.1:{pt.port}
              {pt.client ? " · client connected" : " · waiting for a client"} · {pt.toBus} B in, {pt.fromBus} B out
              {pt.error && ` · ${pt.error}`}
            </span>
            <button className="ftp-cancel" onClick={() => void api.dronecanPassthroughStop()} title="Stop the passthrough">
              Stop
            </button>
          </span>
        )}
      </div>

      {updatePick && (
        <div className="param-status dronecan-pick">
          <span>
            Update node {updatePick.node} (
            {nodeLabel(
              nodes.find((n) => n.id === updatePick.node),
              updatePick.node,
            )}
            ) with <b>{updatePick.label}</b>?
          </span>
          <ConfirmButton
            confirmId="canUpdate"
            armed={armed}
            label="Update"
            confirmLabel="Update it?"
            className="danger"
            disabled={!connected || busy || updating}
            title="Send the firmware to the node: it is out of action until it restarts"
            onConfirm={() => void startUpdate(updatePick, pageRef.current?.ownerDocument ?? document)}
          />
          <button onClick={() => setUpdatePick(null)}>Cancel</button>
        </div>
      )}

      <div className="dronecan-tabs" role="tablist">
        {TABS.filter((t) => t.id !== "filter" || isMavCan(kind)).map((t) => (
          <button key={t.id} role="tab" className={tab === t.id ? "active" : ""} aria-selected={tab === t.id} title={t.title} onClick={() => setTab(t.id)}>
            {t.label}
            {t.id === "log" && s?.log.length ? <span className="muted"> ({s.log.length})</span> : null}
          </button>
        ))}
      </div>

      <div className="dronecan-body">
        {tab === "nodes" && (
          <NodesTab
            nodes={nodes}
            connected={connected}
            selected={selected}
            onSelect={setSelected}
            onMenu={openMenu}
            onParams={showParams}
            sel={sel}
            busy={busy}
            updating={updating}
            armed={armed}
            onRestart={restart}
            onFile={pickFile}
            onOnline={findOnline}
          />
        )}
        {tab === "params" && (
          <ParamsTab
            key={paramNode ?? "none"}
            nodes={nodes}
            node={paramNode}
            setNode={setParamNode}
            connected={connected}
            progress={s?.paramRead ?? null}
            session={s?.description ?? ""}
            mavCan={isMavCan(kind)}
            armed={armed}
          />
        )}
        {tab === "inspector" && <InspectorTab connected={connected} nodes={nodes} />}
        {tab === "stats" && <StatsTab connected={connected} nodes={nodes} />}
        {tab === "log" && <LogTab log={s?.log ?? []} nodes={nodes} />}
        {tab === "filter" && isMavCan(kind) && <FilterTab connected={connected} filter={view?.filter ?? null} />}
        {tab === "filter" && !isMavCan(kind) && <div className="param-empty muted">The filter is for MAVLink CAN connections.</div>}
      </div>

      {menu &&
        createPortal(
          <NodeMenu
            x={menu.x}
            y={menu.y}
            node={nodes.find((n) => n.id === menu.node)}
            id={menu.node}
            close={() => setMenu(null)}
            busy={busy || updating}
            armed={armed}
            passthrough={!!pt}
            onParams={() => showParams(menu.node)}
            onRestart={() => restart(menu.node, menu.doc)}
            onFile={() => pickFile(menu.node, menu.doc)}
            onOnline={(beta) => findOnline(menu.node, beta, menu.doc)}
            onPassthrough={(k) => {
              const doc = menu.doc;
              const node = menu.node;
              void run(
                "GPS passthrough",
                async () => {
                  await api.dronecanPassthroughStart(k, k === "gpsTunnel" ? node : null, k === "rtcm" ? 5791 : 5792, 230400);
                  toast(`Passthrough on 127.0.0.1:${k === "rtcm" ? 5791 : 5792}: point u-center (TCP client) there`, { severity: "info", doc });
                },
                doc,
              );
            }}
          />,
          menu.doc.body,
        )}
    </div>
  );
}

function ConnectBar(props: {
  o: Options;
  set: (p: Partial<Options>) => void;
  port: string;
  setPort: (p: string) => void;
  ports: PortInfo[];
  refreshPorts: () => void;
  iface: string;
  setIface: (s: string) => void;
  connected: boolean;
  busy: boolean;
  armed: boolean;
  hasVehicle: boolean;
  onConnect: (doc: Document) => void;
  onDisconnect: (doc: Document) => void;
  checkUpdates: boolean;
  setCheckUpdates: (on: boolean) => void;
}) {
  const { o, set, connected, busy } = props;
  const slcan = o.kind === "slcan";
  const throughAutopilot = slcan && o.slcanBus > 0;
  const needsVehicle = isMavCan(o.kind) || throughAutopilot;
  const lock = connected || busy;
  const canConnect = !busy && !(slcan && !props.port) && !(needsVehicle && !props.hasVehicle);
  const why = slcan && !props.port ? "Pick the serial port" : needsVehicle && !props.hasVehicle ? "Connect the autopilot first (top bar)" : undefined;
  return (
    <div className="param-toolbar">
      <select value={o.kind} disabled={lock} onChange={(e) => set({ kind: e.target.value as CanInterfaceKind })} title="How MCS reaches the CAN bus">
        {KINDS.map((k) => (
          <option key={k} value={k}>
            {KIND_LABEL[k]}
          </option>
        ))}
      </select>
      {slcan && (
        <>
          <select
            value={props.port}
            disabled={lock}
            onChange={(e) => props.setPort(e.target.value)}
            onFocus={props.refreshPorts}
            title="The serial port of the CAN adapter, or of the autopilot"
          >
            <option value="">Port…</option>
            {props.port && !props.ports.some((p) => p.name === props.port) && <option value={props.port}>{props.port} (not present)</option>}
            {props.ports.map((p) => (
              <option key={p.name} value={p.name}>
                {p.name}
                {p.description ? ` · ${p.description}` : ""}
              </option>
            ))}
          </select>
          <select
            value={o.slcanBus}
            disabled={lock}
            onChange={(e) => set({ slcanBus: Number(e.target.value) })}
            title="A CAN adapter, or the autopilot's own USB port switched to SLCAN on one of its CAN buses (MAVLink stops on that port until DroneCAN disconnects)"
          >
            <option value={0}>CAN adapter</option>
            <option value={1}>Autopilot USB, CAN1</option>
            <option value={2}>Autopilot USB, CAN2</option>
          </select>
          {!throughAutopilot && (
            <select
              value={o.baud}
              disabled={lock}
              onChange={(e) => set({ baud: Number(e.target.value) })}
              title="The adapter's serial speed (USB adapters ignore it)"
            >
              {BAUDS.map((b) => (
                <option key={b} value={b}>
                  {b}
                </option>
              ))}
            </select>
          )}
        </>
      )}
      {(o.kind === "mcast1" || o.kind === "mcast2") && (
        <input
          className="dronecan-iface"
          value={props.iface}
          disabled={lock}
          placeholder="Interface IP (default)"
          onChange={(e) => props.setIface(e.target.value)}
          title="The IPv4 address of the network interface to join the multicast group on (empty: the default one)"
        />
      )}
      <label title="MCS's own node id on the bus (1-127): pick one no device uses">
        Node id
        <input
          className="dronecan-num"
          type="number"
          min={1}
          max={127}
          value={o.localNode}
          disabled={lock}
          onChange={(e) => set({ localNode: Math.max(1, Math.min(127, Math.round(Number(e.target.value)) || 127)) })}
        />
      </label>
      <label title="Give node ids to devices that ask for one (dynamic node id allocation). Leave off when the autopilot already does it (it does on its own CAN buses)">
        <input type="checkbox" checked={o.dna} disabled={lock} onChange={(e) => set({ dna: e.target.checked })} /> DNA server
      </label>
      <label title="Record every CAN frame to a .can file in the logs folder (SLCAN text lines)">
        <input type="checkbox" checked={o.log} disabled={lock} onChange={(e) => set({ log: e.target.checked })} /> Log
      </label>
      <span className="sep" />
      {connected ? (
        <button className="danger" onClick={(e) => props.onDisconnect(e.currentTarget.ownerDocument)} disabled={busy} title="Leave the CAN bus">
          <span className="size-stack">
            <span>Disconnect</span>
            <span className="size-hidden" aria-hidden>
              Disconnect
            </span>
          </span>
        </button>
      ) : throughAutopilot ? (
        <ConfirmButton
          confirmId="canSlcan"
          armed={props.armed}
          label="Connect"
          confirmLabel="Switch to SLCAN?"
          className="primary"
          disabled={!canConnect}
          title={why ?? "Switch the autopilot's USB port to SLCAN and connect (MAVLink on it stops until Disconnect)"}
          onConfirm={() => props.onConnect(document)}
        />
      ) : (
        <button
          className="primary"
          onClick={(e) => props.onConnect(e.currentTarget.ownerDocument)}
          disabled={!canConnect}
          title={why ?? "Connect to the CAN bus"}
        >
          <span className="size-stack">
            <span>Connect</span>
            <span className="size-hidden" aria-hidden>
              Disconnect
            </span>
          </span>
        </button>
      )}
      <span className="grow" />
      <label title="Look for newer published firmware for each node (ArduPilot's firmware list, downloaded once a day)">
        <input type="checkbox" checked={props.checkUpdates} onChange={(e) => props.setCheckUpdates(e.target.checked)} /> Check for updates
      </label>
    </div>
  );
}

function NodesTab(props: {
  nodes: CanNode[];
  connected: boolean;
  selected: number | null;
  onSelect: (id: number) => void;
  onMenu: (e: React.MouseEvent, id: number) => void;
  onParams: (id: number) => void;
  sel: CanNode | null;
  busy: boolean;
  updating: boolean;
  armed: boolean;
  onRestart: (id: number, doc: Document) => void;
  onFile: (id: number, doc: Document) => void;
  onOnline: (id: number, beta: boolean, doc: Document) => void;
}) {
  const { sel } = props;
  const off = !props.connected || !sel || props.busy;
  return (
    <div className="dronecan-col">
      <div className="param-toolbar">
        <button onClick={() => sel && props.onParams(sel.id)} disabled={off} title="Read and edit the selected node's parameters">
          Parameters
        </button>
        <ConfirmButton
          key={sel?.id ?? 0}
          confirmId="canRestart"
          armed={props.armed}
          label="Restart"
          confirmLabel="Restart it?"
          className="danger"
          disabled={off}
          title="Restart the selected node"
          onConfirm={() => sel && props.onRestart(sel.id, document)}
        />
        <span className="sep" />
        <button
          onClick={(e) => sel && props.onFile(sel.id, e.currentTarget.ownerDocument)}
          disabled={off || props.updating}
          title="Update the selected node from a .bin or .apj file"
        >
          Update from file…
        </button>
        <button
          onClick={(e) => sel && props.onOnline(sel.id, false, e.currentTarget.ownerDocument)}
          disabled={off || props.updating || !sel?.name}
          title="Update the selected node with its latest published firmware"
        >
          Update
        </button>
        <button
          onClick={(e) => sel && props.onOnline(sel.id, true, e.currentTarget.ownerDocument)}
          disabled={off || props.updating || !sel?.name}
          title="Update the selected node with its latest published beta"
        >
          Update beta
        </button>
        <span className="grow" />
        <span className="muted">Right-click a node for more</span>
      </div>
      <div className="ftp-scroll">
        <table className="ftp-table dronecan-table">
          <thead>
            <tr>
              <th className="num">ID</th>
              <th>Name</th>
              <th>Mode</th>
              <th>Health</th>
              <th className="num">Uptime</th>
              <th>HW</th>
              <th>SW</th>
              <th>SW CRC</th>
              <th className="num">Vendor</th>
              <th>Unique id</th>
              <th>Update</th>
            </tr>
          </thead>
          <tbody>
            {props.nodes.map((n) => (
              <tr
                key={n.id}
                className={`${props.selected === n.id ? "selected" : ""} ${n.online ? "" : "offline"}`}
                onMouseDown={(e) => e.button === 0 && props.onSelect(n.id)}
                onDoubleClick={() => props.onParams(n.id)}
                onContextMenu={(e) => props.onMenu(e, n.id)}
                title={n.online ? undefined : "Not heard for more than 3 s"}
              >
                <td className="num">{n.id}</td>
                <td>{n.name ?? <span className="muted">asking…</span>}</td>
                <td>
                  {n.online ? MODE_LABEL[n.mode] : "Offline"}
                  {n.subMode ? <span className="muted"> ({n.subMode})</span> : null}
                </td>
                <td className={HEALTH_CLASS[n.health]}>{HEALTH_LABEL[n.health]}</td>
                <td className="num">{uptimeText(n.uptimeSec)}</td>
                <td>{n.hwVersion ?? ""}</td>
                <td>{n.swVersion ?? ""}</td>
                <td className="mono">{n.swCrc ?? ""}</td>
                <td className="num">{n.vendorCode || ""}</td>
                <td className="mono" title={n.uniqueId ?? undefined}>
                  {n.uniqueId ?? ""}
                </td>
                <td className="ok-text">{n.updateAvailable ?? ""}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {props.nodes.length === 0 && (
          <div className="param-empty muted">{props.connected ? "No nodes heard yet." : "Connect to see the nodes on the bus."}</div>
        )}
      </div>
    </div>
  );
}

function NodeMenu(props: {
  x: number;
  y: number;
  node: CanNode | undefined;
  id: number;
  close: () => void;
  busy: boolean;
  armed: boolean;
  passthrough: boolean;
  onParams: () => void;
  onRestart: () => void;
  onFile: () => void;
  onOnline: (beta: boolean) => void;
  onPassthrough: (k: CanPassthroughKind) => void;
}) {
  const item = (label: string, onClick: () => void, disabled = false, title?: string) => (
    <button
      disabled={disabled}
      title={title}
      onClick={() => {
        props.close();
        onClick();
      }}
    >
      {label}
    </button>
  );
  return (
    <div className="context-menu ftp-menu" style={{ left: props.x, top: props.y }} onContextMenu={(e) => e.preventDefault()}>
      <div className="menu-coords">{nodeLabel(props.node, props.id)}</div>
      {item("Parameters", props.onParams)}
      <hr />
      {item("Update from file…", props.onFile, props.busy)}
      {item("Update (latest published)", () => props.onOnline(false), props.busy || !props.node?.name)}
      {item("Update beta", () => props.onOnline(true), props.busy || !props.node?.name)}
      <hr />
      {item(
        "GPS: inject RTCM (TCP 5791)",
        () => props.onPassthrough("rtcm"),
        props.passthrough,
        "RTCM corrections sent to TCP 127.0.0.1:5791 go to the GPS on the bus (Here3)",
      )}
      {item(
        "GPS: u-center tunnel (TCP 5792)",
        () => props.onPassthrough("gpsTunnel"),
        props.passthrough,
        "u-center talks to this node's GPS through TCP 127.0.0.1:5792 (Here3+ / Here4, tunnel.Targetted)",
      )}
      <hr />
      <ConfirmButton
        confirmId="canRestart"
        armed={props.armed}
        keepSize={false}
        label="Restart"
        confirmLabel="Restart it? Click again"
        className="danger-text"
        title="Restart this node"
        onConfirm={() => {
          props.close();
          props.onRestart();
        }}
      />
    </div>
  );
}

// ---------------------------------------------------------------- Parameters

/** Parameters read (and edits not yet written) per node, kept while the page is open in this
 *  session so switching tabs never reads them again. Cleared on a new connection. */
const kept = new Map<number, { params: CanParam[]; pending: Map<string, CanParamValue> }>();
let keptFor = "";

function ParamsTab(props: {
  nodes: CanNode[];
  node: number | null;
  setNode: (n: number | null) => void;
  connected: boolean;
  progress: { node: number; done: number } | null;
  mavCan: boolean;
  armed: boolean;
  /** The session's description: a new connection forgets what was read on the last one. */
  session: string;
}) {
  const { node } = props;
  if (keptFor !== props.session) {
    kept.clear();
    keptFor = props.session;
  }
  const [params, setParams] = useState<CanParam[]>(() => (node !== null && kept.get(node)?.params) || []);
  const [pending, setPending] = useState<Map<string, CanParamValue>>(() => (node !== null && kept.get(node)?.pending) || new Map());
  useEffect(() => {
    if (node !== null && params.length) kept.set(node, { params, pending });
  }, [node, params, pending]);
  const [busy, setBusy] = useState<"reading" | "writing" | null>(null);
  const [writeDone, setWriteDone] = useState<[number, number] | null>(null);
  const [search, setSearch] = useState("");
  const [onlyModified, setOnlyModified] = useState(false);
  const [onlyNonDefault, setOnlyNonDefault] = useState(false);
  const [compare, setCompare] = useState<CompareRow[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const pageRef = useRef<HTMLDivElement>(null);
  const doc = () => pageRef.current?.ownerDocument ?? document;
  const nodeInfo = props.nodes.find((n) => n.id === node);
  const label = node === null ? "" : nodeLabel(nodeInfo, node);
  const off = !props.connected || node === null || busy !== null;

  /** Over MAVLink CAN, a flying vehicle's link is shared: ask first. */
  const okWhileArmed = async (what: string) =>
    !(props.mavCan && props.armed) ||
    (await ask(`The vehicle is armed and MAVLink CAN shares its link. ${what} anyway?`, { title: "DroneCAN", kind: "warning" }));

  const read = async () => {
    if (node === null || !(await okWhileArmed(`Read every parameter of ${label}`))) return;
    setBusy("reading");
    try {
      const p = await api.dronecanParamsRead(node);
      setParams(p);
      setPending(new Map());
      if (!p.length) toast(`${label} has no parameters`, { severity: "warn", doc: doc() });
    } catch (e) {
      toast(`Reading ${label}'s parameters: ${errText(e)}`, { doc: doc() });
    } finally {
      setBusy(null);
    }
  };
  // Read when a node is picked (the user asked for its parameters), unless already read.
  useEffect(() => {
    if (node !== null && props.connected && !kept.has(node)) void read();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const edit = (name: string, v: CanParamValue) => {
    const p = params.find((x) => x.name === name);
    const next = new Map(pending);
    if (p && sameValue(p.value, v)) next.delete(name);
    else next.set(name, v);
    setPending(next);
  };

  const write = async () => {
    if (node === null || !pending.size || !(await okWhileArmed(`Write ${pending.size} parameter(s) to ${label}`))) return;
    setBusy("writing");
    const names = writeOrder([...pending.keys()]);
    const failed: string[] = [];
    let wrote = 0;
    let next = params;
    const left = new Map(pending);
    try {
      for (const name of names) {
        setWriteDone([wrote, names.length]);
        const want = pending.get(name)!;
        try {
          const got = await api.dronecanParamSet(node, name, want);
          next = next.map((p) => (p.name === name ? got : p));
          if (sameValue(got.value, want)) {
            left.delete(name);
            wrote++;
          } else failed.push(`${name} (the node kept ${valueText(got.value)})`);
        } catch (e) {
          failed.push(`${name} (${errText(e)})`);
        }
      }
      setParams(next);
      setPending(left);
      if (wrote) {
        // Kept by the node only once saved (Mission Planner saves after every write too).
        try {
          await api.dronecanParamOpcode(node, "save");
        } catch (e) {
          failed.push(`saving to flash (${errText(e)})`);
        }
      }
      if (failed.length) toast(`${label}: wrote ${wrote} of ${names.length}. Not written: ${failed.join(", ")}`, { doc: doc() });
      else toast(`${label}: wrote ${wrote} parameter${wrote === 1 ? "" : "s"} and saved them`, { severity: "info", doc: doc() });
      // A changed *ENABLE* can add parameters: read them again.
      if (wrote && names.some((n) => /ENABLE/i.test(n) && !left.has(n))) {
        const p = await api.dronecanParamsRead(node);
        setParams(p);
      }
    } catch (e) {
      toast(`${label}: ${errText(e)}`, { doc: doc() });
    } finally {
      setBusy(null);
      setWriteDone(null);
    }
  };

  const opcode = async (op: "save" | "erase") => {
    if (node === null) return;
    try {
      await api.dronecanParamOpcode(node, op);
      toast(op === "save" ? `${label}: parameters saved to flash` : `${label}: parameters erased; restart it to get the defaults`, {
        severity: "info",
        doc: doc(),
      });
    } catch (e) {
      toast(`${label}: ${errText(e)}`, { doc: doc() });
    }
  };

  const loadFile = async () => {
    const path = await open({ filters: PARAM_FILTERS, multiple: false, directory: false });
    if (typeof path !== "string") return;
    try {
      const r = fromFile(params, await api.paramsLoadFile(path));
      setPending(new Map([...pending, ...r.edits]));
      const notes = [`${r.edits.size} value${r.edits.size === 1 ? "" : "s"} differ and are ready to write (highlighted)`];
      if (r.unknown.length) notes.push(`not on this node: ${r.unknown.slice(0, 12).join(", ")}${r.unknown.length > 12 ? " …" : ""}`);
      toast(notes.join("; "), { severity: r.unknown.length ? "warn" : "info", doc: doc() });
    } catch (e) {
      toast(`Load from file: ${errText(e)}`, { doc: doc() });
    }
  };
  const saveFile = async () => {
    const base = (nodeInfo?.name ?? `node${node}`).replace(/[^\w.-]+/g, "_");
    const path = await save({ filters: PARAM_FILTERS, defaultPath: `${base}.param` });
    if (!path) return;
    try {
      await api.paramsSaveFile(path, toFile(params, pending));
      toast(`Saved ${label}'s parameters`, { severity: "info", doc: doc() });
    } catch (e) {
      toast(`Save to file: ${errText(e)}`, { doc: doc() });
    }
  };
  const compareFile = async () => {
    const path = await open({ filters: PARAM_FILTERS, multiple: false, directory: false });
    if (typeof path !== "string") return;
    try {
      const entries = await api.paramsLoadFile(path);
      const byName = new Map(params.map((p) => [p.name, p]));
      const rows: CompareRow[] = [];
      for (const [name, file] of entries) {
        const p = byName.get(name);
        const cur = p ? valueNumber(pending.get(name) ?? p.value) : null;
        if (cur === null || Math.abs(cur - file) > 1e-6 * Math.max(1, Math.abs(file))) rows.push({ name, current: cur, file });
      }
      setCompare(rows);
    } catch (e) {
      toast(`Compare: ${errText(e)}`, { doc: doc() });
    }
  };

  const rows = useMemo(() => {
    const q = search.trim().toLowerCase();
    return params.filter(
      (p) =>
        (!q || p.name.toLowerCase().includes(q)) &&
        (!onlyModified || pending.has(p.name)) &&
        (!onlyNonDefault || (p.default.type !== "empty" && !sameValue(p.value, p.default))),
    );
  }, [params, pending, search, onlyModified, onlyNonDefault]);

  const reading = busy === "reading";
  return (
    <div className="dronecan-col" ref={pageRef}>
      <div className="param-toolbar">
        <select
          value={node ?? ""}
          onChange={(e) => props.setNode(e.target.value === "" ? null : Number(e.target.value))}
          title="The node whose parameters are shown"
        >
          <option value="">Node…</option>
          {node !== null && !props.nodes.some((n) => n.id === node) && <option value={node}>Node {node} (gone)</option>}
          {props.nodes.map((n) => (
            <option key={n.id} value={n.id}>
              {nodeLabel(n, n.id)}
            </option>
          ))}
        </select>
        <button onClick={() => void read()} disabled={off} title="Read every parameter of the node">
          ⟳ Refresh
        </button>
        <button
          className="primary"
          onClick={() => void write()}
          disabled={off || !pending.size}
          title="Write the highlighted changes (ENABLE parameters last), then save them to the node's flash"
        >
          <span className="size-stack">
            <span>{writeDone ? `Writing ${writeDone[0]} / ${writeDone[1]}` : `⇪ Write${pending.size ? ` (${pending.size})` : ""}`}</span>
            <span className="size-hidden" aria-hidden>
              Writing 888 / 888
            </span>
          </span>
        </button>
        <button onClick={() => setPending(new Map())} disabled={!pending.size || busy !== null} title="Forget all unwritten changes">
          Discard
        </button>
        <span className="sep" />
        <button onClick={() => void loadFile()} disabled={busy !== null || !params.length} title="Load a .param file: its values become changes to write">
          Load from file
        </button>
        <button
          onClick={() => void saveFile()}
          disabled={busy !== null || !params.length}
          title="Save the shown values to a .param file (text parameters are left out)"
        >
          Save to file
        </button>
        <button onClick={() => void compareFile()} disabled={busy !== null || !params.length} title="Compare with a .param file and pick values to take">
          Compare
        </button>
        <span className="sep" />
        <button onClick={() => void opcode("save")} disabled={off} title="Save the node's parameters to its flash (Write does this too)">
          Commit to flash
        </button>
        <ConfirmButton
          key={node ?? 0}
          confirmId="canParamsReset"
          armed={props.armed}
          label="Reset to defaults"
          confirmLabel="Erase them?"
          className="danger"
          disabled={off}
          title="Erase the node's saved parameters: it starts with its defaults after a restart"
          onConfirm={() => void opcode("erase")}
        />
        <span className="sep" />
        <input className="param-search dronecan-search" placeholder="Search names…" value={search} onChange={(e) => setSearch(e.target.value)} />
        <label title="Only parameters with unwritten changes">
          <input type="checkbox" checked={onlyModified} onChange={(e) => setOnlyModified(e.target.checked)} /> Modified
        </label>
        <label title="Only parameters that differ from the node's default">
          <input type="checkbox" checked={onlyNonDefault} onChange={(e) => setOnlyNonDefault(e.target.checked)} /> Non-default
        </label>
      </div>
      <div className="param-status">
        {reading ? (
          <span className="param-progress">
            Reading {label}… {props.progress?.node === node ? `${props.progress.done} parameters` : ""}
            <button className="ftp-cancel" onClick={() => void api.dronecanParamsCancel()}>
              Cancel
            </button>
          </span>
        ) : params.length ? (
          <span>
            {params.length} parameters of {label}
            {search || onlyModified || onlyNonDefault ? ` · ${rows.length} shown` : ""}
          </span>
        ) : (
          <span className="muted">
            {node === null ? "Pick a node (or double-click one on the Nodes tab)." : props.connected ? "Refresh to read its parameters." : "Not connected."}
          </span>
        )}
      </div>
      <div className="ftp-scroll">
        <table className="ftp-table dronecan-params">
          <thead>
            <tr>
              <th>Name</th>
              <th>Value</th>
              <th className="num">Default</th>
              <th className="num">Min</th>
              <th className="num">Max</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((p) => {
              const v = pending.get(p.name) ?? p.value;
              const changed = pending.has(p.name);
              return (
                <tr
                  key={p.name}
                  className={`${changed ? "pending" : ""} ${selected === p.name ? "selected" : ""} ${outOfRange(p, v) ? "out-of-range" : ""}`}
                  onMouseDown={() => setSelected(p.name)}
                >
                  <td className="mono">{p.name}</td>
                  <td className="dronecan-value">
                    <ParamValueEditor param={p} value={v} onChange={(nv) => edit(p.name, nv)} />
                  </td>
                  <td className={`num ${p.default.type !== "empty" && !sameValue(p.value, p.default) ? "non-default" : "muted"}`}>{valueText(p.default)}</td>
                  <td className="num muted">{p.min ?? ""}</td>
                  <td className="num muted">{p.max ?? ""}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {compare && (
        <CompareDialog
          rows={compare}
          missing="not on node"
          onClose={() => setCompare(null)}
          onTake={(taken) => {
            const next = new Map(pending);
            for (const r of fromFile(
              params,
              taken.map((t) => [t.name, t.file]),
            ).edits)
              next.set(r[0], r[1]);
            setPending(next);
          }}
        />
      )}
    </div>
  );
}

function ParamValueEditor({ param, value, onChange }: { param: CanParam; value: CanParamValue; onChange: (v: CanParamValue) => void }) {
  switch (value.type) {
    case "integer":
    case "real": {
      const integer = value.type === "integer";
      return (
        <ValueInput
          value={value.value}
          integer={integer}
          readOnly={false}
          title={param.min !== null || param.max !== null ? `${param.min ?? "…"} … ${param.max ?? "…"}` : undefined}
          onCommit={(n) => onChange(integer ? { type: "integer", value: Math.round(n) } : { type: "real", value: n })}
        />
      );
    }
    case "boolean":
      return <input type="checkbox" checked={value.value} onChange={(e) => onChange({ type: "boolean", value: e.target.checked })} />;
    case "string":
      return <TextValue value={value.value} onCommit={(t) => onChange({ type: "string", value: t })} />;
    case "empty":
      return <span className="muted">(empty)</span>;
  }
}

function TextValue({ value, onCommit }: { value: string; onCommit: (t: string) => void }) {
  const [text, setText] = useState<string | null>(null);
  return (
    <input
      className="param-value"
      value={text ?? value}
      spellCheck={false}
      onFocus={() => setText(value)}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => {
        if (text !== null && text !== value) onCommit(text);
        setText(null);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          setText(value);
          e.currentTarget.blur();
        }
      }}
    />
  );
}

// ---------------------------------------------------------------- Inspector

/** A field of the selected message to graph, by its path of names. */
type Sample = [number, number];
const GRAPH_SECONDS = 60;

function InspectorTab({ connected, nodes }: { connected: boolean; nodes: CanNode[] }) {
  const [entries, setEntries] = useState<CanMessageEntry[]>([]);
  const [pick, setPick] = useState<CanMessageEntry | null>(null);
  const [data, setData] = useState<CanInspect | null>(null);
  const [graph, setGraph] = useState<string | null>(null);
  const samples = useRef<Sample[]>([]);
  const [, redraw] = useState(0);
  useEffect(() => {
    let alive = true;
    const poll = () =>
      api
        .dronecanInspector()
        .then((e) => alive && setEntries(e))
        .catch(() => {});
    poll();
    const id = setInterval(poll, 1000);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);
  const pickKey = pick ? `${pick.node}/${pick.typeName}/${pick.kind}` : "";
  useEffect(() => {
    setData(null);
    setGraph(null);
    samples.current = [];
    if (!pick) return;
    let alive = true;
    const poll = () =>
      api
        .dronecanInspect(pick.node, pick.typeName, pick.kind)
        .then((d) => {
          if (!alive) return;
          setData(d);
        })
        .catch(() => {});
    poll();
    const id = setInterval(poll, 250);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, [pickKey]); // eslint-disable-line react-hooks/exhaustive-deps
  // Graph samples: the field's value at each poll.
  useEffect(() => {
    if (!graph || !data) return;
    const n = fieldAt(data.fields, graph.split("/"))?.number;
    if (n === null || n === undefined) return;
    const now = performance.now() / 1000;
    samples.current = [...samples.current.filter(([t]) => t > now - GRAPH_SECONDS), [now, n]];
    redraw((x) => x + 1);
  }, [data, graph]);

  const byNode = useMemo(() => {
    const m = new Map<number, CanMessageEntry[]>();
    for (const e of entries) m.set(e.node, [...(m.get(e.node) ?? []), e]);
    return [...m.entries()].sort((a, b) => a[0] - b[0]);
  }, [entries]);

  return (
    <div className="dronecan-split">
      <div className="dronecan-list">
        {byNode.map(([node, list]) => (
          <div key={node}>
            <div className="tree-row dronecan-node-row">
              {nodeLabel(
                nodes.find((n) => n.id === node),
                node,
              )}
            </div>
            {list.map((e) => {
              const key = `${e.node}/${e.typeName}/${e.kind}`;
              return (
                <div
                  key={key}
                  className={`tree-row ${key === pickKey ? "active" : ""}`}
                  onClick={() => setPick(e)}
                  title={`id ${e.typeId}${e.peer !== null ? `, with node ${e.peer}` : ""}`}
                >
                  <span className="tree-label">
                    {e.typeName}
                    {e.kind !== "message" ? <span className="muted"> {e.kind}</span> : null}
                  </span>
                  <span className="tree-count">{e.hz >= 0.05 ? `${e.hz.toFixed(e.hz < 10 ? 1 : 0)} Hz` : e.count}</span>
                </div>
              );
            })}
          </div>
        ))}
        {entries.length === 0 && <div className="param-empty muted">{connected ? "Nothing heard yet." : "Connect to see the bus."}</div>}
      </div>
      <div className="dronecan-detail">
        {pick ? (
          <>
            <div className="ftp-view-head">
              <b>{pick.typeName}</b>
              <span className="muted">
                from{" "}
                {nodeLabel(
                  nodes.find((n) => n.id === pick.node),
                  pick.node,
                )}{" "}
                · {pick.count} heard
              </span>
              <span className="grow" />
              {graph && (
                <button onClick={() => setGraph(null)} title="Stop graphing">
                  Close graph
                </button>
              )}
            </div>
            <div className="dronecan-fields">
              {data?.fields.map((f) => (
                <FieldRow
                  key={f.name}
                  f={f}
                  path={f.name}
                  depth={0}
                  graph={graph}
                  onGraph={(p) => {
                    samples.current = [];
                    setGraph(p);
                  }}
                />
              ))}
              {!data && <div className="muted">Waiting…</div>}
            </div>
            {graph && <MiniGraph samples={samples.current} label={graph.replace(/\//g, ".")} />}
            <div className="dronecan-recent">
              <div className="muted">Recent ({data?.recent.length ?? 0})</div>
              <pre>{[...(data?.recent ?? [])].reverse().join("\n")}</pre>
            </div>
          </>
        ) : (
          <div className="param-empty muted">Pick a message on the left to see its fields.</div>
        )}
      </div>
    </div>
  );
}

function fieldAt(fields: InspectField[], path: string[]): InspectField | undefined {
  const f = fields.find((x) => x.name === path[0]);
  return path.length <= 1 || !f ? f : fieldAt(f.children, path.slice(1));
}

function FieldRow({ f, path, depth, graph, onGraph }: { f: InspectField; path: string; depth: number; graph: string | null; onGraph: (p: string) => void }) {
  return (
    <>
      <div className="dronecan-field" style={{ paddingLeft: 8 + depth * 14 }}>
        <span className="mono">{f.name}</span>
        <span className="dronecan-field-value">{f.value ?? ""}</span>
        {f.number !== null && (
          <button className={`dronecan-graph-btn ${graph === path ? "on" : ""}`} onClick={() => onGraph(path)} title="Graph this field">
            📈
          </button>
        )}
      </div>
      {f.children.map((c) => (
        <FieldRow key={c.name} f={c} path={`${path}/${c.name}`} depth={depth + 1} graph={graph} onGraph={onGraph} />
      ))}
    </>
  );
}

function MiniGraph({ samples, label }: { samples: Sample[]; label: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const color = useLineColors()[0];
  useEffect(() => {
    const c = ref.current;
    if (!c) return;
    const dpr = c.ownerDocument.defaultView?.devicePixelRatio ?? 1;
    const w = c.clientWidth,
      h = c.clientHeight;
    c.width = w * dpr;
    c.height = h * dpr;
    const g = c.getContext("2d");
    if (!g) return;
    g.scale(dpr, dpr);
    g.clearRect(0, 0, w, h);
    const css = getComputedStyle(c);
    const muted = css.getPropertyValue("--text-muted").trim() || "#999";
    const line = css.getPropertyValue("--row-line").trim() || "#333";
    if (!samples.length) return;
    let lo = Math.min(...samples.map((s) => s[1])),
      hi = Math.max(...samples.map((s) => s[1]));
    if (hi === lo) {
      hi += 1;
      lo -= 1;
    }
    const left = 56,
      top = 6,
      bottom = 6;
    const now = samples[samples.length - 1][0];
    const x = (t: number) => left + ((t - (now - GRAPH_SECONDS)) / GRAPH_SECONDS) * (w - left - 6);
    const y = (v: number) => top + (1 - (v - lo) / (hi - lo)) * (h - top - bottom);
    g.strokeStyle = line;
    g.fillStyle = muted;
    g.font = "11px Segoe UI, sans-serif";
    for (const v of [hi, (hi + lo) / 2, lo]) {
      g.beginPath();
      g.moveTo(left, y(v));
      g.lineTo(w, y(v));
      g.stroke();
      g.fillText(String(Number(v.toPrecision(5))), 4, y(v) + 4);
    }
    g.strokeStyle = color;
    g.lineWidth = 1.5;
    g.beginPath();
    samples.forEach(([t, v], i) => (i ? g.lineTo(x(t), y(v)) : g.moveTo(x(t), y(v))));
    g.stroke();
  });
  const last = samples.length ? samples[samples.length - 1][1] : null;
  return (
    <div className="dronecan-graph">
      <div className="muted">
        {label}
        {last !== null ? ` = ${Number(last.toPrecision(7))}` : ""} · last {GRAPH_SECONDS} s
      </div>
      <canvas ref={ref} />
    </div>
  );
}

// ---------------------------------------------------------------- Stats, log, filter

function StatsTab({ connected, nodes }: { connected: boolean; nodes: CanNode[] }) {
  const [rows, setRows] = useState<CanStatsRow[]>([]);
  useEffect(() => {
    let alive = true;
    const poll = () =>
      api
        .dronecanStats()
        .then((r) => alive && setRows(r))
        .catch(() => {});
    poll();
    const id = setInterval(poll, 1000);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);
  // One table per kind (CanStats, Stats): a row per node / interface, a column per counter.
  const kinds = [...new Set(rows.map((r) => r.kind))].sort();
  return (
    <div className="ftp-scroll dronecan-stats">
      {kinds.map((k) => {
        const list = rows.filter((r) => r.kind === k);
        const cols = [...new Set(list.flatMap((r) => r.fields.map(([n]) => n)))];
        return (
          <div key={k}>
            <h4>dronecan.protocol.{k}</h4>
            <table className="ftp-table">
              <thead>
                <tr>
                  <th>Node</th>
                  {k === "CanStats" && <th>Interface</th>}
                  {cols.map((c) => (
                    <th key={c}>{c}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {list.map((r) => (
                  <tr key={`${r.node}-${r.interface ?? ""}`}>
                    <td>
                      {nodeLabel(
                        nodes.find((n) => n.id === r.node),
                        r.node,
                      )}
                    </td>
                    {k === "CanStats" && <td className="num">{r.interface ?? ""}</td>}
                    {cols.map((c) => (
                      <td key={c} className="num">
                        {r.fields.find(([n]) => n === c)?.[1] ?? ""}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );
      })}
      {rows.length === 0 && (
        <div className="param-empty muted">
          {connected
            ? "No node has sent dronecan.protocol.CanStats or Stats yet (ArduPilot peripherals send them every few seconds)."
            : "Connect to see the bus counters."}
        </div>
      )}
    </div>
  );
}

function LogTab({ log, nodes }: { log: CanLogEntry[]; nodes: CanNode[] }) {
  const [clearedAt, setClearedAt] = useState(-1);
  const shown = log.filter((e) => e.at > clearedAt);
  return (
    <div className="dronecan-col">
      <div className="param-toolbar">
        <button onClick={() => setClearedAt(log[0]?.at ?? clearedAt)} disabled={!shown.length} title="Hide the messages shown so far">
          Clear
        </button>
        <button
          onClick={() => void navigator.clipboard?.writeText(shown.map((e) => `${e.at.toFixed(1)}\t${e.node}\t${e.level}\t${e.source}\t${e.text}`).join("\n"))}
          disabled={!shown.length}
          title="Copy the messages as text"
        >
          Copy
        </button>
        <span className="muted">The last 100 messages, newest first</span>
      </div>
      <div className="ftp-scroll">
        <table className="ftp-table dronecan-log">
          <thead>
            <tr>
              <th className="num">Time (s)</th>
              <th>Node</th>
              <th>Level</th>
              <th>Source</th>
              <th>Text</th>
            </tr>
          </thead>
          <tbody>
            {shown.map((e, i) => (
              <tr key={`${e.at}-${i}`}>
                <td className="num">{e.at.toFixed(1)}</td>
                <td>
                  {nodeLabel(
                    nodes.find((n) => n.id === e.node),
                    e.node,
                  )}
                </td>
                <td className={e.level === "error" ? "bad-text" : e.level === "warning" ? "warn-text" : ""}>{e.level}</td>
                <td>{e.source}</td>
                <td className="dronecan-log-text">{e.text}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {!shown.length && <div className="param-empty muted">No messages.</div>}
      </div>
    </div>
  );
}

function FilterTab({ connected, filter }: { connected: boolean; filter: number[] | null }) {
  const [types, setTypes] = useState<CanTypeInfo[]>([]);
  const [chosen, setChosen] = useState<Set<number>>(() => new Set(filter ?? []));
  const [search, setSearch] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(
    () =>
      void api
        .dronecanMessageTypes()
        .then(setTypes)
        .catch(() => {}),
    [],
  );
  const q = search.trim().toLowerCase();
  const shown = types.filter((t) => !t.service && (!q || t.name.toLowerCase().includes(q)));
  const apply = async (ids: number[] | null, doc: Document) => {
    setBusy(true);
    try {
      await api.dronecanSetFilter(ids);
      toast(ids ? `The autopilot now forwards ${ids.length} message type${ids.length === 1 ? "" : "s"}` : "The autopilot now forwards everything", {
        severity: "info",
        doc,
      });
    } catch (e) {
      toast(`Filter: ${errText(e)}`, { doc });
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="dronecan-col">
      <div className="param-toolbar">
        <button
          className="primary"
          disabled={!connected || busy || !chosen.size}
          onClick={(e) =>
            void apply(
              [...chosen].sort((a, b) => a - b),
              e.currentTarget.ownerDocument,
            )
          }
          title="Forward only the ticked message types (and service calls), to save link bandwidth"
        >
          Forward ticked only
        </button>
        <button
          disabled={!connected || busy}
          onClick={(e) => {
            setChosen(new Set());
            void apply(null, e.currentTarget.ownerDocument);
          }}
          title="Forward every frame"
        >
          Forward everything
        </button>
        <span className="sep" />
        <input className="param-search" placeholder="Search message types…" value={search} onChange={(e) => setSearch(e.target.value)} />
        <span className="muted">{filter ? `Filter on: ${filter.length} type${filter.length === 1 ? "" : "s"}` : "No filter: everything is forwarded"}</span>
      </div>
      <div className="ftp-scroll dronecan-filter">
        {shown.map((t) => (
          <label key={t.name}>
            <input
              type="checkbox"
              checked={chosen.has(t.id)}
              onChange={() => {
                const next = new Set(chosen);
                if (next.has(t.id)) next.delete(t.id);
                else next.add(t.id);
                setChosen(next);
              }}
            />
            <span className="mono">{t.name}</span>
            <span className="muted">{t.id}</span>
          </label>
        ))}
      </div>
    </div>
  );
}
