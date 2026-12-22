// SYSTEM > Settings > This GCS ID: the MAVLink system id MCS sends with (core/gcsSysid.ts). The
// same editor sits in VEHICLE > Failsafes' GCS section, to trip the GCS failsafe on the bench.
// ArduPilot takes RC overrides and counts GCS-failsafe heartbeats only from its SYSID_MYGCS
// (MAV_GCS_SYSID in newer firmware), so the section shows that parameter when it has been read.
import { useEffect, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { GCS_SYSID_DEFAULT, GCS_SYSID_KEY, setGcsSysid, validGcsSysid } from "../core/gcsSysid";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { linkStore } from "../core/telemetry";
import { ConfirmButton } from "../shell/ConfirmButton";
import { findParam, paramStore } from "../vehicle/paramStore";
import "./system.css";

/** The vehicle parameter naming its ground station: newer ArduPilot first, then the older name. */
export const VEHICLE_GCS_PARAMS = ["MAV_GCS_SYSID", "SYSID_MYGCS"];

export function GcsSysidSetting() {
  const [saved] = useSetting<unknown>(GCS_SYSID_KEY, GCS_SYSID_DEFAULT);
  const id = validGcsSysid(saved) ?? GCS_SYSID_DEFAULT;
  const [draft, setDraft] = useState(String(id));
  const [error, setError] = useState<string | null>(null);
  useEffect(() => setDraft(String(id)), [id]);

  const params = useStore(paramStore);
  const vehicleParam = params.sysid !== null ? findParam(params.sysid, VEHICLE_GCS_PARAMS) : undefined;
  // ArduPilot 4.5 / 4.6: SYSID_ENFORCE drops every message not from SYSID_MYGCS (accept_packet).
  const enforce = params.sysid !== null ? findParam(params.sysid, ["SYSID_ENFORCE"]) : undefined;
  const enforced = enforce?.value ? enforce.name : null;

  // A new id takes effect on the open link at once: a vehicle counting the old id stops counting
  // MCS's heartbeats (its GCS failsafe trips), so a change is confirmed while a link is open.
  const link = useStore(linkStore);
  const live = link.connected && !link.playback;

  const apply = (text: string) => {
    const n = validGcsSysid(text.trim());
    if (n === null) {
      setError(t`Use a whole number from 1 to 255.`);
      setDraft(String(id));
      return;
    }
    setError(null);
    setDraft(String(n));
    if (n !== id) setGcsSysid(n).catch((e) => setError(String(e)));
  };

  const defaultId = GCS_SYSID_DEFAULT;
  const vehicle = params.sysid;
  const param = vehicleParam?.name;
  const value = vehicleParam?.value;
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>
          <Trans>This GCS ID</Trans>
        </h3>
      </div>
      <div className="system-choices">
        <label className="system-choice" style={{ alignItems: "center" }}>
          <input
            className="num"
            type="number"
            min={1}
            max={255}
            step={1}
            style={{ width: 70 }}
            aria-label={t`This ground station's MAVLink system id`}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setDraft(String(id));
            }}
          />
          <ConfirmButton
            label={t`Apply`}
            confirmLabel={t`Change id?`}
            confirmId="gcsSysid"
            needsConfirm={live}
            disabled={draft.trim() === String(id)}
            title={live ? t`Send with this id from now on: the open link switches at once` : t`Send with this id from now on`}
            onConfirm={() => apply(draft)}
          />
          <span className="system-choice-text">
            <b>
              <Trans>MAVLink system id MCS sends with</Trans>
            </b>
            <span className="muted small">
              <Trans>
                {defaultId} by default, as Mission Planner. Give each ground station on the same vehicle its own id. ArduPilot only takes joystick / RC
                overrides and counts GCS failsafe heartbeats from the id in its SYSID_MYGCS parameter (MAV_GCS_SYSID in newer firmware): change that to match. A
                change applies to an open link straight away.
              </Trans>
            </span>
          </span>
          <ConfirmButton
            label={t({ message: "Default", context: "button: back to the default value" })}
            confirmLabel={t`Change id?`}
            confirmId="gcsSysid"
            needsConfirm={live}
            disabled={id === GCS_SYSID_DEFAULT}
            title={t`Back to ${defaultId}`}
            onConfirm={() => apply(String(GCS_SYSID_DEFAULT))}
          />
        </label>
      </div>
      {vehicleParam && (
        <div className="system-status">
          {vehicleParam.value === id ? (
            <span className="good">
              <Trans>
                Vehicle {vehicle}: {param} is {value}, the same.
              </Trans>
            </span>
          ) : (
            <span className="warn">
              <Trans>
                Vehicle {vehicle}: {param} is {value}, not {id}. It ignores this GCS's RC overrides, and its GCS failsafe doesn't count this GCS's heartbeats.
              </Trans>
              {enforced && (
                <>
                  {" "}
                  <Trans>
                    With {enforced} on it ignores everything this GCS sends, parameter writes too: set this id back to {value} to change them.
                  </Trans>
                </>
              )}
            </span>
          )}
        </div>
      )}
      {error && (
        <div className="system-status bad">
          <Trans>Could not change it: {error}</Trans>
        </div>
      )}
    </section>
  );
}
