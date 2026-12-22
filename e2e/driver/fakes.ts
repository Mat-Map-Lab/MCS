// Fakes on 127.0.0.1 that the app under test talks to (never a real vehicle, never a port Mission
// Planner holds):
//   vehicle  sim_vehicle (src-tauri/crates/mcs-vehicle/examples): an ArduPlane or ArduCopter that
//            answers arm, modes and messages, and records every message it receives
//   tiles    a map tile server: one grey tile for every z/x/y, counting requests
//   ntrip    fake_base (src-tauri/crates/mcs-rtk/examples): an NTRIP caster streaming RTCM 3
// The Rust fakes are built once with cargo (`npm run e2e:fakes`); MCS_E2E_FAKES_DIR points at
// another folder holding sim_vehicle.exe and fake_base.exe.
import { type ChildProcess, spawn } from "node:child_process";
import fs from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "../..");
const FAKES = process.env.MCS_E2E_FAKES_DIR ?? path.join(ROOT, "src-tauri", "target", "debug", "examples");

function fakeExe(name: string): string {
  const exe = path.join(FAKES, `${name}${process.platform === "win32" ? ".exe" : ""}`);
  if (!fs.existsSync(exe)) throw new Error(`${exe} is missing: build the fakes first (npm run e2e:fakes)`);
  return exe;
}

/** Wait for `ready` to hold, polling every 100 ms, up to `ms`. */
async function until(ready: () => boolean, ms: number, what: string) {
  const end = Date.now() + ms;
  while (!ready()) {
    if (Date.now() > end) throw new Error(`timed out: ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
}

export interface FakeVehicle {
  /** The UDP port it sends to (MCS listens there: "UDP" in the connection controls). */
  port: number;
  /** Every message it has received but heartbeats, one line each (Rust's debug form:
   *  `COMMAND_LONG(COMMAND_LONG_DATA { …, command: MAV_CMD_COMPONENT_ARM_DISARM, … })`). */
  received(): string[];
  /** Received messages matching `pattern`. */
  receivedMatching(pattern: RegExp): string[];
  /** Go quiet (the process ends: nothing more is sent). */
  stop(): Promise<void>;
  /** Start again after stop(), on the same port. */
  start(): Promise<void>;
}

export async function startVehicle(o: { port: number; dir: string; copter?: boolean; armed?: boolean }): Promise<FakeVehicle> {
  const exe = fakeExe("sim_vehicle");
  fs.mkdirSync(o.dir, { recursive: true });
  const record = path.join(o.dir, "received.txt");
  let child: ChildProcess | null = null;
  let runs = 0;
  const start = async () => {
    const file = runs++ ? `${record}.${runs}` : record;
    child = spawn(exe, o.copter ? ["copter"] : [], {
      env: { ...process.env, MCS_SIM_TARGET: `127.0.0.1:${o.port}`, MCS_SIM_RECORD: file, ...(o.armed ? { MCS_SIM_ARMED: "1" } : {}) },
      stdio: "ignore",
      windowsHide: true,
    });
    await until(() => fs.existsSync(file), 10_000, "sim_vehicle started");
  };
  const stop = async () => {
    const c = child;
    child = null;
    if (!c || c.exitCode !== null) return;
    const gone = new Promise((r) => c.once("exit", r));
    c.kill();
    await gone;
  };
  const received = () =>
    [record, ...Array.from({ length: Math.max(0, runs - 1) }, (_, i) => `${record}.${i + 2}`)].flatMap((f) =>
      fs.existsSync(f) ? fs.readFileSync(f, "utf8").split(/\r?\n/).filter(Boolean) : [],
    );
  await start();
  return { port: o.port, received, receivedMatching: (re) => received().filter((l) => re.test(l)), stop, start };
}

/** A grey 1 x 1 PNG. */
export const TILE_PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg==", "base64");

export interface TileServer {
  /** The address template for a tile server entry: http://127.0.0.1:<port>/{z}/{x}/{y}.png */
  template: string;
  /** Tiles served so far. */
  requests(): number;
  close(): Promise<void>;
}

export async function startTileServer(): Promise<TileServer> {
  let count = 0;
  const server: Server = createServer((req, res) => {
    if (/^\/\d+\/\d+\/\d+\.png$/.test(req.url ?? "")) {
      count++;
      res.writeHead(200, { "content-type": "image/png" }).end(TILE_PNG);
    } else res.writeHead(404).end();
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  const { port } = server.address() as AddressInfo;
  return {
    template: `http://127.0.0.1:${port}/{z}/{x}/{y}.png`,
    requests: () => count,
    close: () => new Promise((r) => server.close(() => r())),
  };
}

export interface NtripCaster {
  port: number;
  /** An address for SETTINGS > RTK's paste box. */
  url: string;
  close(): Promise<void>;
}

export async function startNtripCaster(port: number): Promise<NtripCaster> {
  const child = spawn(fakeExe("fake_base"), [], {
    env: { ...process.env, MCS_FAKE_BASE_PORT: String(port) },
    stdio: ["ignore", "pipe", "ignore"],
    windowsHide: true,
  });
  let out = "";
  child.stdout?.on("data", (d) => (out += d));
  // It says where it listens once it does.
  await until(() => out.includes(String(port)) || child.exitCode !== null, 10_000, "fake_base started");
  if (child.exitCode !== null) throw new Error(`fake_base exited (${child.exitCode}): port ${port} busy?`);
  return {
    port,
    url: `http://127.0.0.1:${port}/MEIGS`,
    close: async () => {
      if (child.exitCode !== null) return;
      const gone = new Promise((r) => child.once("exit", r));
      child.kill();
      await gone;
    },
  };
}
