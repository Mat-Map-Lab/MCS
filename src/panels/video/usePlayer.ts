// Keeps the Video panel's source playing while the panel is shown: starts it again after a loss
// (soon, then less often), and stops it a while after the panel is hidden, so that an unseen
// camera doesn't use up the radio link.
import { type RefObject, useCallback, useEffect, useRef, useState } from "react";
import { netAskStore, netOverviewStore, networkStore } from "../../core/network";
import type { VideoEnd } from "../../core/types";
import { type Surface, startPlayer } from "./player";
import { type VideoSettings, withDefaults } from "./source";

export type PlayState =
  | { phase: "off" }
  | { phase: "connecting" }
  | { phase: "playing"; surface: Surface }
  /** `again`: MCS tries again by itself. */
  | { phase: "ended"; end: VideoEnd; again: boolean };

const RETRY_MS = [1000, 2000, 5000, 10_000];
/** Played this long: the next loss is tried again soon, like the first. */
const STEADY_MS = 10_000;
/** Hidden this long, it stops (a quick look at another tab doesn't interrupt it). */
export const HIDDEN_MS = 10_000;
const LOOK_MS = 500;
const ANSWERED_MS = 300;

const asksAboutVideo = () => netAskStore.get().some((a) => a.group === "video");
/** SETTINGS has the Video streams group on Off. */
const videoOff = () => netOverviewStore.get()?.groups.find((g) => g.group === "video")?.setting.value === "off";

/** The panel is on screen, or was a moment ago. Asked, not observed: an observer of the main
 *  window doesn't see a pop-out's panels. */
function useShown(ref: RefObject<HTMLElement | null>): boolean {
  const [shown, setShown] = useState(true);
  useEffect(() => {
    let last = Date.now();
    const timer = window.setInterval(() => {
      if (ref.current?.isConnected && ref.current.getClientRects().length > 0) last = Date.now();
      setShown(Date.now() - last < HIDDEN_MS);
    }, LOOK_MS);
    return () => window.clearInterval(timer);
  }, [ref]);
  return shown;
}

/** `source` null: nothing to play. */
export function usePlayer(
  source: VideoSettings | null,
  root: RefObject<HTMLElement | null>,
  canvas: RefObject<HTMLCanvasElement | null>,
  video: RefObject<HTMLVideoElement | null>,
): { state: PlayState; retry: () => void } {
  const [state, setState] = useState<PlayState>({ phase: "off" });
  const [attempt, setAttempt] = useState(0);
  const shown = useShown(root);
  const losses = useRef(0);
  // Its source only: a new name doesn't start it again.
  const key = source && JSON.stringify(withDefaults(source));
  const again = useCallback(() => setAttempt((n) => n + 1), []);

  useEffect(() => {
    losses.current = 0;
  }, [key]);

  useEffect(() => {
    if (!key || !shown || !canvas.current || !video.current) {
      setState({ phase: "off" });
      return;
    }
    let timer = 0;
    let playingSince = 0;
    /** Refused by the network gate. */
    let refused = false;
    /** The question about video was answered, or its group turned on. Followed from the start: that
     *  can happen before the refusal gets here. */
    let cleared = false;
    let asked = asksAboutVideo();
    let off = videoOff();
    // A moment later, when Rust has the answer too.
    const soon = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(again, ANSWERED_MS);
    };
    const look = () => {
      const was = { asked, off };
      asked = asksAboutVideo();
      off = videoOff();
      if (!(was.asked && !asked) && !(was.off && !off)) return;
      cleared = true;
      if (refused) soon();
    };
    const unsubs = [netAskStore.subscribe(look), netOverviewStore.subscribe(look)];
    setState({ phase: "connecting" });
    const stop = startPlayer(
      JSON.parse(key) as VideoSettings,
      { canvas: canvas.current, video: video.current },
      {
        onPlaying: (surface) => {
          playingSince = Date.now();
          cleared = false;
          setState({ phase: "playing", surface });
        },
        onEnd: (end) => {
          if (playingSince && Date.now() - playingSince > STEADY_MS) losses.current = 0;
          if (end.reason === "lost") {
            timer = window.setTimeout(again, RETRY_MS[Math.min(losses.current++, RETRY_MS.length - 1)]);
          } else if (end.reason === "notAllowed") {
            refused = true;
            unsubs.push(networkStore.subscribe(soon)); // online again
            if (cleared) soon();
          }
          setState({ phase: "ended", end, again: end.reason === "lost" });
        },
      },
    );
    return () => {
      window.clearTimeout(timer);
      unsubs.forEach((f) => f());
      stop();
    };
  }, [key, shown, attempt, again, canvas, video]);

  const retry = useCallback(() => {
    losses.current = 0;
    again();
  }, [again]);
  return { state, retry };
}
