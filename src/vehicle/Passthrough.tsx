// VEHICLE > Passthrough: a program on this PC (RFD900 tools, u-center) reaches a device wired to one
// of the autopilot's serial ports, through the autopilot's USB cable. Pick the port, its baud rate
// and a timeout; Start writes the SERIAL_PASS… parameters and lets the COM port go; Finish connects
// again and puts the parameters back. For CAN devices it leads to VEHICLE > DroneCAN.
// Rust does it (mcs-vehicle/src/serial_passthrough.rs, src-tauri/src/passthrough.rs); polled here.
// https://ardupilot.org/plane/docs/common-serial-passthrough.html
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { api } from "../core/api";
import type { FirmwareVersion, PassthroughPorts, PassthroughRecord, PassthroughView } from "../core/types";
import { ConfirmButton } from "../shell/ConfirmButton";
import { openVehiclePage } from "../shell/navigation";
import { toast } from "../shell/toast";
import { fmt } from "./FullParamTree";
import { Px4Note, RebootBanner, SetupSection, type SetupState, SetupToolbar, useSetupState } from "./setupKit";
import { noteReboot } from "./setupParams";
import "./passthrough.css";

/** ArduPilot before 4.7.4: after passthrough, the port the PC used (SERIAL_PASS1) still sends but
 *  reads nothing until the autopilot restarts (ArduPilot issue 34935; fixed in 4.7.4-beta1,
 *  "Serial passthrough restores UART state"). Unknown version: not said. */
export function deafAfterPassthrough(v: FirmwareVersion | null | undefined): boolean {
  if (!v) return false;
  return v.major < 4 || (v.major === 4 && (v.minor < 7 || (v.minor === 7 && v.patch < 4)));
}

/** SERIAL_PASSTIMO offered, s; 0: until the autopilot restarts. ArduPilot's -1 isn't offered. */
const TIMEOUTS = [30, 60, 120, 0];
/** SERIALn_PROTOCOL of a board's second USB port as ArduPilot sets it up (SLCAN). */
const SLCAN = 22;
/** SERIALn_BAUD while its docs aren't loaded: value, baud rate. */
const BAUDS: [number, string][] = [
  [9, "9600"],
  [19, "19200"],
  [38, "38400"],
  [57, "57600"],
  [115, "115200"],
  [230, "230400"],
  [460, "460800"],
  [921, "921600"],
];

/** The restart the last passthrough needs was noted (once; the banner clears it). */
let rebootNoted = false;

const errText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function Passthrough() {
  const st = useSetupState(500);
  const [view, setView] = useState<PassthroughView | null>(null);
  const [asking, setAsking] = useState(false);
  const pageRef = useRef<HTMLDivElement>(null);

  // The state, twice a second while the page is open.
  useEffect(() => {
    let alive = true;
    const poll = () =>
      api
        .passthroughState()
        .then((v) => alive && setView(v))
        .catch(() => {});
    void poll();
    const id = setInterval(poll, 500);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);
  const reboot = view?.reboot ?? null;
  useEffect(() => {
    if (reboot === null) rebootNoted = false;
    else if (!rebootNoted) {
      rebootNoted = true;
      noteReboot(reboot, t`The port's own baud rate`);
    }
  }, [reboot]);

  const run = async (what: string, f: () => Promise<PassthroughView>) => {
    const doc = pageRef.current?.ownerDocument;
    setAsking(true);
    try {
      setView(await f());
    } catch (e) {
      const error = errText(e);
      toast(t`${what}: ${error}`, { doc });
    } finally {
      setAsking(false);
    }
  };

  const phase = view?.phase ?? "idle";
  const record = view?.record ?? null;
  // PX4 has none; what an ArduPilot vehicle still has changed is shown all the same.
  if (st.firmware === "Px4" && phase === "idle") return <Px4Note what={t`Serial passthrough`} />;
  return (
    <div className="param-page" ref={pageRef}>
      <SetupToolbar st={st} what={t`serial ports`} note={t`The parameters are changed on Start and put back on Finish.`} />
      <div className="setup-scroll">
        <RebootBanner st={st} />
        {phase === "idle" || phase === "starting" || !record ? (
          <Start st={st} starting={phase === "starting"} busy={asking} run={run} />
        ) : (
          <Running view={view!} record={record} st={st} busy={asking} run={run} />
        )}
        <CanSection />
      </div>
    </div>
  );
}

type Run = (what: string, f: () => Promise<PassthroughView>) => Promise<void>;

function Start({ st, starting, busy, run }: { st: SetupState; starting: boolean; busy: boolean; run: Run }) {
  const [port, setPort] = useState<number | null>(null);
  const [baud, setBaud] = useState<number | null>(null);
  const [timeoutS, setTimeoutS] = useState(60);
  const [useSecond, setUseSecond] = useState(false);
  const usb = useUsbPorts(st.live);
  const value = (name: string) => st.s.byName.get(name)?.value;
  const text = (name: string, v: number | undefined) => (v === undefined ? "" : (st.meta?.[name]?.values.find(([x]) => x === v)?.[1] ?? fmt(v)));

  const all = st.s.params.flatMap((p) => /^SERIAL([1-9]\d*)_PROTOCOL$/.exec(p.name)?.[1] ?? []).map(Number);
  all.sort((a, b) => a - b);
  // ArduPilot sets the second USB port up as SLCAN, on the board's last such port.
  const secondPort = usb?.second ? (all.filter((n) => value(`SERIAL${n}_PROTOCOL`) === SLCAN).pop() ?? null) : null;
  const second = useSecond && secondPort !== null;
  const ports = all.filter((n) => !second || n !== secondPort);
  const chosen = port !== null && ports.includes(port) ? port : null;
  const baudName = `SERIAL${chosen ?? 1}_BAUD`;
  const now = chosen === null ? undefined : value(baudName);
  const rate = baud ?? now ?? null;
  const documented = st.meta?.[baudName]?.values;
  const rates = documented?.length ? documented.filter(([v]) => v > 0) : BAUDS;
  const main = usb?.main ?? "";
  const com = second ? (usb?.second ?? "") : main;
  const secondCom = usb?.second ?? "";
  const fw = st.vehicle?.firmwareVersion;
  const deaf = !second && st.firmware !== "Px4" && deafAfterPassthrough(fw);
  const version = fw ? `${fw.major}.${fw.minor}.${fw.patch}` : "";

  const why = !st.live
    ? t`Connect the vehicle first`
    : st.vehicle?.armed
      ? t`Disarm first`
      : !usb
        ? t`Looking for the autopilot's USB port…`
        : !usb.main
          ? (usb.why ?? "")
          : !st.editable
            ? t`Refresh Params first: the ports are listed from the vehicle's parameters`
            : chosen === null
              ? t`Pick the port the device is on`
              : rate === null
                ? t`Pick the device's baud rate`
                : null;

  return (
    <SetupSection title={t`Serial device: telemetry radio, GPS…`} className="passthrough">
      <p className="setup-help muted">
        <Trans>
          A program on this PC (RFD900 tools, u-center) talks to a device on one of the autopilot's serial ports, through the autopilot's USB cable. MCS sets
          the parameters, lets the COM port go and tells you when to open it in the program. Finish connects MCS again and puts the parameters back.
        </Trans>
      </p>
      <div className="setup-row">
        <label className="setup-field">
          <span className="setup-field-label">
            <Trans>The device is on</Trans>
          </span>
          <select
            className="setup-select"
            aria-label={t`Autopilot port`}
            value={chosen ?? ""}
            disabled={!ports.length || starting}
            onChange={(e) => {
              setPort(Number(e.target.value));
              setBaud(null);
            }}
          >
            <option value="" disabled>
              {t`Pick a port`}
            </option>
            {ports.map((n) => (
              <option key={n} value={n}>
                {[`SERIAL${n}`, text(`SERIAL${n}_PROTOCOL`, value(`SERIAL${n}_PROTOCOL`)), text(`SERIAL${n}_BAUD`, value(`SERIAL${n}_BAUD`))]
                  .filter(Boolean)
                  .join(" · ")}
              </option>
            ))}
          </select>
        </label>
        <label className="setup-field" title={t`The device's own rate. Set the same one in the program: the autopilot passes it on to the device.`}>
          <span className="setup-field-label">
            <Trans>Baud rate</Trans>
          </span>
          <select
            className="setup-select"
            aria-label={t`Baud rate`}
            value={rate ?? ""}
            disabled={chosen === null || starting}
            onChange={(e) => setBaud(Number(e.target.value))}
          >
            {rate === null && <option value="" />}
            {rate !== null && !rates.some(([v]) => v === rate) && <option value={rate}>{fmt(rate)}</option>}
            {rates.map(([v, label]) => (
              <option key={v} value={v}>
                {label}
              </option>
            ))}
          </select>
        </label>
        <label className="setup-field" title={t`The autopilot ends passthrough by itself when the program has sent nothing for this long (SERIAL_PASSTIMO)`}>
          <span className="setup-field-label">
            <Trans>Ends after</Trans>
          </span>
          <select className="setup-select" aria-label={t`Timeout`} value={timeoutS} disabled={starting} onChange={(e) => setTimeoutS(Number(e.target.value))}>
            {TIMEOUTS.map((s) => (
              <option key={s} value={s}>
                {s ? t`${s} s without data from the program` : t`the autopilot restarts`}
              </option>
            ))}
          </select>
        </label>
      </div>
      {secondPort !== null && (
        <label className="setup-check" title={t`Set up by ArduPilot as SERIAL${secondPort}`}>
          <input type="checkbox" checked={second} disabled={starting} onChange={(e) => setUseSecond(e.target.checked)} />
          <Trans>Use the board's second USB port ({secondCom}): MCS stays connected</Trans>
        </label>
      )}
      {deaf && (
        <div className="setup-banner warn" role="status">
          <Trans>
            ArduPilot {version} (before 4.7.4) stops reading its USB port after passthrough until it restarts. Be ready to unplug USB and the battery
            afterwards; Finish then puts the settings back.
          </Trans>
          {secondPort !== null && (
            <>
              {" "}
              <Trans>Or tick the board's second USB port: MCS stays connected on this one.</Trans>
            </>
          )}
        </div>
      )}
      <div className="setup-row">
        <ConfirmButton
          confirmId="serialPassthrough"
          armed={!!st.vehicle?.armed}
          label={starting ? t`Starting…` : t`Start passthrough`}
          confirmLabel={t`Hand the port over?`}
          className="primary"
          disabled={why !== null || busy || starting}
          title={why ?? (second ? t`Passthrough on ${com}` : t`MCS disconnects and leaves ${com} to the other program`)}
          onConfirm={() =>
            void run(t`Passthrough`, () =>
              api.passthroughStart({
                sysid: st.vehicle!.sysid,
                port: chosen!,
                baud: rate!,
                timeoutS,
                secondUsb: second ? secondPort : null,
              }),
            )
          }
        />
        {why && <span className="muted">{why}</span>}
      </div>
    </SetupSection>
  );
}

function Running({ view, record, st, busy, run }: { view: PassthroughView; record: PassthroughRecord; st: SetupState; busy: boolean; run: Run }) {
  const { com, port, sysid, timeoutS } = record;
  const left = timeoutS ? Math.max(0, timeoutS - (view.readyS ?? 0)) : 0;
  const wait = view.waitS ?? 0;
  const heard = st.live && st.vehicle?.sysid === sysid;
  const ready = view.phase === "ready";
  const leftover = view.phase === "leftover";
  const working = !ready && !leftover;
  const reason = view.error ?? "";

  let head: ReactNode;
  if (ready && view.timedOut) head = <Trans>Passthrough has ended by itself ({timeoutS} s without data). Finish puts the settings back.</Trans>;
  else if (ready)
    head = (
      <Trans>
        Ready: open <b className="ltr">{com}</b> in your program
      </Trans>
    );
  else if (view.phase === "waiting" && wait > 0)
    head = plural(wait, { one: "Waiting for the autopilot to end passthrough: # s", other: "Waiting for the autopilot to end passthrough: # s" });
  else if (view.phase === "waiting" || view.phase === "reconnecting") head = t`Connecting to the vehicle again…`;
  else if (view.phase === "restoring") head = t`Putting the settings back…`;
  else head = t`An earlier passthrough's settings are still on the vehicle`;

  return (
    <SetupSection title={t`Passthrough to SERIAL${port}`} className="passthrough">
      <div className={`setup-banner ${leftover ? "warn" : ""}`} role="status">
        <span className={ready && !view.timedOut ? "ok-text" : ""}>{head}</span>
      </div>
      {ready && !view.timedOut && (
        <ul className="setup-help">
          {timeoutS > 0 && left > 0 && (
            <li>{t`Not used yet? The autopilot ends passthrough ${timeoutS} s after the last data from the program (${left} s from now at the earliest).`}</li>
          )}
          {timeoutS > 0 && left === 0 && (
            <li>{t`The autopilot ends passthrough ${timeoutS} s after the last data from the program. If the program gets no answer, it has ended: press Finish and start again.`}</li>
          )}
          {!timeoutS && <li>{t`Passthrough lasts until the autopilot restarts: unplug its USB and battery before you press Finish.`}</li>}
          <li>
            <Trans>Use the device's own baud rate in the program: the autopilot passes it on.</Trans>
          </li>
          {!record.secondUsb && (
            <li>
              <Trans>Don't connect MCS to {com} meanwhile: its messages would go to the device.</Trans>
            </li>
          )}
          <li>
            <Trans>Done? Close the port in the program, then press Finish.</Trans>
          </li>
        </ul>
      )}
      {leftover && (
        <p className="setup-help muted">
          {heard
            ? t`Vehicle ${sysid} is connected: put them back now.`
            : record.secondUsb
              ? t`Connect vehicle ${sysid}, then put them back.`
              : t`MCS waits until passthrough has surely ended, connects to vehicle ${sysid} on ${com} and puts them back. Or connect it yourself first.`}
        </p>
      )}
      {reason && <p className="bad-text">{reason}</p>}
      <div className="setup-row">
        <button
          className="primary"
          disabled={working || busy || (leftover && record.secondUsb && !heard)}
          onClick={() => void run(t`Finish passthrough`, () => api.passthroughFinish())}
        >
          {leftover ? t`Put the settings back` : t`Finish`}
        </button>
        {leftover && (
          <ConfirmButton
            confirmId="passthroughKeep"
            label={t`Leave them as they are`}
            confirmLabel={t`Forget the old values?`}
            disabled={busy}
            title={t`MCS forgets the old values listed below and changes nothing on the vehicle`}
            onConfirm={() => void run(t`Passthrough`, () => api.passthroughForget())}
          />
        )}
      </div>
      <h4>
        <Trans>Changed for the passthrough</Trans>
      </h4>
      <ul className="setup-help ltr">
        {record.changes.map((c) => (
          <li key={c.name}>
            {c.name}: {fmt(c.was)} → {fmt(c.set)}
          </li>
        ))}
      </ul>
    </SetupSection>
  );
}

function CanSection() {
  return (
    <SetupSection
      title={t`CAN device: Here3, Here4…`}
      aside={
        <button onClick={() => openVehiclePage("dronecan")}>
          <Trans>Open DroneCAN</Trans>
        </button>
      }
    >
      <p className="setup-help muted">
        <Trans>A GPS on the CAN bus is reached on the DroneCAN page. MCS stays connected.</Trans>
      </p>
      <ol className="setup-help">
        <li>
          <Trans>On the DroneCAN page pick MAVLink CAN1 (or CAN2) and Connect.</Trans>
        </li>
        <li>
          <Trans>Right-click the GPS in the node list. Here3+ / Here4: "GPS: u-center tunnel". RTCM corrections for a Here3: "GPS: inject RTCM".</Trans>
        </li>
        <li>
          <Trans>
            In u-center add a network connection (TCP client) to <span className="ltr">127.0.0.1:5792</span>. RTCM corrections go to{" "}
            <span className="ltr">127.0.0.1:5791</span>.
          </Trans>
        </li>
      </ol>
    </SetupSection>
  );
}

/** The COM ports a passthrough can use; asked again while the page is open (a board plugged in). */
function useUsbPorts(live: boolean): PassthroughPorts | null {
  const [ports, setPorts] = useState<PassthroughPorts | null>(null);
  useEffect(() => {
    let alive = true;
    const ask = () =>
      api
        .passthroughPorts()
        .then((p) => alive && setPorts(p))
        .catch(() => {});
    void ask();
    const id = setInterval(ask, 3000);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, [live]);
  return ports;
}
