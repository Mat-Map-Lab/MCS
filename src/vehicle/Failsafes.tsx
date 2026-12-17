// VEHICLE > Failsafes (ArduPilot), after Mission Planner's FailSafe page: radio, GCS, EKF, battery
// and geofence failsafes on one page instead of scattered across the parameter tree. Built from
// the parameters the vehicle has (Copter, Plane, Rover and Sub each name them their own way).
// Beyond Mission Planner: the "failsafe flow", each failsafe drawn as trigger → stages → action
// with how close the vehicle is to tripping it now, the ones that are off shown as gaps, and a
// rehearsal of a lost link on a time line (which action the vehicle would be in, second by second).
// The battery failsafe is Battery Monitor's own editor (BatteryFailsafe), not a copy.
import { Fragment, useEffect, useState } from "react";
import { GCS_SYSID_DEFAULT, GCS_SYSID_KEY, validGcsSysid } from "../core/gcsSysid";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { linkStore } from "../core/telemetry";
import { joystickStore } from "../joystick/joystick";
import { GcsSysidSetting } from "../system/GcsSysidSetting";
import { BatteryFailsafe, useCells } from "./BatteryMonitor";
import { type Monitor, monitors, reading } from "./battery";
import { gcsFailsafeReport, gcsFailsafeStore } from "./gcsFailsafeReports";
import { type GroupId, type Lane, type Live, groups, labelFrom, lanes, liveCheck, rehearsalSpan, stageAt } from "./failsafeFlow";
import { ParamField, Px4Note, RebootBanner, type SetupState, SetupSection, SetupToolbar, type ParamWriter, useParamWriter, useSetupState } from "./setupKit";

/** The live check of a list that isn't the shown vehicle's: its readings can't be compared. */
const NOT_THIS_VEHICLE: Live = { text: "Not this vehicle's parameters", tripped: null };

/** Rehearsal speed: seconds of failsafe time per real second. */
const SPEED = 4;
const TICK_MS = 100;

export function Failsafes() {
  const st = useSetupState(250);
  const w = useParamWriter("Failsafes");
  const [, setPage] = useSetting<string>("vehicle.page", "accel");
  const [flash, setFlash] = useState<GroupId | null>(null);
  if (st.firmware === "Px4") return <Px4Note what="Failsafe setup" />;

  const has = (name: string) => st.s.byName.has(name);
  const get = (name: string) => w.value(st.s.byName.get(name));
  // The flow says what the vehicle will do: only values it has confirmed, not ones being written.
  const confirmed = (name: string) => st.s.byName.get(name)?.value;
  const gs = groups(has);
  const ls = lanes(confirmed, labelFrom(st.meta));
  const batts = monitors(get);
  const jump = (id: GroupId) => {
    document.getElementById(`fs-${id}`)?.scrollIntoView?.({ behavior: "smooth", block: "start" });
    setFlash(id);
    window.setTimeout(() => setFlash((f) => (f === id ? null : f)), 1200);
  };
  const section = (id: GroupId) => `fs-section ${flash === id ? "flash" : ""}`;
  const before = gs.filter((g) => g.id === "radio" || g.id === "gcs" || g.id === "ekf");
  const after = gs.filter((g) => g.id === "fence" || g.id === "other");

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what="failsafes" />
      <div className="setup-scroll">
        <RebootBanner st={st} />
        {!st.s.params.length ? (
          <div className="panel-empty">Read the parameters to see the failsafes.</div>
        ) : !ls.length && !gs.length ? (
          <div className="panel-empty">No failsafe parameters in this vehicle's list.</div>
        ) : (
          <FailsafeFlow ls={ls} get={confirmed} st={st} pending={w.writing.size > 0} onJump={jump} />
        )}
        {before.map((g) => (
          <div key={g.id} id={`fs-${g.id}`} className={section(g.id)}>
            <SetupSection title={g.title}>
              <div className="muted small fs-blurb">{g.blurb}</div>
              <div className="fs-fields">
                {g.fields.map((f) => (
                  <ParamField key={f.name} name={f.name} label={f.label} bits={f.bits} st={st} w={w} />
                ))}
              </div>
              {/* MCS's own id changes the open link: only beside the connected vehicle's list. */}
              {g.id === "gcs" && st.editable && <GcsSysidSetting />}
            </SetupSection>
          </div>
        ))}
        {batts.length > 0 && (
          <div id="fs-battery" className={section("battery")}>
            <SetupSection
              title="Battery"
              aside={
                <button onClick={() => setPage("battery")} title="Monitor type, sensor scaling and calibration">
                  Battery Monitor ›
                </button>
              }
            >
              <div className="muted small fs-blurb">
                Each monitor's low and critical levels and what the vehicle does at each (the same settings as on Battery Monitor).
              </div>
              <div className="fs-batts">
                {batts.map((m) =>
                  m.type === 0 ? (
                    m.index === 0 && (
                      <div key={m.prefix} className="warn-text">
                        Battery 1 has no monitor: the battery failsafe can't work. Set it up on Battery Monitor.
                      </div>
                    )
                  ) : (
                    <MonitorFailsafe key={m.prefix} m={m} st={st} w={w} />
                  ),
                )}
              </div>
            </SetupSection>
          </div>
        )}
        {after.map((g) => (
          <div key={g.id} id={`fs-${g.id}`} className={section(g.id)}>
            <SetupSection title={g.title}>
              <div className="muted small fs-blurb">{g.blurb}</div>
              <div className="fs-fields">
                {g.fields.map((f) => (
                  <ParamField key={f.name} name={f.name} label={f.label} bits={f.bits} st={st} w={w} />
                ))}
              </div>
            </SetupSection>
          </div>
        ))}
      </div>
    </div>
  );
}

function MonitorFailsafe({ m, st, w }: { m: Monitor; st: SetupState; w: ParamWriter }) {
  const b = st.live ? reading(st.vehicle, m.index) : null;
  const { cells } = useCells(m.prefix, b);
  return (
    <div className="fs-batt">
      <div className="fs-batt-title">
        Battery {m.index + 1} <span className="muted">({m.prefix}_)</span>
      </div>
      <BatteryFailsafe p={m.prefix} b={b} cells={cells} st={st} w={w} />
    </div>
  );
}

/**
 * Every failsafe as a lane: what trips it (and where the vehicle stands against that now), then
 * each stage and its action. Off failsafes are gaps ("nothing happens"). Rehearse plays a lost
 * link: the radio and GCS lanes light up the stage the vehicle would be in at each second.
 */
function FailsafeFlow(props: { ls: Lane[]; get: (name: string) => number | undefined; st: SetupState; pending: boolean; onJump: (id: GroupId) => void }) {
  const { ls, st } = props;
  const span = rehearsalSpan(ls);
  const [savedGcsId] = useSetting<unknown>(GCS_SYSID_KEY, GCS_SYSID_DEFAULT);
  const reports = useStore(gcsFailsafeStore);
  const link = useStore(linkStore).link;
  const report = st.vehicle ? gcsFailsafeReport(st.vehicle.sysid, reports, link) : undefined;
  const joystick = useStore(joystickStore).active;
  const gcs = { gcsId: validGcsSysid(savedGcsId) ?? GCS_SYSID_DEFAULT, report, joystick };
  const [t, setT] = useState<number | null>(null);
  const [playing, setPlaying] = useState(false);
  const rehearsing = t !== null;
  const timed = ls.filter((l) => l.timed && l.on);

  useEffect(() => {
    if (!playing) return;
    const id = window.setInterval(() => setT((x) => Math.min(span, (x ?? 0) + (SPEED * TICK_MS) / 1000)), TICK_MS);
    return () => window.clearInterval(id);
  }, [playing, span]);
  useEffect(() => {
    if (playing && t !== null && t >= span) setPlaying(false);
  }, [playing, t, span]);

  const controls = (
    <span className="fs-rehearse">
      <button
        className="fs-play"
        disabled={!timed.length}
        title={
          timed.length ? `Play a lost link at ${SPEED}× speed: watch which action the radio and GCS failsafes take, and when` : "No radio or GCS failsafe is on"
        }
        onClick={() => {
          if (playing) setPlaying(false);
          else {
            if (t === null || t >= span) setT(0);
            setPlaying(true);
          }
        }}
      >
        {playing ? "■ Pause" : "▶ Rehearse lost link"}
      </button>
      <input
        type="range"
        aria-label="Seconds since the link was lost"
        min={0}
        max={span}
        step={0.1}
        value={t ?? 0}
        disabled={!timed.length}
        onChange={(e) => {
          setPlaying(false);
          setT(Number(e.target.value));
        }}
      />
      <span className="fs-clock">{rehearsing ? `T+${t.toFixed(1)} s` : ""}</span>
      <button
        disabled={!rehearsing}
        onClick={() => {
          setPlaying(false);
          setT(null);
        }}
        title="Back to the live view"
      >
        Live
      </button>
    </span>
  );

  return (
    <SetupSection title="Failsafe flow" aside={controls} className="fs-flow-section">
      <div className="muted small fs-blurb">
        {rehearsing
          ? "Rehearsal: the radio and the GCS link were lost at T+0. Lit: what the vehicle would be doing now (armed and flying)."
          : "What trips each failsafe, then what the vehicle does. A dashed lane is a gap: nothing happens. Click a failsafe to go to its settings."}
        {props.pending && <span className="warn-text"> Writing to the vehicle: the flow shows its values until it confirms the new ones.</span>}
        {!st.editable && st.s.params.length > 0 && <span className="warn-text"> These parameters aren't the connected vehicle's: no live checks.</span>}
      </div>
      <div className={`fs-flow ${rehearsing ? "rehearsing" : ""}`}>
        {ls.map((lane) => (
          <FlowLane
            key={lane.key}
            lane={lane}
            live={st.editable ? liveCheck(lane, props.get, st.vehicle, gcs) : NOT_THIS_VEHICLE}
            t={t}
            span={span}
            onJump={props.onJump}
          />
        ))}
      </div>
    </SetupSection>
  );
}

function FlowLane({ lane, live, t, span, onJump }: { lane: Lane; live: Live; t: number | null; span: number; onJump: (id: GroupId) => void }) {
  const rehearsing = t !== null;
  const now = rehearsing && lane.timed ? stageAt(lane, t) : -1;
  const dot = !lane.on ? "off" : live.tripped ? "tripped" : live.tripped === false ? "ok" : "unknown";
  const asleep = rehearsing && !lane.timed;
  return (
    <div className={`fs-lane ${lane.on ? "" : "off"} ${live.tripped && !rehearsing ? "tripped" : ""} ${asleep ? "asleep" : ""}`} data-lane={lane.key}>
      <button className="fs-trigger" onClick={() => onJump(lane.id)} title="Go to its settings">
        <span className="fs-trigger-head">
          <span className={`fs-dot ${dot}`} />
          <b>{lane.title}</b>
        </span>
        <span className="muted small">{lane.trigger}</span>
        <span className="small fs-live">{rehearsing && lane.timed ? (lane.on ? "lost at T+0" : "") : live.text}</span>
      </button>
      <div className="fs-chain">
        {lane.on ? (
          lane.stages.map((s, i) => (
            <Fragment key={i}>
              <span className={`fs-arrow ${rehearsing && lane.timed && i <= now ? "done" : ""}`}>{s.when}</span>
              <span
                className={`fs-stage ${i === lane.stages.length - 1 ? "last" : ""} ${i === now ? "now" : ""} ${rehearsing && lane.timed && i < now ? "past" : ""}`}
              >
                {s.action}
              </span>
            </Fragment>
          ))
        ) : (
          <>
            <span className="fs-arrow gap">off</span>
            <span className="fs-stage none">Nothing happens</span>
          </>
        )}
        {rehearsing && lane.timed && lane.on && now === -1 && <span className="muted small fs-wait">still flying as before…</span>}
        {lane.note && <span className="muted small fs-note">{lane.note}</span>}
      </div>
      {rehearsing && lane.timed && lane.on && (
        <div className="fs-timeline" aria-hidden>
          {lane.stages.map((s, i) =>
            s.at !== undefined ? (
              <span key={i} className={`fs-tick ${i <= now ? "done" : ""}`} style={{ left: `${(s.at / span) * 100}%` }} title={`${s.action} at T+${s.at} s`} />
            ) : null,
          )}
          <span className="fs-fill" style={{ width: `${(t / span) * 100}%` }} />
        </div>
      )}
    </div>
  );
}
