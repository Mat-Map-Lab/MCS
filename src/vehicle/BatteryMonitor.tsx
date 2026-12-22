// VEHICLE > Battery Monitor (ArduPilot), after Mission Planner's Battery Monitor page: the monitor
// type, sensor pins and scaling, capacity, and calibration from a measured voltage / current.
// Beyond Mission Planner: every monitor the vehicle has (not only the first two), each with its
// live reading and cell voltages; calibrating the current from the mAh a charger put back; the
// failsafe thresholds per cell on a gauge with the voltage now; and a reboot reminder after
// changes that need one.
import { Trans } from "@lingui/react/macro";
import { t } from "@lingui/core/macro";
import { useState } from "react";
import { useSetting } from "../core/settings";
import type { Battery } from "../core/types";
import { fmt } from "./FullParamTree";
import { CELLS_KEY, MIN_AMPS, MIN_MAH, MIN_VOLTS, type Monitor, ampPerVoltName, corrected, guessCells, monitors, reading, toMah } from "./battery";
import { ParamField, Px4Note, RebootBanner, type SetupState, SetupSection, SetupToolbar, useParamWriter, useSetupState, type ParamWriter } from "./setupKit";

export function BatteryMonitor() {
  const st = useSetupState(250);
  const w = useParamWriter(t`Battery Monitor`);
  const [shown, setShown] = useState<Set<number>>(new Set([0]));
  if (st.firmware === "Px4") return <Px4Note what={t`Battery monitor setup`} />;

  const get = (name: string) => w.value(st.s.byName.get(name));
  const all = monitors(get);
  const visible = all.filter((m) => m.type !== 0 || shown.has(m.index));
  const hidden = all.filter((m) => m.type === 0 && !shown.has(m.index));

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what={t`battery monitors`}>
        {hidden.length > 0 && (
          <select
            aria-label={t`Set up another battery monitor`}
            value=""
            onChange={(e) => setShown((s) => new Set(s).add(Number(e.target.value)))}
            title={t`Monitors that are off: pick one to set it up`}
          >
            <option value="">{t`+ Another battery monitor…`}</option>
            {hidden.map((m) => {
              const n = m.index + 1;
              const prefix = m.prefix;
              return (
                <option key={m.index} value={m.index}>
                  {t`Battery ${n} (${prefix}_)`}
                </option>
              );
            })}
          </select>
        )}
      </SetupToolbar>
      <div className="setup-scroll">
        <RebootBanner st={st} />
        {all.length === 0 && (
          <div className="panel-empty">
            {st.s.params.length ? t`No battery monitor parameters (BATT_MONITOR).` : t`Read the parameters to see the battery monitors.`}
          </div>
        )}
        {visible.map((m) => (
          <MonitorCard key={m.prefix} m={m} st={st} w={w} />
        ))}
      </div>
    </div>
  );
}

function MonitorCard({ m, st, w }: { m: Monitor; st: SetupState; w: ParamWriter }) {
  const p = m.prefix;
  const has = (name: string) => st.s.byName.has(name);
  const get = (name: string) => w.value(st.s.byName.get(name));
  const b = st.live ? reading(st.vehicle, m.index) : null;
  const { cells, cellsGuessed, setCells } = useCells(p, b);
  const off = m.type === 0;
  const anyOf = (...names: string[]) => names.some(has);
  const n = m.index + 1;

  return (
    <SetupSection
      className="batt-card"
      title={
        <>
          <Trans>
            Battery {n} <span className="muted">({p}_)</span>
          </Trans>
        </>
      }
      aside={<ParamField name={`${p}_MONITOR`} label={t({ message: "Monitor", context: "battery monitor type field" })} st={st} w={w} />}
    >
      {off ? (
        <div className="muted">
          <Trans>Off. Pick the kind of monitor to set it up; its settings appear after a reboot and Refresh Params.</Trans>
        </div>
      ) : (
        <>
          <LiveReading b={b} cells={cells} cellsGuessed={cellsGuessed} onCells={setCells} capacity={get(`${p}_CAPACITY`)} />
          {!anyOf(`${p}_VOLT_PIN`, `${p}_VOLT_MULT`, `${p}_CAPACITY`) && (
            <div className="warn-text">
              <Trans>This monitor's settings aren't in the parameter list yet: reboot the autopilot, then Refresh Params.</Trans>
            </div>
          )}
          <div className="batt-grid">
            <div>
              <h4>
                <Trans context="battery monitor: sensor settings">Sensor</Trans>
              </h4>
              <ParamField name={`${p}_VOLT_PIN`} label={t`Voltage pin`} st={st} w={w} />
              <ParamField name={`${p}_CURR_PIN`} label={t`Current pin`} st={st} w={w} />
              <ParamField name={`${p}_VOLT_MULT`} label={t`Voltage multiplier`} st={st} w={w} />
              <ParamField name={ampPerVoltName(p, has)} label={t`Amps per volt`} st={st} w={w} />
              <ParamField name={`${p}_AMP_OFFSET`} label={t`Current offset`} st={st} w={w} />
              <ParamField name={`${p}_CAPACITY`} label={t({ message: "Capacity", context: "battery capacity field" })} st={st} w={w} />
            </div>
            <Calibrate p={p} b={b} st={st} w={w} />
            <BatteryFailsafe p={p} b={b} cells={cells} st={st} w={w} />
          </div>
        </>
      )}
    </SetupSection>
  );
}

/** A monitor's cell count: the one typed (saved per monitor), else the cells it measures, else a
 *  guess from the voltage. Shared by Battery Monitor and Failsafes. */
export function useCells(p: string, b: Battery | null) {
  const [cellsSaved, setCellsSaved] = useSetting<Record<string, number>>(CELLS_KEY, {});
  const cells = cellsSaved[p] || b?.cells.length || (b ? guessCells(b.voltage) : null) || null;
  const cellsGuessed = !cellsSaved[p] && !b?.cells.length;
  const setCells = (n: number | null) => {
    const next = { ...cellsSaved };
    if (n) next[p] = n;
    else delete next[p];
    setCellsSaved(next);
  };
  return { cells, cellsGuessed, setCells };
}

function LiveReading(props: {
  b: Battery | null;
  cells: number | null;
  cellsGuessed: boolean;
  onCells: (n: number | null) => void;
  capacity: number | undefined;
}) {
  const { b, cells } = props;
  if (!b)
    return (
      <div className="muted batt-live">
        <Trans>No reading from this monitor (connected, and rebooted since it was set up?).</Trans>
      </div>
    );
  const used = b.consumed !== null ? toMah(b.consumed) : null;
  const perCell = cells ? (b.voltage / cells).toFixed(2) : "";
  const mah = used !== null ? used.toFixed(0) : "";
  const capacity = props.capacity ? fmt(props.capacity) : "";
  const remaining = b.remaining;
  return (
    <div className="batt-live">
      <span className="batt-big">{b.voltage.toFixed(2)} V</span>
      {cells && <span className="muted">{t`${perCell} V / cell`}</span>}
      <span className="batt-big">{b.current !== null ? `${b.current.toFixed(1)} A` : "– A"}</span>
      {used !== null && (
        <span>
          {props.capacity ? (
            <Trans>
              {mah} mAh used<span className="muted"> of {capacity}</span>
            </Trans>
          ) : (
            t`${mah} mAh used`
          )}
        </span>
      )}
      {remaining !== null && <span>{t`${remaining} % left`}</span>}
      {b.temperature !== null && <span>{(b.temperature - 273.15).toFixed(0)} °C</span>}
      <label className="setup-field" title={props.cellsGuessed ? t`Guessed from the voltage: type the real count` : t`Cell count (for the per-cell voltages)`}>
        <span className="setup-field-label">
          <Trans context="battery cell count">Cells</Trans>
        </span>
        <select
          aria-label={t`Cell count`}
          value={props.cellsGuessed ? "" : String(cells ?? "")}
          onChange={(e) => props.onCells(e.target.value ? Number(e.target.value) : null)}
        >
          <option value="">{cells ? t`${cells}S (guess)` : "?"}</option>
          {Array.from({ length: 14 }, (_, i) => i + 1).map((n) => (
            <option key={n} value={n}>
              {n}S
            </option>
          ))}
        </select>
      </label>
      {b.cells.length > 0 && (
        <span className="batt-cells" title={t`Each cell (the monitor measures them)`}>
          {b.cells.map((c, i) => (
            <i key={i} className={Math.max(...b.cells) - c > 0.1 ? "warn-text" : undefined}>
              {c.toFixed(2)}
            </i>
          ))}
        </span>
      )}
    </div>
  );
}

/** Calibrate the scaling from what a meter (or the charger) says. */
function Calibrate({ p, b, st, w }: { p: string; b: Battery | null; st: SetupState; w: ParamWriter }) {
  const has = (name: string) => st.s.byName.has(name);
  const get = (name: string) => w.value(st.s.byName.get(name));
  const [volts, setVolts] = useState("");
  const [amps, setAmps] = useState("");
  const [charged, setCharged] = useState("");
  const [usedTyped, setUsedTyped] = useState("");
  const num = (text: string) => Number(text.trim().replace(",", "."));
  const vName = `${p}_VOLT_MULT`;
  const aName = ampPerVoltName(p, has);
  const vMult = get(vName);
  const aPer = get(aName);
  const usedLive = b?.consumed != null ? toMah(b.consumed) : null;
  const used = usedTyped.trim() ? num(usedTyped) : (usedLive ?? NaN);

  const newV = vMult !== undefined && b && volts ? corrected(vMult, b.voltage, num(volts), MIN_VOLTS) : null;
  const newA = aPer !== undefined && b?.current != null && amps ? corrected(aPer, b.current, num(amps), MIN_AMPS) : null;
  const newC = aPer !== undefined && charged ? corrected(aPer, used, num(charged), MIN_MAH) : null;
  const can = st.editable && !!b;
  const setLabel = (name: string, next: number) => {
    const param = name.replace(`${p}_`, "");
    const value = fmt(Number(next.toPrecision(6)));
    return t`Set ${param} = ${value}`;
  };
  const monitorVolts = b ? b.voltage.toFixed(2) : "–";
  const monitorAmps = b?.current != null ? b.current.toFixed(2) : "–";

  const row = (
    label: string,
    value: string,
    set: (text: string) => void,
    unit: string,
    name: string,
    next: number | null,
    hint: string,
    reportedTooSmall: boolean,
  ) => (
    <div className="batt-cal-row" title={hint}>
      <label className="setup-field">
        <span className="setup-field-label">{label}</span>
        <input className="param-value setup-num" aria-label={label} value={value} onChange={(e) => set(e.target.value)} disabled={!can} />
        <span className="muted setup-unit">{unit}</span>
      </label>
      {next !== null ? (
        <button
          className="primary"
          disabled={!can}
          onClick={async () => {
            if (await w.write(name, Number(next.toPrecision(6)))) set("");
          }}
        >
          {setLabel(name, next)}
        </button>
      ) : (
        value && <span className="muted">{reportedTooSmall ? t`reading too small to calibrate from` : "–"}</span>
      )}
    </div>
  );

  return (
    <div>
      <h4>
        <Trans>Calibrate from a measurement</Trans>
      </h4>
      {!b && (
        <div className="muted">
          <Trans>Needs a live reading.</Trans>
        </div>
      )}
      {has(vName) &&
        row(
          t`Measured voltage`,
          volts,
          setVolts,
          "V",
          vName,
          newV,
          t`What a voltmeter reads across the battery now (the monitor says ${monitorVolts} V)`,
          !!b && b.voltage < MIN_VOLTS,
        )}
      {has(aName) &&
        b?.current != null &&
        row(
          t`Measured current`,
          amps,
          setAmps,
          "A",
          aName,
          newA,
          t`What a clamp meter / power meter reads now, with a load drawing at least ${MIN_AMPS} A (the monitor says ${monitorAmps} A)`,
          b.current < MIN_AMPS,
        )}
      {has(aName) && (
        <>
          {row(
            t`Charger put back`,
            charged,
            setCharged,
            "mAh",
            aName,
            newC,
            t`After a flight: the mAh the charger put back into this battery, against the mAh the vehicle counted`,
            !(used >= MIN_MAH),
          )}
          <label className="setup-field batt-used" title={t`The mAh the vehicle counted for that flight (from its reading now, or type it from the log / OSD)`}>
            <span className="setup-field-label">
              <Trans>…the vehicle counted</Trans>
            </span>
            <input
              className="param-value setup-num"
              aria-label={t`mAh the vehicle counted`}
              value={usedTyped}
              placeholder={usedLive !== null ? usedLive.toFixed(0) : ""}
              onChange={(e) => setUsedTyped(e.target.value)}
              disabled={!st.editable}
            />
            <span className="muted setup-unit">mAh</span>
          </label>
        </>
      )}
    </div>
  );
}

/** Low / critical thresholds and actions, with the voltages per cell and a gauge of the
 *  voltage now against them. The one editor of a monitor's failsafe: VEHICLE › Battery Monitor
 *  and VEHICLE › Failsafes both embed it (mcs-features). */
export function BatteryFailsafe({ p, b, cells, st, w }: { p: string; b: Battery | null; cells: number | null; st: SetupState; w: ParamWriter }) {
  const get = (name: string) => w.value(st.s.byName.get(name));
  const low = get(`${p}_LOW_VOLT`);
  const crit = get(`${p}_CRT_VOLT`);
  const perCell = (v: number | undefined) => {
    const volts = cells && v ? (v / cells).toFixed(2) : "";
    return volts ? t`${volts} V/cell` : "";
  };
  const lowest = cells ? (cells * 3).toFixed(1) : "";
  const highest = cells ? (cells * 4.35).toFixed(1) : "";
  const now = b ? b.voltage.toFixed(2) : "";
  const marks = [crit, low, b?.voltage].filter((x): x is number => !!x && x > 0);
  const top = cells ? cells * 4.35 : Math.max(...marks, 1) * 1.15;
  const bottom = cells ? cells * 3.0 : Math.min(...marks, top) * 0.85;
  const at = (v: number) => `${Math.max(0, Math.min(1, (v - bottom) / (top - bottom))) * 100}%`;
  return (
    <div className="batt-fs" data-monitor={p}>
      <h4>
        <Trans context="battery failsafe settings heading">Failsafe</Trans>
      </h4>
      <div className="batt-fs-row">
        <ParamField name={`${p}_LOW_VOLT`} label={t`Low voltage`} st={st} w={w} />
        <span className="muted small">{perCell(low)}</span>
      </div>
      <div className="batt-fs-row">
        <ParamField name={`${p}_CRT_VOLT`} label={t`Critical voltage`} st={st} w={w} />
        <span className="muted small">{perCell(crit)}</span>
      </div>
      <ParamField name={`${p}_LOW_MAH`} label={t`Low remaining`} st={st} w={w} />
      <ParamField name={`${p}_CRT_MAH`} label={t`Critical remaining`} st={st} w={w} />
      <ParamField name={`${p}_FS_LOW_ACT`} label={t`Low action`} st={st} w={w} />
      <ParamField name={`${p}_FS_CRT_ACT`} label={t`Critical action`} st={st} w={w} />
      <ParamField name={`${p}_FS_VOLTSRC`} label={t`Voltage used`} st={st} w={w} />
      <ParamField name={`${p}_ARM_VOLT`} label={t`Arm only above`} st={st} w={w} />
      {marks.length > 0 && (
        <div className="batt-gauge" title={cells ? t`${cells}S: ${lowest} V (3.0 V/cell) to ${highest} V (4.35 V/cell)` : undefined}>
          {crit ? <span className="batt-zone crit" style={{ width: at(crit) }} /> : null}
          {low ? <span className="batt-zone low" style={{ left: crit ? at(crit) : 0, width: `calc(${at(low)} - ${crit ? at(crit) : "0%"})` }} /> : null}
          {b && <span className="batt-needle" style={{ left: at(b.voltage) }} title={t`${now} V now`} />}
        </div>
      )}
    </div>
  );
}
