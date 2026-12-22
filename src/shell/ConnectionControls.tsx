// Top-right connection controls, Mission Planner style: port, baud, CONNECT.
import { useEffect, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../core/api";
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { componentLabel, linkStore, logMessage, selectComponent, selectedComponentStore, snapshotStore } from "../core/telemetry";
import { PULL_ON_CONNECT_KEY } from "../vehicle/paramStore";
import type { LinkConfig, PortInfo } from "../core/types";
import { ConfirmButton } from "./ConfirmButton";
import { toast } from "./toast";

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

  const refreshPorts = () =>
    api
      .listPorts()
      .then(setPorts)
      .catch(() => setPorts([]));
  useEffect(() => {
    refreshPorts();
  }, []);

  // The link's own settings can't change while it is open or being waited for.
  const open = link.connected || link.reconnecting;
  const isSerial = !NET.includes(port);
  const description = link.description;

  const config = (): LinkConfig => {
    switch (port) {
      case "UDP":
        return { kind: "udpIn", port: udpPort };
      case "UDPCl":
        return { kind: "udpOut", host, port: udpPort };
      case "TCP":
        return { kind: "tcpOut", host, port: tcpPort };
      default:
        return { kind: "serial", port, baud };
    }
  };

  const run = async (what: "Connect" | "Disconnect" | "Stop waiting") => {
    setBusy(true);
    try {
      if (what === "Disconnect") await api.disconnect();
      else if (what === "Stop waiting") await api.stopReconnecting();
      else await api.connect(config());
    } catch (e) {
      const error = String(e);
      logMessage(
        what === "Disconnect" ? t`Disconnect failed: ${error}` : what === "Stop waiting" ? t`Stop waiting failed: ${error}` : t`Connect failed: ${error}`,
        3,
      );
      alertLater(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    // data-state: for scripts and the e2e tests (e2e/README.md).
    <div className="conn" data-state={link.reconnecting ? "reconnecting" : link.connected ? "connected" : "disconnected"}>
      {/* Always there (fixed width), so the bar doesn't shift when a link opens. */}
      <select
        className="conn-vehicle"
        value={picked ? `${picked.sysid}:${picked.compid}` : ""}
        onChange={(e) => {
          const [sysid, compid] = e.target.value.split(":").map(Number);
          selectComponent({ sysid, compid });
        }}
        disabled={!snap.components.length}
        title={t`Vehicle / component on this link (system id - type). Picking one shows its vehicle on the HUD and panels, and VEHICLE reads and writes its parameters (an ADS-B receiver, a MAVLink radio such as mLRS…). Flight commands always go to the vehicle's autopilot.`}
      >
        {!picked && <option value="">{snap.components.length ? t`Pick a vehicle` : t`No vehicle`}</option>}
        {snap.components.map((c) => {
          const { sysid, compid } = c;
          return (
            <option key={`${sysid}:${compid}`} value={`${sysid}:${compid}`} title={t`System ${sysid}, component ${compid}`}>
              {componentLabel(c)}
            </option>
          );
        })}
      </select>
      <div className="conn-stack">
        <div className="conn-fields">
          <select
            className={`conn-port${isSerial ? " serial" : ""}`}
            value={port}
            onChange={(e) => setPort(e.target.value)}
            onFocus={refreshPorts}
            disabled={open}
            title={isSerial ? t`Serial port` : t`Protocol (or a serial port)`}
          >
            {NET.map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
            {ports.map((p) => (
              <option key={p.name} value={p.name}>
                {p.name}
                {p.description ? ` ${p.description}` : ""}
              </option>
            ))}
            {isSerial && !ports.some((p) => p.name === port) && <option value={port}>{t`${port} (not found)`}</option>}
          </select>
          {isSerial ? (
            <select className="conn-baud" value={baud} onChange={(e) => setBaud(Number(e.target.value))} disabled={open} title={t`Baud rate`}>
              {BAUDS.map((b) => (
                <option key={b} value={b}>
                  {b}
                </option>
              ))}
            </select>
          ) : (
            <>
              {port !== "UDP" && <input className="conn-host" value={host} onChange={(e) => setHost(e.target.value)} disabled={open} title={t`Host`} />}
              <input
                className="conn-portnum"
                type="number"
                value={port === "TCP" ? tcpPort : udpPort}
                onChange={(e) => (port === "TCP" ? setTcpPort : setUdpPort)(Number(e.target.value))}
                disabled={open}
                title={port === "UDP" ? t`Listen port` : t`Port`}
              />
            </>
          )}
        </div>
        <label
          className="conn-option"
          title={t`Read every parameter from the vehicle when MCS connects (waits until it disarms if it is armed). Unticked, parameters are only read when you press Refresh Params on VEHICLE.`}
        >
          <input type="checkbox" checked={pullParams} onChange={(e) => setPullParams(e.target.checked)} /> <Trans>Pull params on connect</Trans>
        </label>
      </div>
      {/* Two buttons (keys): a link that drops while DISCONNECT asks leaves no question behind on
          CONNECT. A played-back log's vehicle isn't real, so ending it never asks. */}
      {link.reconnecting ? (
        <button
          key="reconnecting"
          className="conn-button reconnecting"
          onClick={() => run("Stop waiting")}
          disabled={busy}
          title={t`${description} dropped: MCS connects again when its port is back. Click to stop waiting.`}
        >
          <ConnLabel icon="⟳" text={busy ? "…" : t`RECONNECTING`} />
        </button>
      ) : link.connected ? (
        <ConfirmButton
          key="disconnect"
          confirmId="disconnect"
          className="conn-button connected"
          label={<ConnLabel icon="⏏" text={busy ? "…" : t`DISCONNECT`} />}
          confirmLabel={t`DISCONNECT?`}
          needsConfirm={!link.playback}
          onConfirm={() => run("Disconnect")}
          disabled={busy}
        />
      ) : (
        <button key="connect" className="conn-button" onClick={() => run("Connect")} disabled={busy}>
          <ConnLabel icon="⇄" text={busy ? "…" : t`CONNECT`} />
        </button>
      )}
    </div>
  );
}

function ConnLabel({ icon, text }: { icon: string; text: string }) {
  return (
    <span className="conn-label">
      <span className="conn-icon">{icon}</span>
      {text}
    </span>
  );
}

// Non-blocking error display: the message also lands in the Messages tab.
function alertLater(msg: string) {
  toast(msg);
}
