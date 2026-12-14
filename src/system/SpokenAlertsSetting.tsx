// SYSTEM > Settings > Spoken alerts: what MCS reads out (core/spokenAlerts.ts) and in which voice
// (core/speech.ts, also logic functions' "Say"). The only place either is edited.
import { useEffect, useState } from "react";
import { canSpeak, speak, useVoiceSetting, voices } from "../core/speech";
import { SEVERITY_CHOICES, type SpokenAlerts, useSpokenAlerts } from "../core/spokenAlerts";
import { unit, useUnits } from "../core/units";
import { UnitInput } from "../shell/UnitInput";
import "./system.css";

type Flag = "armed" | "mode" | "failsafe" | "battery" | "waypoint" | "link" | "joystick";

const FLAGS: { key: Flag; label: string; hint: string }[] = [
  { key: "armed", label: "Armed / disarmed", hint: "\"Armed\", \"Disarmed\"" },
  { key: "mode", label: "Flight mode changes", hint: "\"Mode Loiter\"" },
  { key: "failsafe", label: "Failsafes", hint: "The autopilot going into a failsafe (critical or emergency state), a fence breach, and any vehicle message about a failsafe" },
  { key: "battery", label: "Low battery", hint: "When it falls to the levels below; again every minute while armed" },
  { key: "waypoint", label: "Waypoint reached", hint: "\"Waypoint 3\"" },
  { key: "link", label: "Link lost / regained", hint: "Heartbeats from a vehicle stop or come back" },
  { key: "joystick", label: "Joystick off by itself", hint: "The joystick was unplugged, the link was lost or one of its buttons turned it off (Joystick panel)" },
];

function useVoices(): SpeechSynthesisVoice[] {
  const [list, setList] = useState(voices);
  useEffect(() => {
    if (!canSpeak()) return;
    const update = () => setList(voices());
    window.speechSynthesis.addEventListener("voiceschanged", update);
    return () => window.speechSynthesis.removeEventListener("voiceschanged", update);
  }, []);
  return list;
}

export function SpokenAlertsSetting() {
  const [s, setS] = useSpokenAlerts();
  const [voice, setVoice] = useVoiceSetting();
  const units = useUnits();
  const list = useVoices();
  const set = (part: Partial<SpokenAlerts>) => setS({ ...s, ...part });
  const off = !s.enabled;
  const num = (v: string, max: number) => Math.min(max, Math.max(0, Number(v) || 0));
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>Spoken alerts</h3>
        <button onClick={() => speak("Mode Loiter. Battery low, 20 percent")} disabled={!canSpeak()} title="Say a sample line in the chosen voice">
          Test voice
        </button>
      </div>
      <div className="system-choices">
        <label className="system-choice">
          <input type="checkbox" checked={s.enabled} onChange={(e) => set({ enabled: e.target.checked })} />
          <span className="system-choice-text">
            <b>Read out vehicle alerts</b>
            <span className="muted small">
              Said as they happen, for every connected vehicle ("Vehicle 2, Armed" when there is more than one). Not
              while a telemetry log is played back. Logic functions' "Say" action is spoken either way.
            </span>
          </span>
        </label>
        <div className="system-spoken-list">
          {FLAGS.map((f) => (
            <label key={f.key} className="system-choice">
              <input type="checkbox" disabled={off} checked={s[f.key]} onChange={(e) => set({ [f.key]: e.target.checked })} />
              <span className="system-choice-text">
                {f.label}
                <span className="muted small">{f.hint}</span>
              </span>
            </label>
          ))}
        </div>
      </div>
      <div className="system-units">
        <label className="system-unit-row">
          <span className="system-unit-label">
            Vehicle messages
            <span className="muted small">Messages from the autopilot (as on the Messages tab) this severe or more; the same one at most once a minute</span>
          </span>
          <select disabled={off} value={s.messages} onChange={(e) => set({ messages: Number(e.target.value) })}>
            {SEVERITY_CHOICES.map((c) => <option key={c.value} value={c.value}>{c.label}</option>)}
          </select>
          <span />
        </label>
        <div className="system-unit-row">
          <span className="system-unit-label">
            Low battery at
            <span className="muted small">Percent left and / or volts; 0 turns that one off</span>
          </span>
          <span className="system-caution">
            <input className="num" type="number" min={0} max={100} step={1} style={{ width: 60 }} disabled={off || !s.battery} aria-label="Low battery percent"
              value={s.batteryPercent} onChange={(e) => set({ batteryPercent: num(e.target.value, 100) })} />
            <span className="muted">%</span>
            <input className="num" type="number" min={0} max={100} step={0.1} style={{ width: 60 }} disabled={off || !s.battery} aria-label="Low battery volts"
              value={s.batteryVoltage} onChange={(e) => set({ batteryVoltage: num(e.target.value, 100) })} />
            <span className="muted">V</span>
          </span>
          <span />
        </div>
        <label className="system-unit-row">
          <span className="system-unit-label">
            Altitude callout every
            <span className="muted small">Altitude above home while armed ("Altitude 400 feet"); empty or 0: off</span>
          </span>
          <span className="system-caution">
            <UnitInput q="alt" value={s.altStep || null} decimals={0} disabled={off} placeholder="Off" style={{ width: 80 }}
              onChange={(m) => set({ altStep: m && m > 0 ? m : 0 })} />
            <span className="muted">{unit("alt", units).label}</span>
          </span>
          <span />
        </label>
        <label className="system-unit-row">
          <span className="system-unit-label">
            Distance callout every
            <span className="muted small">Distance from home while armed ("Distance 500 meters"); empty or 0: off</span>
          </span>
          <span className="system-caution">
            <UnitInput q="dist" value={s.distStep || null} decimals={2} disabled={off} placeholder="Off" style={{ width: 80 }}
              onChange={(m) => set({ distStep: m && m > 0 ? m : 0 })} />
            <span className="muted">{unit("dist", units).label}</span>
          </span>
          <span />
        </label>
        <label className="system-unit-row">
          <span className="system-unit-label">
            Voice
            <span className="muted small">The voices installed in Windows</span>
          </span>
          <select value={voice.voice} onChange={(e) => setVoice({ ...voice, voice: e.target.value })}>
            <option value="">Windows default</option>
            {list.map((v) => <option key={v.name} value={v.name}>{v.name}</option>)}
          </select>
          <span />
        </label>
        <label className="system-unit-row">
          <span className="system-unit-label">
            Speaking rate
            <span className="muted small">1 is normal</span>
          </span>
          <input type="range" min={0.5} max={2} step={0.1} value={voice.rate} onChange={(e) => setVoice({ ...voice, rate: Number(e.target.value) })} />
          <span className="system-unit-example muted">{voice.rate.toFixed(1)}×</span>
        </label>
      </div>
      {!canSpeak() && <div className="system-status bad">Speech isn't available on this PC.</div>}
    </section>
  );
}
