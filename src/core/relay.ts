// SYSTEM > GCS Relay: other ground stations share the vehicle link through MCS
// (mcs_vehicle::relay). The endpoints are saved here and sent to Rust at start (main.tsx) and on
// every change.
import { t } from "@lingui/core/macro";
import { api } from "./api";

import { getSetting, setSetting } from "./settings";
import type { RelayConfig, RelayEndpoint, RelayStatus, RelayTransport } from "./types";

export const RELAY_KEY = "relay.config.v1";
export const RELAY_DEFAULT: RelayConfig = { enabled: false, endpoints: [] };

/** The last config Rust accepted: put back when a change is refused, so the page shows what runs. */
let accepted: RelayConfig | null = null;
/** Configure calls run one at a time, in order: an older one never lands after a newer one. */
let queue: Promise<unknown> = Promise.resolve();

function configure(config: RelayConfig): Promise<RelayStatus> {
  const run = queue.then(() => api.relayConfigure(config));
  queue = run.catch(() => {});
  return run.then(
    (status) => {
      accepted = config;
      return status;
    },
    (e: unknown) => {
      if (accepted) setSetting(RELAY_KEY, accepted);
      throw e;
    },
  );
}

/** Tell Rust the saved endpoints (at start); nothing to open while the relay is off. */
export async function applyRelay(): Promise<void> {
  const config = getSetting(RELAY_KEY, RELAY_DEFAULT);
  if (config.enabled) await configure(config);
  else accepted = config;
}

/** The user's change: saved, and in force at once. Resolves with what runs now; refused (a port or
 *  an address Rust can't use), the setting goes back to the last config that ran. */
export function setRelay(config: RelayConfig): Promise<RelayStatus> {
  setSetting(RELAY_KEY, config);
  return configure(config);
}

const IPV4 = /^(25[0-5]|2[0-4]\d|1?\d?\d)(\.(25[0-5]|2[0-4]\d|1?\d?\d)){3}$/;

function isIpv6(text: string): boolean {
  if (!text.includes(":") || !/^[0-9a-fA-F:.]+$/.test(text)) return false;
  try {
    new URL(`http://[${text}]/`);
    return true;
  } catch {
    return false;
  }
}

/** An allowed-address list as typed: the addresses, or the first entry that isn't one. */
export function parseAllowedIps(text: string): { ips: string[] } | { bad: string } {
  const ips = text.split(/[\s,]+/).filter(Boolean);
  const bad = ips.find((ip) => !IPV4.test(ip) && !isIpv6(ip));
  return bad === undefined ? { ips } : { bad };
}

export type RelayKind = RelayTransport["kind"];

export const KIND_LABEL: Record<RelayKind, string> = {
  get udpServer() {
    return t`UDP server`;
  },
  get udpClient() {
    return t`UDP to an address`;
  },
  get tcpServer() {
    return t`TCP server`;
  },
  get serial() {
    return t`Serial port`;
  },
  get web() {
    return t`Web browser`;
  },
};

/** Kinds a browser or ground station connects to (allowed addresses apply). */
export const isServer = (tr: RelayTransport) => tr.kind === "udpServer" || tr.kind === "tcpServer" || tr.kind === "web";

export const BAUD_RATES = [9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600];

/** Mission Planner's own UDP port, which a second Mission Planner listens on. */
const MP_UDP_PORT = 14550;
/** The first port offered for a new server (clear of Mission Planner's 14550 and SITL's 5760…). */
const FIRST_SERVER_PORT = 14552;
/** The first port offered for a web browser endpoint. */
const FIRST_WEB_PORT = 14600;

/** A port no other endpoint of the same protocol uses yet (web and TCP share TCP's ports). */
function freePort(kind: "udpServer" | "tcpServer" | "web", endpoints: RelayEndpoint[]): number {
  const tcp = (k: RelayKind) => k === "tcpServer" || k === "web";
  const same = (k: RelayKind) => (kind === "udpServer" ? k === "udpServer" : tcp(k));
  const used = new Set(
    endpoints
      .map((e) => e.transport)
      .filter((t) => same(t.kind))
      .map((t) => (t as { port: number }).port),
  );
  let port = kind === "web" ? FIRST_WEB_PORT : FIRST_SERVER_PORT;
  while (used.has(port)) port++;
  return port;
}

export function newEndpoint(kind: RelayKind, endpoints: RelayEndpoint[]): RelayEndpoint {
  const transport: RelayTransport =
    kind === "udpServer" || kind === "tcpServer" || kind === "web"
      ? // A browser's endpoint starts on this PC only: it is plain HTTP (see howToConnect).
        { kind, port: freePort(kind, endpoints), localOnly: kind === "web" }
      : kind === "udpClient"
        ? { kind, host: "", port: MP_UDP_PORT }
        : { kind, port: "", baud: 57600 };
  return {
    id: `ep-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
    // A UDP target needs its address typed first.
    enabled: kind !== "udpClient" && kind !== "serial",
    transport,
    access: "monitor",
    // A browser shows what MCS has: nothing to answer.
    answerReads: kind !== "web",
    allowedIps: [],
  };
}

/** What the endpoint is, in a few words: "UDP server, port 14552". */
export function describeTransport(tr: RelayTransport): string {
  switch (tr.kind) {
    case "udpServer":
    case "tcpServer":
    case "web": {
      const kind = KIND_LABEL[tr.kind];
      const port = tr.port;
      return tr.localOnly ? t`${kind}, port ${port} (this PC only)` : t`${kind}, port ${port}`;
    }
    case "udpClient": {
      const host = tr.host || "…";
      const port = tr.port;
      return t`UDP to ${host}:${port}`;
    }
    case "serial": {
      const port = tr.port || t`Serial port`;
      const baud = tr.baud;
      return t`${port} at ${baud} baud`;
    }
  }
}

/** The address a browser opens for a web endpoint (`pc`: this PC's name, when known). */
export function webAddress(tr: { port: number; localOnly: boolean }, pc?: string): string {
  return `http://${tr.localOnly ? "127.0.0.1" : pc || t`<this PC's address>`}:${tr.port}/`;
}

/** How the ground station on the other PC connects to this endpoint. */
export function howToConnect(tr: RelayTransport): string {
  switch (tr.kind) {
    case "udpServer": {
      const port = tr.port;
      if (tr.localOnly)
        return t`On this PC, connect by UDP to 127.0.0.1, port ${port} (Mission Planner: UDPCl). It shows up below once it sends its first heartbeat.`;
      return t`On the other PC, connect by UDP to this PC's address, port ${port} (Mission Planner: UDPCl). It shows up below once it sends its first heartbeat.`;
    }
    case "udpClient": {
      const port = tr.port;
      return t`MCS sends to that address; the ground station there listens for UDP on port ${port} (Mission Planner: UDP, port ${port}).`;
    }
    case "tcpServer": {
      const port = tr.port;
      if (tr.localOnly) return t`On this PC, connect by TCP to 127.0.0.1, port ${port} (Mission Planner: TCP).`;
      return t`On the other PC, connect by TCP to this PC's address, port ${port} (Mission Planner: TCP).`;
    }
    case "serial":
      return t`Connect the other PC by a serial cable or a radio pair, and open its port at the same baud rate.`;
    case "web": {
      const address = webAddress(tr);
      if (tr.localOnly) return t`In a browser on this PC, open ${address} and enter the pairing code shown here.`;
      return t`In a browser on another device (a tablet, a phone, a PC), open ${address} and enter the pairing code shown here. Each browser pairs once; it stays connected until this endpoint closes or it is disconnected. Not encrypted (plain HTTP): anyone on the network can see the code, the flight data and the commands, so use a network you trust (and Allowed below).`;
    }
  }
}
