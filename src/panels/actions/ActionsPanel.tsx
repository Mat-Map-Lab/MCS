// "Actions" tab: arm/disarm, mission item (go to / previous / next), mode change, RTL. Dangerous actions use a two-click confirm (the
// button turns red and must be clicked again within 3 s), so there are no blocking dialogs.
import { useEffect, useState } from "react";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { api } from "../../core/api";
import { useStore, useThrottledStore } from "../../core/store";
import { shortCommandName } from "../../mission/abbrev";
import { catalogueStore } from "../../mission/catalogue";
import { vehicleMissionStore } from "../../mission/vehicleMission";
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


async function run(what: string, p: Promise<void>) {
  try {
    await p;
    logMessage(`Sent: ${what}`);
  } catch (e) {
    logMessage(`${what} failed: ${e}`, 3);
  }
}

/**
 * Mission controls: pick any item of the mission on the vehicle and make it the current one
 * (Execute), or step to the previous / next item. "WP" is loose: DO commands count too, like the
 * table's # column. Numbers are the table's; sent as the vehicle's sequence (ArduPilot: home = 0).
 * Layout: drop-down + Execute in one row that never wraps; Previous / Next below, side by side.
 */
function MissionControl({ sysid, firmware, currentSeq }: { sysid: number; firmware: Firmware; currentSeq: number }) {
  const vm = useStore(vehicleMissionStore);
  useStore(catalogueStore); // re-render once command names are loaded
  const items = vm && vm.sysid === sysid ? vm.mission.items : [];
  // Sequence of items[0]: ArduPilot counts home as item 0, PX4 doesn't.
  const first = firmware === "Px4" ? 0 : 1;
  const currentIdx = currentSeq - first;
  const hasCurrent = currentIdx >= 0 && currentIdx < items.length;
  /** The drop-down follows the current item until the user picks another. */
  const [picked, setPicked] = useState<number | null>(null);
  const shown = picked ?? (hasCurrent ? currentIdx : 0);
  const label = (i: number) => `${i + 1} - ${shortCommandName(items[i].command)}`;
  const go = (i: number) => {
    setPicked(null);
    run(`Set current to ${label(i)}`, api.setMissionCurrent(sysid, i + first));
  };
  const prev = hasCurrent ? currentIdx - 1 : -1;
  const next = hasCurrent ? currentIdx + 1 : 0;

  return (
    <section>
      <h4>
        Mission <span className="muted">— current: {hasCurrent ? label(currentIdx) : items.length ? "–" : "no mission read"}</span>
      </h4>
      <div className="wp-control">
        <div className="wp-control-pick">
          <select
            value={items.length ? shown : ""}
            disabled={!items.length}
            onChange={(e) => setPicked(Number(e.target.value))}
            title="Mission item to go to (numbers as in the Waypoints table)"
          >
            {!items.length && <option value="">No mission on the vehicle</option>}
            {items.map((_, i) => (
              <option key={i} value={i}>
                {label(i)}
                {i === currentIdx ? "  (current)" : ""}
              </option>
            ))}
          </select>
          <button
            className="primary"
            disabled={!items.length}
            onClick={() => go(shown)}
            title="Make the selected item the current one (the vehicle goes to it in AUTO)"
          >
            Execute
          </button>
        </div>
        <div className="wp-control-step">
          <button disabled={prev < 0} onClick={() => go(prev)} title={prev >= 0 ? `Go back to ${label(prev)}` : "Already at the first item"}>
            ◀ Execute Previous WP
          </button>
          <button
            disabled={next >= items.length}
            onClick={() => go(next)}
            title={next < items.length ? `Skip ahead to ${label(next)}` : "Already at the last item"}
          >
            Execute Next WP ▶
          </button>
        </div>
      </div>
    </section>
  );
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

      <MissionControl sysid={v.sysid} firmware={v.firmware} currentSeq={v.currentWp} />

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
