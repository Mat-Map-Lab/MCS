// How each risky button asks for confirmation (LAYOUT > Confirmations / Actions tab). Every
// ConfirmButton with a `confirmId` reads its style from here; the defaults are MCS's behavior.
//   double: click, then click again within 3 s (the original two-click confirm)
//   hold:   click, then press and hold for `holdMs` (a double click or a bouncing mouse button
//           can't trigger it)
//   dialog: a window with Confirm / Cancel
//   none:   runs on the first click
import { getSetting, setSetting, useSetting } from "../core/settings";
import { REBOOT_COLOR } from "./buttonColor";

export type ConfirmMode = "double" | "hold" | "dialog" | "none";

export interface ConfirmStyle {
  mode: ConfirmMode;
  /** Hold time for "hold", in ms. */
  holdMs: number;
  /** "Allow while armed" (missing = true): when false, the button only works while disarmed. */
  allowArmed?: boolean;
  /** "Ask only while armed": when true, the button runs on the first click while disarmed. Only
   *  for buttons whose default has it (`offersOnlyArmed`). */
  onlyArmed?: boolean;
}

export interface ConfirmableDef {
  id: string;
  label: string;
  /** Where the button is, for grouping in the editor. */
  where: "Actions tab" | "Flight map" | "Planning" | "Vehicle setup" | "Connection" | "Screens and settings" | "Editing" | "Vehicle files";
  hint?: string;
  def: ConfirmStyle;
  /** No "Allow while armed" choice: always allowed. Arm (only shown disarmed), Disarm (only
   *  shown armed: MCS must always be able to disarm) and DISCONNECT (a link that died while the
   *  vehicle was armed must still close, to connect again). */
  alwaysAllowArmed?: true;
  /** The button as it looks in MCS (for the "Try it" sample on LAYOUT > Confirmations). */
  sample: { label: string; confirmLabel?: string; className?: string; color?: string };
}

const DOUBLE: ConfirmStyle = { mode: "double", holdMs: 3000 };

export const CONFIRMABLE: ConfirmableDef[] = [
  { id: "arm", label: "Arm", where: "Actions tab", def: DOUBLE, alwaysAllowArmed: true, sample: { label: "Arm", className: "danger" } },
  { id: "disarm", label: "Disarm", where: "Actions tab", def: DOUBLE, alwaysAllowArmed: true, sample: { label: "Disarm", className: "primary" } },
  {
    id: "servosSafe",
    label: "Safe the servos (Servos Active)",
    where: "Actions tab",
    hint: "Turns the safety switch on: servos and motors stop. Dangerous in flight, so it is held by default.",
    def: { mode: "hold", holdMs: 3000 },
    sample: { label: "Servos Active", confirmLabel: "Safe the servos?", className: "safety-btn safety-active" },
  },
  {
    id: "servosLive",
    label: "Make servos live (Servos Safed)",
    where: "Actions tab",
    hint: "Turns the safety switch off",
    def: DOUBLE,
    sample: { label: "Servos Safed", confirmLabel: "Make servos live?", className: "safety-btn safety-safed" },
  },
  { id: "rtl", label: "RTL mode button", where: "Actions tab", def: DOUBLE, sample: { label: "RTL" } },
  {
    id: "restartMission",
    label: "Restart Mission",
    where: "Actions tab",
    hint: "Makes mission item 1 the current one",
    def: DOUBLE,
    sample: { label: "Restart Mission", confirmLabel: "Restart from 1?" },
  },
  {
    id: "rebootVehicle",
    label: "Reboot Vehicle",
    where: "Actions tab",
    hint: "Restarts the autopilot, which refuses while armed",
    def: { mode: "dialog", holdMs: 3000 },
    sample: { label: "Reboot Vehicle", confirmLabel: "Reboot now?", color: REBOOT_COLOR },
  },
  {
    id: "doAction",
    label: "Do Action",
    where: "Actions tab",
    hint: "Sends the action picked in the list; some stop the motors",
    def: DOUBLE,
    sample: { label: "Do Action", confirmLabel: "Confirm?" },
  },
  {
    id: "joystickOn",
    label: "Turn the joystick on (Actions tab, Joystick panel)",
    where: "Actions tab",
    hint: "The joystick or gamepad starts driving the vehicle. Turning it off never asks.",
    def: DOUBLE,
    sample: { label: "Turn joystick on", confirmLabel: "Drive with the joystick?", className: "primary" },
  },
  {
    id: "flyToHere",
    label: "Fly To Here (map right-click)",
    where: "Flight map",
    hint: "Switches to Guided and flies to the clicked point at the current altitude",
    def: DOUBLE,
    sample: { label: "Fly To Here", confirmLabel: "Fly here? Click again" },
  },
  {
    id: "flyToHereAlt",
    label: "Fly To Here Alt: Fly button in the altitude popup",
    where: "Flight map",
    hint: "Typing an altitude is already a deliberate step, so it runs on the first click by default",
    def: { mode: "none", holdMs: 3000 },
    sample: { label: "Fly", className: "primary" },
  },
  {
    id: "missionWriteArmed",
    label: "Write mission / fence / rally while armed",
    where: "Planning",
    def: DOUBLE,
    sample: { label: "⇧ Write", confirmLabel: "ARMED: write?", className: "primary" },
  },
  { id: "missionClear", label: "Clear the plan", where: "Planning", def: DOUBLE, sample: { label: "Clear", className: "danger" } },
  {
    id: "reboot",
    label: "Reboot autopilot (VEHICLE pages)",
    where: "Vehicle setup",
    hint: "After changes that need a restart; the autopilot refuses while armed",
    def: DOUBLE,
    sample: { label: "⟳ Reboot autopilot", confirmLabel: "Reboot now?", className: "danger" },
  },
  {
    id: "disconnect",
    label: "DISCONNECT (top bar)",
    where: "Connection",
    hint: "Closes the link to the vehicle. CONNECT, and ending a log's playback, never ask",
    def: { ...DOUBLE, onlyArmed: true },
    alwaysAllowArmed: true,
    sample: { label: "DISCONNECT", confirmLabel: "DISCONNECT?", className: "danger" },
  },
  { id: "resetScreens", label: "RESET SCREENS", where: "Screens and settings", def: DOUBLE, sample: { label: "⟲ RESET SCREENS", confirmLabel: "⟲ CONFIRM" } },
  {
    id: "resetAllUi",
    label: "Reset all UI (⚙ menu)",
    where: "Screens and settings",
    def: DOUBLE,
    sample: { label: "Reset all UI…", confirmLabel: "Click again: deletes your screens" },
  },
  {
    id: "deleteScreen",
    label: "Delete a screen",
    where: "Screens and settings",
    def: DOUBLE,
    sample: { label: "Delete screen", confirmLabel: "Click again to delete" },
  },
  {
    id: "delete",
    label: "Delete (logic functions, buttons, groups, presets, overlays, surveys)",
    where: "Editing",
    hint: "The small delete / remove buttons in editors",
    def: DOUBLE,
    sample: { label: "Delete", confirmLabel: "Delete it?" },
  },
  {
    id: "overwritePreset",
    label: "Overwrite a HUD preset",
    where: "Editing",
    def: DOUBLE,
    sample: { label: "Preset 1", confirmLabel: "Overwrite?" },
  },
  {
    id: "ftpDelete",
    label: "Delete a file or folder on the vehicle (VEHICLE > MAVFTP)",
    where: "Vehicle files",
    hint: "Removes it from the vehicle's storage: there is no undo",
    def: DOUBLE,
    sample: { label: "Delete", confirmLabel: "Delete it?", className: "danger" },
  },
  {
    id: "motorTest",
    label: "Spin one motor (VEHICLE > Motor Test)",
    where: "Vehicle setup",
    hint: "Spins the motor for real: propellers off first",
    def: DOUBLE,
    sample: { label: "Spin A (Motor 1)", confirmLabel: "Spin A? Props off?" },
  },
  {
    id: "motorTestAll",
    label: "Spin all motors in sequence (VEHICLE > Motor Test)",
    where: "Vehicle setup",
    hint: "Spins every motor in turn: propellers off first",
    def: DOUBLE,
    sample: { label: "Spin all in sequence", confirmLabel: "Spin all? Props off?", className: "danger" },
  },
  {
    id: "spektrumBind",
    label: "Bind a Spektrum satellite (VEHICLE > Radio Calibration)",
    where: "Vehicle setup",
    hint: "Puts the satellite receiver on the DSM port into bind mode; sent only while disarmed",
    def: DOUBLE,
    sample: { label: "Bind DSMX", confirmLabel: "Bind now?" },
  },
  {
    id: "canRestart",
    label: "Restart a CAN node (VEHICLE > DroneCAN)",
    where: "Vehicle setup",
    hint: "The device (GPS, compass, ESC…) stops working while it restarts",
    def: DOUBLE,
    sample: { label: "Restart", confirmLabel: "Restart it?", className: "danger" },
  },
  {
    id: "firmwareFlash",
    label: "Load firmware onto the flight controller (VEHICLE > Install Firmware)",
    where: "Vehicle setup",
    hint: "Erases the board's firmware and writes the file's; the board is out of action until it ends",
    def: DOUBLE,
    sample: { label: "Load firmware", confirmLabel: "Load it?", className: "danger" },
  },
  {
    id: "firmwareUpdateBootloader",
    label: "Update the autopilot's bootloader (VEHICLE > Install Firmware)",
    where: "Vehicle setup",
    hint: "ArduPilot rewrites its bootloader; losing power while it writes leaves the board needing DFU mode",
    def: DOUBLE,
    sample: { label: "Update bootloader", confirmLabel: "Update it?", className: "danger" },
  },
  {
    id: "firmwareInstallBootloader",
    label: "Install a bootloader through DFU mode (VEHICLE > Install Firmware)",
    where: "Vehicle setup",
    hint: "Erases the start of the chip's flash and writes the bootloader file",
    def: DOUBLE,
    sample: { label: "Install bootloader", confirmLabel: "Install it?", className: "danger" },
  },
  {
    id: "canUpdate",
    label: "Update a CAN node's firmware (VEHICLE > DroneCAN)",
    where: "Vehicle setup",
    hint: "The device is out of action until the update ends",
    def: DOUBLE,
    sample: { label: "Update", confirmLabel: "Update it?", className: "danger" },
  },
  {
    id: "canParamsReset",
    label: "Reset a CAN node's parameters to defaults (VEHICLE > DroneCAN)",
    where: "Vehicle setup",
    hint: "Erases its saved parameters: defaults after it restarts",
    def: DOUBLE,
    sample: { label: "Reset to defaults", confirmLabel: "Erase them?", className: "danger" },
  },
  {
    id: "gcsSysid",
    label: "Change This GCS ID (SETTINGS > General, VEHICLE > Failsafes)",
    where: "Connection",
    hint: "The open link switches at once: a vehicle whose SYSID_MYGCS is the old id stops counting MCS's heartbeats (its GCS failsafe trips) and RC overrides",
    def: DOUBLE,
    sample: { label: "Apply", confirmLabel: "Change id?" },
  },
  {
    id: "relayControl",
    label: "Give a relayed ground station control (SETTINGS > GCS Relay)",
    where: "Connection",
    hint: "Lets the ground stations on that endpoint arm, change modes, write missions and parameters",
    def: DOUBLE,
    sample: { label: "Full control", confirmLabel: "Allow control?", className: "danger" },
  },
  {
    id: "canSlcan",
    label: "Switch the autopilot's USB to SLCAN (VEHICLE > DroneCAN)",
    where: "Vehicle setup",
    hint: "Closes MAVLink on that port until DroneCAN disconnects",
    def: DOUBLE,
    sample: { label: "Connect", confirmLabel: "Switch to SLCAN?", className: "primary" },
  },
];

export const CONFIRMABLE_BY_ID = new Map(CONFIRMABLE.map((c) => [c.id, c]));

export const MODE_LABEL: Record<ConfirmMode, string> = {
  double: "Click twice",
  hold: "Click, then hold",
  dialog: "Confirm window",
  none: "No confirmation",
};

const KEY = "confirm.styles.v1";
export const MIN_HOLD_MS = 500;
export const MAX_HOLD_MS = 10_000;

/** Whether a button has the "Ask only while armed" choice (its default says on or off). */
export const offersOnlyArmed = (def: ConfirmStyle) => def.onlyArmed !== undefined;

function clean(s: Partial<ConfirmStyle> | undefined, def: ConfirmStyle, canChoose: boolean): ConfirmStyle {
  const mode = s?.mode && s.mode in MODE_LABEL ? s.mode : def.mode;
  const hold = Number(s?.holdMs);
  const out: ConfirmStyle = { mode, holdMs: Number.isFinite(hold) ? Math.max(MIN_HOLD_MS, Math.min(MAX_HOLD_MS, hold)) : def.holdMs };
  if (canChoose && s?.allowArmed === false) out.allowArmed = false;
  if (offersOnlyArmed(def)) out.onlyArmed = typeof s?.onlyArmed === "boolean" ? s.onlyArmed : def.onlyArmed;
  return out;
}

/** The style of a button (its saved choice, else its default; unknown ids click twice). */
export function getConfirmStyle(id: string | undefined): ConfirmStyle {
  const entry = id ? CONFIRMABLE_BY_ID.get(id) : undefined;
  const def = entry?.def || DOUBLE;
  if (!id) return def;
  return clean(getSetting<Record<string, Partial<ConfirmStyle>>>(KEY, {})[id], def, !entry?.alwaysAllowArmed);
}

/** Whether a style allows the button while armed (missing = yes). */
export const allowsArmed = (s: ConfirmStyle) => s.allowArmed !== false;

/** Two styles ask the same way, at the same times, and are both allowed (or not) while armed. */
export const sameStyle = (a: ConfirmStyle, b: ConfirmStyle) =>
  a.mode === b.mode && (a.mode !== "hold" || a.holdMs === b.holdMs) && allowsArmed(a) === allowsArmed(b) && !!a.onlyArmed === !!b.onlyArmed;

/** Same, re-rendering when the choice changes. */
export function useConfirmStyle(id: string | undefined): ConfirmStyle {
  useSetting<Record<string, Partial<ConfirmStyle>>>(KEY, {});
  return getConfirmStyle(id);
}

export function setConfirmStyle(id: string, s: ConfirmStyle) {
  const all = { ...getSetting<Record<string, Partial<ConfirmStyle>>>(KEY, {}) };
  all[id] = s;
  setSetting(KEY, all);
}

export function resetConfirmStyles() {
  setSetting(KEY, {});
}
