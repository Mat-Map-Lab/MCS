// "Actions" tab: arm/disarm, mode change, RTL. Dangerous actions use a two-click confirm (the
// button turns red and must be clicked again within 3 s), so there are no blocking dialogs.
import { useEffect, useRef, useState } from "react";
import { api } from "../../core/api";
import { useThrottledStore } from "../../core/store";
import { logMessage, vehicleStore } from "../../core/telemetry";
import type { Firmware, ModeInfo } from "../../core/types";

/** Shortcut buttons per firmware, by mode name. */
const QUICK_MODES: Record<Firmware, string[]> = {
  ArduPlane: ["Auto", "Loiter", "RTL", "FBWA", "Manual", "QLoiter", "QLand"],
  ArduCopter: ["Auto", "Loiter", "RTL", "AltHold", "Stabilize", "Land", "Brake"],
  ArduRover: ["Auto", "Hold", "RTL", "Manual", "Loiter"],
  ArduSub: ["Manual", "Stabilize", "AltHold", "Surface"],
  Px4: ["Auto", "Loiter", "RTL", "Position Control", "Auto: Landing"],
  Unknown: [],
};

function ConfirmButton(props: { label: string; confirmLabel?: string; onConfirm: () => void; disabled?: boolean; className?: string }) {
  const [armed, setArmed] = useState(false);
  const timer = useRef<number>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  return (
    <button
      disabled={props.disabled}
      className={`${props.className ?? ""} ${armed ? "confirm" : ""}`}
      onClick={() => {
        if (armed) {
          clearTimeout(timer.current);
          setArmed(false);
          props.onConfirm();
        } else {
          setArmed(true);
          timer.current = window.setTimeout(() => setArmed(false), 3000);
        }
      }}
    >
      {armed ? (props.confirmLabel ?? `Confirm ${props.label}?`) : props.label}
    </button>
  );
}

async function run(what: string, p: Promise<void>) {
  try {
    await p;
    logMessage(`Sent: ${what}`);
  } catch (e) {
    logMessage(`${what} failed: ${e}`, 3);
  }
}

export function ActionsPanel() {
  const v = useThrottledStore(vehicleStore, 200);
  const [modes, setModes] = useState<ModeInfo[]>([]);
  const [selectedMode, setSelectedMode] = useState<number | null>(null);
  const [force, setForce] = useState(false);
  const sysid = v?.sysid;
  const firmware = v?.firmware;

  useEffect(() => {
    if (sysid === undefined) return setModes([]);
    api.getModes(sysid).then(setModes).catch(() => setModes([]));
  }, [sysid, firmware]);

  if (!v) return <div className="panel-empty">No vehicle connected.</div>;

  const quick = QUICK_MODES[v.firmware]
    .map((name) => modes.find((m) => m.name === name))
    .filter((m): m is ModeInfo => !!m);

  return (
    <div className="actions-panel">
      <section>
        <h4>Arming</h4>
        <div className="row">
          {v.armed ? (
            <ConfirmButton label="Disarm" className="danger" onConfirm={() => run("Disarm", api.arm(v.sysid, false, force))} />
          ) : (
            <ConfirmButton label="Arm" className="primary" onConfirm={() => run("Arm", api.arm(v.sysid, true, force))} />
          )}
          <label title="Bypass pre-arm checks / disarm in flight. Use with care.">
            <input type="checkbox" checked={force} onChange={(e) => setForce(e.target.checked)} /> Force
          </label>
          <span className={`pill ${v.armed ? "pill-armed" : ""}`}>{v.armed ? "ARMED" : "DISARMED"}</span>
        </div>
      </section>

      <section>
        <h4>Flight mode <span className="muted">— current: {v.modeName}</span></h4>
        <div className="row">
          <select
            value={selectedMode ?? v.modeNum}
            onChange={(e) => setSelectedMode(Number(e.target.value))}
          >
            {modes.map((m) => <option key={m.number} value={m.number}>{m.name}</option>)}
          </select>
          <button
            onClick={() => {
              const m = selectedMode ?? v.modeNum;
              run(`Set mode ${modes.find((x) => x.number === m)?.name ?? m}`, api.setMode(v.sysid, m));
            }}
          >
            Set Mode
          </button>
        </div>
        <div className="mode-grid">
          {quick.map((m) =>
            m.name === "RTL" ? (
              <ConfirmButton key={m.number} label="RTL" className={v.modeNum === m.number ? "active" : ""} onConfirm={() => run("RTL", api.rtl(v.sysid))} />
            ) : (
              <button
                key={m.number}
                className={v.modeNum === m.number ? "active" : ""}
                onClick={() => run(`Set mode ${m.name}`, api.setMode(v.sysid, m.number))}
              >
                {m.name}
              </button>
            ),
          )}
        </div>
      </section>
    </div>
  );
}
