// VEHICLE > Compass (ArduPilot), after Mission Planner's Compass page: the compasses in priority
// order (move up / down, use, external, orientation), onboard calibration with each compass's
// progress and result, and the large-vehicle calibration from a known heading. Beyond Mission
// Planner: what each compass is (chip, bus, address from its device id), its live field
// strength, the sphere coverage, and the result judged against the autopilot's own limits.
import { useEffect, useState } from "react";
import { useSetting } from "../core/settings";
import type { MagCal, ParamMeta } from "../core/types";
import { fmt } from "./FullParamTree";
import {
  FIELD_OK_MG,
  LARGE_OFFSET,
  STATUS_TEXT,
  type CompassSlot,
  compassSlots,
  describeCompass,
  fitnessLevel,
  isFailed,
  isRunning,
  sectionsFilled,
  unusedCompasses,
} from "./compass";
import { noteReboot } from "./setupParams";
import { CommandResult, ParamField, Px4Note, RebootBanner, type SetupState, SetupSection, SetupToolbar, VehicleMessages, calBlocked, useParamWriter, useSetupCommand, useSetupState, type ParamWriter } from "./setupKit";
import "./servo.css";

export const AUTOSAVE_KEY = "setup.compass.autosave";

export function CompassCalibration() {
  const st = useSetupState();
  const w = useParamWriter("Compass");
  const cmd = useSetupCommand(st);
  const [since, setSince] = useState<number | null>(null);
  const [autosave, setAutosave] = useSetting<boolean>(AUTOSAVE_KEY, true);
  const [heading, setHeading] = useState("");
  // Saved results (autosaved too) want a reboot: the autopilot loads new offsets at boot.
  const sysid = st.vehicle?.sysid;
  const allSaved = st.live && !!st.vehicle?.magCal.length && st.vehicle.magCal.every((c) => c.status === "success" && c.report?.autosaved);
  useEffect(() => {
    if (allSaved && sysid !== undefined) noteReboot(sysid, "Compass calibration");
  }, [allSaved, sysid]);
  if (st.firmware === "Px4") return <Px4Note what="Compass calibration" />;

  const v = st.vehicle;
  const get = (name: string) => w.value(st.s.byName.get(name));
  const slots = compassSlots(get);
  const unused = unusedCompasses(get, slots);
  const cals = st.live ? v?.magCal ?? [] : [];
  const running = cals.some((c) => isRunning(c.status));
  const waitingAccept = !running && cals.some((c) => c.status === "success" && c.report && !c.report.autosaved);
  const blocked = calBlocked(st);
  const fitLimit = get("COMPASS_CAL_FIT");
  const orientNames = st.meta?.COMPASS_ORIENT;

  const run = async (command: Parameters<typeof cmd.run>[0], label: string) => {
    setSince(Date.now());
    const ok = await cmd.run(command, label);
    if (ok && v && (command.kind === "compassAccept" || command.kind === "compassFromHeading")) noteReboot(v.sysid, "Compass calibration");
    return ok;
  };

  const headingNum = Number(heading.replace(",", "."));
  const headingOk = heading.trim() !== "" && Number.isFinite(headingNum) && headingNum >= 0 && headingNum < 360;
  const gpsOk = !!v && v.gpsFix >= 3;

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what="compasses">
        <CommandResult cmd={cmd} />
      </SetupToolbar>
      <div className="setup-scroll">
        <RebootBanner st={st} />
        <SetupSection title="Compasses (in priority order)" aside={<ParamField name="COMPASS_ENABLE" label="Compasses" st={st} w={w} />}>
          {slots.length === 0 ? (
            <div className="muted">{st.s.params.length ? "No compass in the parameter list." : "Read the parameters to see the compasses."}</div>
          ) : (
            <table className="setup-table compass-table">
              <thead>
                <tr>
                  <th>#</th>
                  <th>Order</th>
                  <th>Compass</th>
                  <th title="Use this compass for navigation">Use</th>
                  <th title="Mounted outside the autopilot (e.g. in the GPS module)">External</th>
                  <th>Orientation</th>
                  <th title="Field strength now (Earth's field: about 250-650 mG)">Field now</th>
                  <th title="Calibration offsets (COMPASS_OFS*), milligauss">Offsets</th>
                </tr>
              </thead>
              <tbody>
                {slots.map((c, i) => (
                  <CompassRow key={c.n} c={c} st={st} w={w} field={v?.magField[c.n - 1] ?? 0} up={i > 0 ? slots[i - 1] : undefined} down={slots[i + 1]} get={get} />
                ))}
              </tbody>
            </table>
          )}
          {unused.length > 0 && (
            <div className="muted setup-help">
              Also found, not used (ArduPilot uses three): {unused.map(describeCompass).join("; ")}. Move one up by changing the priorities in VEHICLE ›
              Full Parameter Tree (COMPASS_PRIOn_ID).
            </div>
          )}
        </SetupSection>

        <SetupSection
          title="Onboard calibration"
          aside={
            <span className="setup-row">
              <ParamField name="COMPASS_CAL_FIT" label="Fitness" st={st} w={w} />
              <ParamField name="COMPASS_AUTO_ROT" label="Fix orientation" st={st} w={w} />
            </span>
          }
        >
          <p className="muted setup-help">
            Start, then turn the vehicle slowly through every orientation (each side down, nose up and down, round and round) until each bar
            is full. Away from metal, cars and power lines. The autopilot judges the result.
          </p>
          <div className="setup-row">
            <button className="primary" disabled={!!blocked || running || cmd.busy !== null} title={blocked ?? "Start calibrating every compass"} onClick={() => run({ kind: "compassStart", autosave, retry: true, delay: 0 }, "Start compass calibration")}>
              Start
            </button>
            <button className="primary" disabled={!waitingAccept || cmd.busy !== null} title={waitingAccept ? "Save the result" : "After a successful calibration that wasn't saved by itself"} onClick={() => run({ kind: "compassAccept" }, "Accept")}>
              Accept
            </button>
            <button disabled={!running || cmd.busy !== null} onClick={() => run({ kind: "compassCancel" }, "Cancel calibration")}>
              Cancel
            </button>
            <label className="setup-check" title="Save a successful result without Accept">
              <input type="checkbox" checked={autosave} onChange={(e) => setAutosave(e.target.checked)} /> Save automatically when done
            </label>
          </div>
          {cals.length > 0 && (
            <div className="magcal-list">
              {cals.map((c) => (
                <MagCalView key={c.compass} cal={c} slot={slots.find((s) => s.n === c.compass + 1)} fitLimit={fitLimit} orient={orientNames} />
              ))}
            </div>
          )}
        </SetupSection>

        <SetupSection title="Large vehicle calibration (from a known heading)">
          <p className="muted setup-help">
            For vehicles too large to turn: point the vehicle at a known true heading (not magnetic), enter it and click. Uses the field
            expected at the GPS position, so it needs a 3D fix. Less thorough than turning the vehicle.
          </p>
          <div className="setup-row">
            <label className="setup-field">
              <span className="setup-field-label">True heading</span>
              <input className={`param-value setup-num ${heading && !headingOk ? "bad" : ""}`} aria-label="True heading" value={heading} placeholder="0-359" onChange={(e) => setHeading(e.target.value)} />
              <span className="muted setup-unit">°</span>
            </label>
            <button
              disabled={!!blocked || !headingOk || !gpsOk || running || cmd.busy !== null}
              title={blocked ?? (!gpsOk ? "Needs a 3D GPS fix" : !headingOk ? "Enter the heading, 0 to 359°" : "Calibrate every compass from this heading")}
              onClick={() => run({ kind: "compassFromHeading", heading: headingNum }, "Large vehicle calibration")}
            >
              Calibrate from heading
            </button>
            {v && st.live && <span className="muted">Compass heading now: {v.heading.toFixed(0)}°{!gpsOk && " · no 3D fix"}</span>}
          </div>
        </SetupSection>
        <VehicleMessages since={since} sysid={v?.sysid} />
      </div>
    </div>
  );
}

function CompassRow(props: { c: CompassSlot; st: SetupState; w: ParamWriter; field: number; up?: CompassSlot; down?: CompassSlot; get: (name: string) => number | undefined }) {
  const { c, st, w, field, get } = props;
  const mg = field * 1e7;
  const ofs = c.names.ofs.map(get);
  const large = ofs.some((o) => o !== undefined && Math.abs(o) > LARGE_OFFSET);
  const uncalibrated = ofs.every((o) => o === 0);
  /** Swap this slot's device with the next one up / down (priorities: reboot to apply). */
  const swap = async (other: CompassSlot | undefined) => {
    if (!other || !c.prioParam || !other.prioParam) return;
    if (await w.write(c.prioParam, other.devId)) await w.write(other.prioParam, c.devId);
  };
  const canMove = st.editable && !!c.prioParam;
  return (
    <tr className={get(c.names.use) === 0 ? "servo-disabled" : undefined}>
      <td className="servo-n">{c.n}</td>
      <td className="compass-order">
        <button disabled={!canMove || !props.up} aria-label={`Move compass ${c.n} up`} title="Higher priority (reboot to apply)" onClick={() => swap(props.up)}>
          ▲
        </button>
        <button disabled={!canMove || !props.down} aria-label={`Move compass ${c.n} down`} title="Lower priority (reboot to apply)" onClick={() => swap(props.down)}>
          ▼
        </button>
      </td>
      <td>
        <div>{describeCompass(c.devId)}</div>
        <div className="muted small">
          id {c.devId}
          {c.detected === false && <span className="warn-text"> · not found at the last boot</span>}
        </div>
      </td>
      <td className="servo-rev">
        <ParamCheck name={c.names.use} st={st} w={w} />
      </td>
      <td className="servo-rev">
        <ParamCheck name={c.names.external} st={st} w={w} />
      </td>
      <td>
        <ParamField name={c.names.orient} st={st} w={w} />
      </td>
      <td>
        {field > 0 ? (
          <span className={mg < FIELD_OK_MG[0] || mg > FIELD_OK_MG[1] ? "warn-text" : undefined} title={mg < FIELD_OK_MG[0] || mg > FIELD_OK_MG[1] ? "Unusual for Earth's field: interference, or a compass problem" : undefined}>
            {mg.toFixed(0)} mG
          </span>
        ) : (
          <span className="muted">–</span>
        )}
      </td>
      <td className={large ? "warn-text" : uncalibrated ? "muted" : undefined} title={large ? `Above ${LARGE_OFFSET} mG: metal, magnets or current-carrying wires near this compass?` : uncalibrated ? "Not calibrated" : undefined}>
        {ofs.every((o) => o !== undefined) ? (uncalibrated ? "not calibrated" : ofs.map((o) => fmt(Math.round(o!))).join(", ")) : "–"}
      </td>
    </tr>
  );
}

/** A 0 / 1 parameter as a check box, written straight away. */
function ParamCheck({ name, st, w }: { name: string; st: SetupState; w: ParamWriter }) {
  const p = st.s.byName.get(name);
  if (!p) return <span className="muted">–</span>;
  return <input type="checkbox" aria-label={name} checked={(w.value(p) ?? 0) !== 0} disabled={!st.editable} onChange={(e) => w.write(name, e.target.checked ? 1 : 0)} />;
}

/** One compass's calibration: progress, the sphere sections covered, then the result. */
function MagCalView(props: { cal: MagCal; slot: CompassSlot | undefined; fitLimit: number | undefined; orient: ParamMeta | undefined }) {
  const { cal, fitLimit } = props;
  const r = cal.report;
  const failed = isFailed(cal.status);
  const done = cal.status === "success";
  const filled = sectionsFilled(cal.sections);
  const orientName = (n: number) => props.orient?.values.find(([v]) => v === n)?.[1] ?? String(n);
  return (
    <div className={`magcal ${done ? "ok" : failed ? "bad" : ""}`}>
      <div className="magcal-head">
        <b>Compass {cal.compass + 1}</b>
        <span className="muted">{props.slot ? describeCompass(props.slot.devId) : ""}</span>
        <span className={done ? "good-text" : failed ? "bad-text" : undefined}>{STATUS_TEXT[cal.status]}</span>
        {cal.attempt > 1 && <span className="muted">attempt {cal.attempt}</span>}
      </div>
      <div className="magcal-bar" role="progressbar" aria-valuenow={cal.percent} aria-valuemin={0} aria-valuemax={100} aria-label={`Compass ${cal.compass + 1} progress`}>
        <span style={{ width: `${cal.percent}%` }} />
        <em>{cal.percent} %</em>
      </div>
      <div className="magcal-sections" title={`Sphere sections with samples: ${filled} / 80 (each square is one direction around the vehicle)`}>
        {Array.from({ length: 80 }, (_, i) => (
          <i key={i} className={(cal.sections[i >> 3] ?? 0) & (1 << (i & 7)) ? "on" : ""} />
        ))}
      </div>
      {r && (
        <div className="magcal-result">
          <span className={`setup-chip ${fitnessLevel(r.fitness, fitLimit)}`} title={`RMS of the fit, lower is better; the autopilot's limit is ${fitLimit ?? 16} (COMPASS_CAL_FIT)`}>
            Fitness {r.fitness.toFixed(1)}
          </span>
          <span title="New offsets (milligauss)" className={r.offsets.some((o) => Math.abs(o) > LARGE_OFFSET) ? "warn-text" : undefined}>
            Offsets {r.offsets.map((o) => o.toFixed(0)).join(", ")}
          </span>
          {r.scaleFactor > 0 && <span className="muted">Scale {r.scaleFactor.toFixed(2)}</span>}
          {r.oldOrientation !== r.newOrientation && (
            <span className="warn-text" title={`Confidence ${r.orientationConfidence.toFixed(1)}`}>
              Orientation {orientName(r.oldOrientation)} → {orientName(r.newOrientation)}
            </span>
          )}
          {done && <span className={r.autosaved ? "good-text" : "warn-text"}>{r.autosaved ? "Saved" : "Not saved yet: Accept"}</span>}
        </div>
      )}
    </div>
  );
}
