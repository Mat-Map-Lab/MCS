// What the live graphs' toolbars share: how much time is shown, how often the vehicle sends the
// values, pause.
import { useEffect, useLayoutEffect, useMemo, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { createStore, useStore } from "../../core/store";
import { linkStore } from "../../core/telemetry";
import pickerCss from "../hud/sourcePicker.css?inline";
import type { Cursor, View } from "./LivePlot";
import type { Feed } from "./samples";
import tuningCss from "./tuning.css?inline";

/** Seconds shown. */
const WINDOWS = [10, 30, 60, 120, 300, 600];
/** Messages a second asked of the vehicle; 0: as it sends them already. */
const RATES = [0, 5, 10, 25, 50];

const CSS_ID = "mcs-tuning-css";
/** The graphs' styles, put into the window that shows them: their code loads when a graph first
 *  shows, too late for a pop-out opened before (as panels/graph/MissionGraphPanel). */
export function useGraphCss(root: React.RefObject<HTMLElement | null>) {
  useLayoutEffect(() => {
    const doc = root.current?.ownerDocument;
    if (!doc || doc.getElementById(CSS_ID)) return;
    const style = doc.createElement("style");
    style.id = CSS_ID;
    style.textContent = pickerCss + tuningCss;
    doc.head.appendChild(style);
  });
}

/** What `feed`'s graphs show: one moment and one pointer for all of them. */
export function useView(feed: Feed, seconds: number): { view: View; setPaused: (on: boolean) => void } {
  const [paused, setPaused] = useState<number | null>(null);
  // The moment held is one of this link's (or this part of a played log): another starts live.
  useEffect(() => {
    if (paused === null) return;
    const { epoch } = feed;
    return feed.subscribe(() => {
      if (feed.epoch !== epoch) setPaused(null);
    });
  }, [feed, paused]);
  const cursor = useMemo<Cursor>(() => createStore<number | null>(null), []);
  const view = useMemo(() => ({ feed, seconds, paused, cursor }), [feed, seconds, paused, cursor]);
  return { view, setPaused: (on) => setPaused(on ? feed.now : null) };
}

/** A saved choice, put right when it isn't one offered. */
const oneOf = (choices: number[], saved: number, fallback: number) => (choices.includes(saved) ? saved : fallback);
export const windowOf = (saved: number) => oneOf(WINDOWS, saved, 30);
export const rateOf = (saved: number) => oneOf(RATES, saved, 0);

interface GraphControlsProps {
  seconds: number;
  setSeconds: (s: number) => void;
  rate: number;
  setRate: (hz: number) => void;
  paused: boolean;
  setPaused: (on: boolean) => void;
}

export function GraphControls({ seconds, setSeconds, rate, setRate, paused, setPaused }: GraphControlsProps) {
  const playback = useStore(linkStore).playback;
  return (
    <>
      <select
        value={seconds}
        onChange={(e) => setSeconds(Number(e.target.value))}
        aria-label={t`Time shown`}
        title={t`How much time the graph shows. The last 10 minutes are kept`}
      >
        {WINDOWS.map((s) => (
          <option key={s} value={s}>
            {s < 120 ? `${s} s` : `${s / 60} min`}
          </option>
        ))}
      </select>
      <select
        value={rate}
        disabled={playback}
        onChange={(e) => setRate(Number(e.target.value))}
        aria-label={t`Message rate`}
        title={t`How often the vehicle is asked to send the values shown here. Its own rates are slow (2 to 10 a second): for tuning over USB or Wi-Fi pick 25 or 50 Hz. A vehicle that refuses the rate (ArduPlane allows 25 Hz unless SCHED_LOOP_RATE is raised) is asked for half of it. A slow telemetry radio may not keep up. The vehicle's own rate comes back when the graph is hidden or closed.`}
      >
        {RATES.map((hz) => (
          <option key={hz} value={hz}>
            {hz ? `${hz} Hz` : t`Vehicle's rate`}
          </option>
        ))}
      </select>
      <button
        className={`graph-pause ${paused ? "active" : ""}`}
        aria-pressed={paused}
        onClick={() => setPaused(!paused)}
        title={paused ? t`Go on with the live values` : t`Hold the graph still to look at it (recording goes on)`}
      >
        {paused ? (
          <>
            ▶ <Trans>Resume</Trans>
          </>
        ) : (
          <>
            ⏸ <Trans>Pause</Trans>
          </>
        )}
      </button>
    </>
  );
}
