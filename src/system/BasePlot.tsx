// RTK page, survey-in: the base's own position fixes (UBX-NAV-PVT, through RtkStatus.baseFix) as
// the vehicle's GPS plot draws them (GpsPlot's Scatter): meters from their average, so the cloud
// the survey-in averages is seen shrinking or wandering. Only the fixes of the current survey-in:
// a base in time mode reports its fixed position, which isn't a sample.
//
// The history is kept while MCS runs, from when the page shows a fix; a new survey-in or connection
// starts it over.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useEffect, useState } from "react";
import type { BaseFix, RtkStatus } from "../core/types";
import { formatQ, useUnits } from "../core/units";
import { Scatter } from "./GpsPlot";
import type { GpsSample } from "./gpsTrack";

/** The most fixes kept: an hour at one a second. */
export const MAX_BASE_SAMPLES = 3600;

let history: GpsSample[] = [];
let lastItow: number | null = null;
/** Whose history it is: the connection and its survey-in. */
let historyOf: string | null = null;

/** The base's fix type as the plot's (GPS_RAW_INT numbers, which fixClass labels). */
function asGpsFix(f: BaseFix): number {
  switch (f.fixType) {
    case "fix3d":
    case "gnssDeadReckoning":
      return 3;
    case "fix2d":
      return 2;
    case "timeOnly":
      return 7;
    default:
      return 1;
  }
}

/** Add the status's fix, if new and a sample; start over on a new survey-in or connection. */
export function recordBaseFix(status: RtkStatus | null, now = Date.now()) {
  if (!status || status.state === "off") return;
  const owner = `${status.source}:${status.surveyInStarts}`;
  if (historyOf !== owner) {
    history = [];
    lastItow = null;
    historyOf = owner;
  }
  const f = status.baseFix;
  if (!f || f.itowMs === lastItow) return;
  lastItow = f.itowMs;
  // A fix outside the receiver's masks, or time mode's fixed position: not a survey sample.
  if (!f.fixOk || f.fixType === "timeOnly" || f.fixType === "noFix" || f.fixType === "deadReckoning") return;
  history.push({ t: now, lat: f.lat, lon: f.lon, fix: asGpsFix(f), sats: f.satellites, hdop: 99 });
  if (history.length > MAX_BASE_SAMPLES) history.splice(0, history.length - MAX_BASE_SAMPLES);
}

/** Test hook: start over. */
export function resetBaseHistory() {
  history = [];
  lastItow = null;
  historyOf = null;
}

export function BasePlot({ status }: { status: RtkStatus | null }) {
  const units = useUnits();
  const [, setTick] = useState(0);
  useEffect(() => {
    recordBaseFix(status);
    setTick((n) => n + 1);
  }, [status]);

  if (!status?.canConfigure) return null;
  const samples = historyOf === `${status.source}:${status.surveyInStarts}` ? history : [];
  const fix = status.baseFix;
  const accuracy = fix ? formatQ("short", fix.hAccM, 2, units) : "";
  return (
    <div className="base-plot" aria-label={t`Base position fixes`} role="group">
      <div className="gps-label muted">
        {fix ? (
          <Trans>
            Base fixes: {fix.satellites} satellites, horizontal accuracy ±{accuracy}
          </Trans>
        ) : (
          <Trans>No fixes from the base yet.</Trans>
        )}
      </div>
      {samples.length > 0 && (
        <div className="gps-plots">
          <Scatter samples={samples} />
        </div>
      )}
    </div>
  );
}
