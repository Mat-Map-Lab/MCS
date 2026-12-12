// SYSTEM > GCS Relay: other ground stations share the vehicle link through MCS
// (mcs_vehicle::relay). The endpoints are saved here and sent to Rust at start (main.tsx) and on
// every change.
import { api } from "./api";
import { getSetting, setSetting } from "./settings";
import type { RelayConfig, RelayEndpoint, RelayStatus, RelayTransport } from "./types";

export const RELAY_KEY = "relay.config.v1";
export const RELAY_DEFAULT: RelayConfig = { enabled: false, endpoints: [] };

/** Tell Rust the saved endpoints (at start); nothing to open while the relay is off. */
export async function applyRelay(): Promise<void> {
  const config = getSetting(RELAY_KEY, RELAY_DEFAULT);
  if (config.enabled) await api.relayConfigure(config);
}

/** The user's change: saved, and in force at once. Resolves with what runs now. */
export function setRelay(config: RelayConfig): Promise<RelayStatus> {
  setSetting(RELAY_KEY, config);
  return api.relayConfigure(config);
}

export type RelayKind = RelayTransport["kind"];

export const KIND_LABEL: Record<RelayKind, string> = {
  udpServer: "UDP server",
  udpClient: "UDP to an address",
  tcpServer: "TCP server",
  serial: "Serial port",
};

export const BAUD_RATES = [9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600];

/** Mission Planner's own UDP port, which a second Mission Planner listens on. */
const MP_UDP_PORT = 14550;
/** The first port offered for a new server (clear of Mission Planner's 14550 and SITL's 5760…). */
const FIRST_SERVER_PORT = 14552;

/** A port no other endpoint of the same protocol uses yet. */
function freePort(kind: "udpServer" | "tcpServer", endpoints: RelayEndpoint[]): number {
  const used = new Set(endpoints.map((e) => e.transport).filter((t) => t.kind === kind).map((t) => (t as { port: number }).port));
  let port = FIRST_SERVER_PORT;
  while (used.has(port)) port++;
  return port;
}

export function newEndpoint(kind: RelayKind, endpoints: RelayEndpoint[]): RelayEndpoint {
  const transport: RelayTransport =
    kind === "udpServer" || kind === "tcpServer"
      ? { kind, port: freePort(kind, endpoints), localOnly: false }
      : kind === "udpClient"
        ? { kind, host: "", port: MP_UDP_PORT }
        : { kind, port: "", baud: 57600 };
  return {
    id: `ep-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
    // A UDP target needs its address typed first.
    enabled: kind !== "udpClient" && kind !== "serial",
    transport,
    access: "monitor",
    answerReads: true,
    allowedIps: [],
  };
}

/** What the endpoint is, in a few words: "UDP server, port 14552". */
export function describeTransport(t: RelayTransport): string {
  switch (t.kind) {
    case "udpServer":
    case "tcpServer":
      return `${KIND_LABEL[t.kind]}, port ${t.port}${t.localOnly ? " (this PC only)" : ""}`;
    case "udpClient":
      return `UDP to ${t.host || "…"}:${t.port}`;
    case "serial":
      return `${t.port || "Serial port"} at ${t.baud} baud`;
  }
}

/** How the ground station on the other PC connects to this endpoint. */
export function howToConnect(t: RelayTransport): string {
  switch (t.kind) {
    case "udpServer":
      return `On the other PC, connect by UDP to this PC's address, port ${t.port} (Mission Planner: UDPCl). It shows up below once it sends its first heartbeat.`;
    case "udpClient":
      return `MCS sends to that address; the ground station there listens for UDP on port ${t.port} (Mission Planner: UDP, port ${t.port}).`;
    case "tcpServer":
      return `On the other PC, connect by TCP to this PC's address, port ${t.port} (Mission Planner: TCP).`;
    case "serial":
      return "Connect the other PC by a serial cable or a radio pair, and open its port at the same baud rate.";
  }
}
