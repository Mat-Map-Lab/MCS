// Short command names for compact lists (the Actions panel's mission drop-down), e.g.
// "1 - TKOFF", "3 - Loit. to Alt.". Commands not listed fall back to their catalogue name in
// title case ("DO_SET_CAM_TRIGG_DIST" → "Do Set Cam Trigg Dist").
import { commandName } from "./catalogue";

const SHORT: Record<number, string> = {
  16: "WP",
  82: "Spline WP",
  17: "Loit. Unlim.",
  18: "Loit. Turns",
  19: "Loit. Time",
  31: "Loit. to Alt.",
  20: "RTL",
  21: "LAND",
  22: "TKOFF",
  84: "VTOL TKOFF",
  85: "VTOL LAND",
  30: "Cont. & Chg. Alt.",
  93: "Delay",
  112: "Cond. Delay",
  114: "Cond. Dist.",
  115: "Cond. Yaw",
  177: "Do Jump",
  178: "Chg. Speed",
  179: "Set Home",
  189: "Land Start",
  181: "Set Relay",
  182: "Rpt. Relay",
  183: "Set Servo",
  184: "Rpt. Servo",
  206: "Cam Trig. Dist.",
  195: "ROI",
  197: "ROI None",
  207: "Fence En.",
  208: "Parachute",
  211: "Gripper",
  210: "Inverted",
  212: "Autotune",
  3000: "VTOL Trans.",
};

export function shortCommandName(command: number): string {
  const s = SHORT[command];
  if (s) return s;
  return commandName(command)
    .toLowerCase()
    .split("_")
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
    .join(" ");
}
