// Detail panels opened from the HUD's clickable widgets: pre-arm failures, EKF and vibration.
// Ordinary dock panels (DATA screen), so they move, tab, split or pop out like any other.
// Text panels, so they refresh at a few Hz (useThrottledStore), not every telemetry frame.
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../core/api";
import { useThrottledStore } from "../../core/store";
import { type LogMessage, messagesStore, vehicleStore } from "../../core/telemetry";
import { openVehiclePage } from "../../shell/navigation";
import { pageFixing } from "../../vehicle/prearmFixes";
import { RECENT_CLIP_MS, emptyClipHistory, recentClips, recordClips } from "./clipping";
import { terrainNote } from "./terrainNote";

/** While the panel is open, ask the autopilot to re-run its checks this often. */
const PREARM_RECHECK_MS = 5_000;
/** A failure shows this long after it was last reported. The panel re-runs the checks every
 *  5 s, so one still failing is reported again well within it; one that cleared drops out. */
export const PREARM_WINDOW_MS = 15_000;

function DetailPanel(props: { toolbar?: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="detail-panel">
      {props.toolbar && <div className="panel-toolbar">{props.toolbar}</div>}
      <div className="detail-body">{props.children}</div>
    </div>
  );
}

/** Messages that differ only in measured values ("heater temp low (33.8 < 40)") are one item.
 *  Small whole numbers are kept: they are instance numbers ("Compass 2", "GPS 1", "IMU3"). */
const sameKind = (text: string) => text.replace(/-?\d+\.\d+|-?\d{2,}/g, "#");

/** Distinct "PreArm: …" messages from this vehicle reported in the last PREARM_WINDOW_MS,
 *  newest first, without the "PreArm:" prefix. `messages` is newest first. */
export function recentPrearmFailures(messages: readonly LogMessage[], sysid: number | undefined, now: number) {
  const cutoff = now - PREARM_WINDOW_MS;
  const seen = new Set<string>();
  const out: { text: string; time: number }[] = [];
  for (const m of messages) {
    if (m.time < cutoff) break;
    if (m.source !== "vehicle" || m.sysid !== sysid || !/^prearm/i.test(m.text)) continue;
    const text = m.text.replace(/^prearm:?\s*/i, "");
    // Newest first, so the first of each kind is the latest (e.g. the current temperature).
    if (seen.has(sameKind(text))) continue;
    seen.add(sameKind(text));
    out.push({ text, time: m.time });
  }
  return out;
}

/** Opens the VEHICLE page where a failure is fixed, when there is one. */
function FixLink({ failure }: { failure: string }) {
  const page = pageFixing(failure);
  if (!page) return null;
  return (
    <button className="prearm-fix" onClick={() => openVehiclePage(page)} title="Open the VEHICLE page for this">
      Fix ›
    </button>
  );
}

export function PrearmPanel() {
  const v = useThrottledStore(vehicleStore, 250);
  const messages = useThrottledStore(messagesStore, 250);
  const sysid = v?.sysid;
  const canCheck = !!v && v.connected && !v.armed;

  const recheck = () => {
    if (sysid !== undefined) api.runPrearmChecks(sysid).catch(() => {});
  };
  useEffect(() => {
    if (!canCheck) return;
    recheck();
    const t = window.setInterval(recheck, PREARM_RECHECK_MS);
    return () => window.clearInterval(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [canCheck, sysid]);

  // Re-filter every second too, so a failure that stops being reported drops out on time even
  // when no new message arrives.
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, []);
  const failures = useMemo(() => recentPrearmFailures(messages, sysid, now), [messages, sysid, now]);

  let body: React.ReactNode;
  if (!v) body = <p className="muted">No vehicle connected.</p>;
  else if (!v.connected) body = <p className="muted">No data from the vehicle: whether it is ready to arm isn't known.</p>;
  else if (v.armed) body = <p className="muted">The vehicle is armed.</p>;
  else if (failures.length) {
    // "Waiting for terrain data" and the like: say what MCS knows about it.
    const terrain = failures.some((f) => /terrain/i.test(f.text)) ? terrainNote(v) : [];
    body = (
      <>
        <ul className="prearm-list">
          {failures.map((f) => (
            <li key={f.text}>
              {f.text} <FixLink failure={f.text} />
            </li>
          ))}
        </ul>
        {terrain.map((t) => (
          <p key={t} className="muted small">
            {t}
          </p>
        ))}
      </>
    );
  } else if (v.prearmOk === null) body = <p className="muted">Waiting for the vehicle's pre-arm state…</p>;
  else if (!v.prearmEnabled) body = <p className="muted">The vehicle isn't running pre-arm checks, so nothing here says it is ready.</p>;
  else if (v.prearmOk) body = <p className="ok-text">All pre-arm checks pass.</p>;
  else body = <p className="muted">Pre-arm checks are failing. Waiting for the reasons from the vehicle…</p>;

  return (
    <DetailPanel
      toolbar={
        canCheck && (
          <>
            <button onClick={recheck} title="Ask the autopilot to run its checks now">
              Re-check
            </button>
            <span className="muted small">Re-checks every {PREARM_RECHECK_MS / 1000} s while open</span>
          </>
        )
      }
    >
      {body}
    </DetailPanel>
  );
}

/** Horizontal bar 0..max with caution/bad coloring. */
function LevelBar(props: { label: string; value: number; max: number; caution: number; bad: number; fmt?: (n: number) => string }) {
  const { label, value, max, caution, bad } = props;
  const pct = Math.max(0, Math.min(100, (value / max) * 100));
  const cls = value < caution ? "good" : value < bad ? "caution" : "bad";
  return (
    <div className="level-row">
      <span className="level-label">{label}</span>
      <span className="level-track">
        <span className={`level-fill ${cls}`} style={{ width: `${pct}%` }} />
        <span className="level-mark" style={{ left: `${(caution / max) * 100}%` }} />
        <span className="level-mark" style={{ left: `${(bad / max) * 100}%` }} />
      </span>
      <span className="level-value">{props.fmt ? props.fmt(value) : value.toFixed(2)}</span>
    </div>
  );
}

// ArduPilot EKF_STATUS_FLAGS: what the estimator currently provides.
const EKF_FLAGS: [number, string][] = [
  [1, "Attitude"],
  [2, "Horizontal velocity"],
  [4, "Vertical velocity"],
  [8, "Horizontal position (relative)"],
  [16, "Horizontal position (absolute)"],
  [32, "Vertical position (absolute)"],
  [64, "Vertical position (above ground)"],
  [128, "Constant position mode"],
  [256, "Predicted horizontal position (relative)"],
  [512, "Predicted horizontal position (absolute)"],
];
const EKF_UNINITIALIZED = 1024;
const EKF_GPS_GLITCHING = 32768;

export function EkfPanel() {
  const v = useThrottledStore(vehicleStore, 250);
  const e = v?.ekf;
  const px4 = v?.firmware === "Px4";
  return (
    <DetailPanel>
      {!e ? (
        <p className="muted">No EKF status received from the vehicle yet.</p>
      ) : (
        <>
          <LevelBar label="Velocity" value={e.velocity} max={1.2} caution={0.5} bad={0.8} />
          <LevelBar label="Position (horiz)" value={e.posHoriz} max={1.2} caution={0.5} bad={0.8} />
          <LevelBar label="Position (vert)" value={e.posVert} max={1.2} caution={0.5} bad={0.8} />
          <LevelBar label="Compass" value={e.compass} max={1.2} caution={0.5} bad={0.8} />
          <LevelBar label="Terrain alt" value={e.terrain} max={1.2} caution={0.5} bad={0.8} />
          {!px4 && (
            <div className="ekf-flags">
              {(e.flags & EKF_UNINITIALIZED) !== 0 && <div className="bad-text">EKF not initialized</div>}
              {(e.flags & EKF_GPS_GLITCHING) !== 0 && <div className="bad-text">GPS glitching</div>}
              {EKF_FLAGS.map(([bit, name]) => (
                <div key={bit} className={(e.flags & bit) !== 0 ? "flag-on" : "flag-off"}>
                  {(e.flags & bit) !== 0 ? "✔" : "✖"} {name}
                </div>
              ))}
            </div>
          )}
        </>
      )}
    </DetailPanel>
  );
}

export function VibePanel() {
  const v = useThrottledStore(vehicleStore, 250);
  const vb = v?.vibration;
  const fmt = (n: number) => n.toFixed(1);
  // Re-check every second too, so "+N in 10 s" clears once clipping stops, even with no new data.
  const [, setNow] = useState(Date.now);
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, []);
  const history = useRef(emptyClipHistory());
  const counts = vb ? [vb.clip0, vb.clip1, vb.clip2] : null;
  // recordClips is a no-op for counts already seen, so recording during render is safe.
  if (counts) history.current = recordClips(history.current, v?.sysid, Date.now(), counts);
  const recent = counts ? recentClips(history.current, Date.now()) : null;
  const seconds = recent ? Math.max(1, Math.round(recent.spanMs / 1000)) : 0;
  return (
    <DetailPanel>
      {!vb ? (
        <p className="muted">No vibration data received from the vehicle yet.</p>
      ) : (
        <>
          <LevelBar label="X" value={vb.x} max={90} caution={30} bad={60} fmt={fmt} />
          <LevelBar label="Y" value={vb.y} max={90} caution={30} bad={60} fmt={fmt} />
          <LevelBar label="Z" value={vb.z} max={90} caution={30} bad={60} fmt={fmt} />
          <div className="clip-row">
            <span>Clipping</span>
            {[vb.clip0, vb.clip1, vb.clip2].map((count, i) => {
              const rise = recent?.rise[i] ?? 0;
              return (
                <span
                  key={i}
                  className={count ? "bad-text" : ""}
                  title={`IMU${i + 1}: clipped ${count} times since the vehicle started, ${rise} in the last ${seconds} s`}
                >
                  IMU{i + 1} {count}
                  {rise > 0 && (
                    <b className="clip-recent">
                      {" "}
                      +{rise} in {seconds} s
                    </b>
                  )}
                </span>
              );
            })}
          </div>
          <p className="muted small">
            Below 30 is good, above 60 is a problem. Clipping counts are since the vehicle started and should stay at 0; +N in {RECENT_CLIP_MS / 1000} s means
            that IMU is clipping now.
          </p>
        </>
      )}
    </DetailPanel>
  );
}
