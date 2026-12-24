// SETTINGS > General > Motion smoothing (on by default): whether vehicles glide between telemetry
// messages. It covers every map, 2D and 3D (panels/map/motion.ts), and the HUD's flight path marker
// on a live link (panels/hud/HudCanvas.tsx). Off, each is drawn as last reported. The HUD while a
// log plays has its own switch, "Smooth playback" (core/tlog.ts).
import { getSetting } from "./settings";

export const MOTION_SMOOTHING_KEY = "motion.smoothing";
export const MOTION_SMOOTHING_DEFAULT = true;

/** The saved choice. Read as each frame is drawn, so a change shows at once. */
export const motionSmoothing = () => getSetting(MOTION_SMOOTHING_KEY, MOTION_SMOOTHING_DEFAULT);
