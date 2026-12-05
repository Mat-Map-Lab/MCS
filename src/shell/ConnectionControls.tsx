// Top-right connection controls, Mission Planner style: port, baud, CONNECT.
import { useEffect, useState } from "react";
import { api } from "../core/api";
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { componentLabel, linkStore, logMessage, selectComponent, selectedComponentStore, snapshotStore } from "../core/telemetry";
import { PULL_ON_CONNECT_KEY } from "../config/paramStore";
import type { LinkConfig, PortInfo } from "../core/types";

const BAUDS = [9600, 19200, 38400, 57600, 111100, 115200, 230400, 460800, 500000, 921600, 1500000];
const NET = ["UDP", "UDPCl", "TCP"];

export function ConnectionControls() {
  const link = useStore(linkStore);
  const snap = useThrottledStore(snapshotStore, 500);
  const picked = useStore(selectedComponentStore);
  const [ports, setPorts] = useState<PortInfo[]>([]);
  const [port, setPort] = useSetting("conn.port", "UDP");
  const [baud, setBaud] = useSetting("conn.baud", 57600);
  const [udpPort, setUdpPort] = useSetting("conn.udpPort", 14550);
  const [host, setHost] = useSetting("conn.host", "127.0.0.1");
  const [tcpPort, setTcpPort] = useSetting("conn.tcpPort", 5760);
  const [pullParams, setPullParams] = useSetting(PULL_ON_CONNECT_KEY, true);
  const [busy, setBusy] = useState(false);

  const refreshPorts = () => api.listPorts().then(setPorts).catch(() => setPorts([]));
  useEffect(() => {
    refreshPorts();
  }, []);

  const isSerial = !NET.includes(port);

  const config = (): LinkConfig => {
    switch (port) {
      case "UDP": return { kind: "udpIn", port: udpPort };
      case "UDPCl": return { kind: "udpOut", host, port: udpPort };
      case "TCP": return { kind: "tcpOut", host, port: tcpPort };
      default: return { kind: "serial", port, baud };
    }
  };

  const toggle = async () => {
    setBusy(true);
    try {
      if (link.connected) await api.disconnect();
      else await api.connect(config());
    } catch (e) {
      logMessage(`Connect failed: ${e}`, 3);
      alertLater(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="conn">
      {/* Always there (fixed width), so the bar doesn't shift when a link opens. */}
      <select
        className="conn-vehicle"
        value={picked ? `${picked.sysid}:${picked.compid}` : ""}
        onChange={(e) => {
          const [sysid, compid] = e.target.value.split(":").map(Number);
          selectComponent({ sysid, compid });
        }}
        disabled={!snap.components.length}
        title={
          "Vehicle / component on this link (system id - type). Picking one shows its vehicle on the HUD and panels, " +
          "and CONFIG reads and writes its parameters (an ADS-B receiver, a MAVLink radio such as mLRS…). " +
          "Flight commands always go to the vehicle's autopilot."
        }
      >
        {!picked && <option value="">{snap.components.length ? "Pick a vehicle" : "No vehicle"}</option>}
        {snap.components.map((c) => (
          <option key={`${c.sysid}:${c.compid}`} value={`${c.sysid}:${c.compid}`} title={`System ${c.sysid}, component ${c.compid}`}>
            {componentLabel(c)}
          </option>
        ))}
      </select>
      <div className="conn-stack">
        <div className="conn-fields">
          <select
            className={`conn-port${isSerial ? " serial" : ""}`}
            value={port}
            onChange={(e) => setPort(e.target.value)}
            onFocus={refreshPorts}
            disabled={link.connected}
            title={isSerial ? "Serial port" : "Protocol (or a serial port)"}
          >
            {NET.map((n) => <option key={n} value={n}>{n}</option>)}
            {ports.map((p) => (
              <option key={p.name} value={p.name}>{p.name}{p.description ? ` ${p.description}` : ""}</option>
            ))}
            {isSerial && !ports.some((p) => p.name === port) && <option value={port}>{port} (not found)</option>}
          </select>
          {isSerial ? (
            <select className="conn-baud" value={baud} onChange={(e) => setBaud(Number(e.target.value))} disabled={link.connected} title="Baud rate">
              {BAUDS.map((b) => <option key={b} value={b}>{b}</option>)}
            </select>
          ) : (
            <>
              {port !== "UDP" && (
                <input className="conn-host" value={host} onChange={(e) => setHost(e.target.value)} disabled={link.connected} title="Host" />
              )}
              <input
                className="conn-portnum"
                type="number"
                value={port === "TCP" ? tcpPort : udpPort}
                onChange={(e) => (port === "TCP" ? setTcpPort : setUdpPort)(Number(e.target.value))}
                disabled={link.connected}
                title={port === "UDP" ? "Listen port" : "Port"}
              />
            </>
          )}
        </div>
        <label
          className="conn-option"
          title="Read every parameter from the vehicle when MCS connects (waits until it disarms if it is armed). Unticked, parameters are only read when you press Refresh Params on CONFIG."
        >
          <input type="checkbox" checked={pullParams} onChange={(e) => setPullParams(e.target.checked)} /> Pull params on connect
        </label>
      </div>
      <button className={`conn-button ${link.connected ? "connected" : ""}`} onClick={toggle} disabled={busy}>
        <span className="conn-icon">{link.connected ? "⏏" : "⇄"}</span>
        {busy ? "…" : link.connected ? "DISCONNECT" : "CONNECT"}
      </button>
    </div>
  );
}

// Non-blocking error display: the message also lands in the Messages tab.
function alertLater(msg: string) {
  setTimeout(() => {
    const el = document.createElement("div");
    el.className = "toast";
    el.textContent = msg;
    document.body.appendChild(el);
    setTimeout(() => el.remove(), 5000);
  }, 0);
}
