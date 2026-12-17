// VEHICLE > Preflight check: on one page, what stops the vehicle arming and what to look at
// before a flight. The vehicle's pre-arm failures, the setup pages' statuses, batteries, EKF and
// vibration; each problem opens the page that fixes it. It only shows: nothing is set here.
import { EkfPanel, PrearmPanel, VibePanel } from "../panels/hud/HudPopups";
import { openVehiclePage } from "../shell/navigation";
import { STATUS_MARK } from "../shell/SetupScreen";
import { reading } from "./battery";
import { SetupSection, SetupToolbar, useSetupState } from "./setupKit";
import type { PageStatus } from "./setupStatus";
import "./preflight.css";

export interface PreflightItem {
  id: string;
  label: string;
  status: PageStatus | null;
}

/** `checked`: the parameters are the shown vehicle's, so the statuses in `items` are about it. */
export function Preflight({ items, checked }: { items: PreflightItem[]; checked: boolean }) {
  const st = useSetupState(250);
  const first = reading(st.vehicle, 0);
  const unchecked = !st.s.params.length
    ? "Read the parameters to check the setup."
    : checked
      ? "Nothing to check in these parameters."
      : st.vehicle?.connected
        ? "Setup not checked: these parameters weren't read from the connected vehicle. Refresh Params reads them."
        : "Setup not checked: connect the vehicle these parameters are from.";
  const batteries = st.vehicle?.batteries.length ? st.vehicle.batteries : first ? [first] : [];
  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what="setup checks" readOnly />
      <div className="setup-scroll">
        <SetupSection title="Ready to arm" className="preflight-embed">
          <PrearmPanel />
        </SetupSection>
        <SetupSection title="Setup">
          {!items.some((i) => i.status) && <div className="muted">{unchecked}</div>}
          {items.map(
            ({ id, label, status }) =>
              status && (
                <div key={id} className="preflight-row">
                  <span className="preflight-label">{label}</span>
                  <span className={`setup-nav-status ${status.level}`}>
                    {STATUS_MARK[status.level]} {status.text}
                  </span>
                  <button onClick={() => openVehiclePage(id)} title={`Open ${label}`}>
                    Open ›
                  </button>
                </div>
              ),
          )}
        </SetupSection>
        <div className="preflight-columns">
          <SetupSection title="Battery">
            {!batteries.length && <div className="muted">No battery data received from the vehicle yet.</div>}
            {batteries.map((b) => (
              <div key={b.id} className="preflight-row">
                <span className="preflight-label">Battery {b.id + 1}</span>
                <span>
                  {[
                    b.voltage !== null && `${b.voltage.toFixed(2)} V`,
                    b.remaining !== null && `${b.remaining} %`,
                    b.current !== null && `${b.current.toFixed(1)} A`,
                  ]
                    .filter(Boolean)
                    .join(" · ") || "–"}
                </span>
              </div>
            ))}
          </SetupSection>
          <SetupSection title="Vibration (m/s²)" className="preflight-embed">
            <VibePanel />
          </SetupSection>
          <SetupSection title="EKF status" className="preflight-embed">
            <EkfPanel />
          </SetupSection>
        </div>
      </div>
    </div>
  );
}
