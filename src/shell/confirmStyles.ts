// How each risky button asks for confirmation (LAYOUT > Confirmations / Actions tab). Every
// ConfirmButton with a `confirmId` reads its style from here; the defaults are MCS's behavior.
//   double: click, then click again within 3 s (the original two-click confirm)
//   hold:   click, then press and hold for `holdMs` (a double click or a bouncing mouse button
//           can't trigger it)
//   dialog: a window with Confirm / Cancel
//   none:   runs on the first click
import { t } from "@lingui/core/macro";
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

// Labels, hints and samples are getters: `t` runs where they are shown, in the language of the moment.
export const CONFIRMABLE: ConfirmableDef[] = [
  {
    id: "arm",
    get label() {
      return t({ message: "Arm", context: "button: arm the vehicle" });
    },
    where: "Actions tab",
    def: DOUBLE,
    alwaysAllowArmed: true,
    sample: {
      get label() {
        return t({ message: "Arm", context: "button: arm the vehicle" });
      },
      className: "danger",
    },
  },
  {
    id: "disarm",
    get label() {
      return t({ message: "Disarm", context: "button: disarm the vehicle" });
    },
    where: "Actions tab",
    def: DOUBLE,
    alwaysAllowArmed: true,
    sample: {
      get label() {
        return t({ message: "Disarm", context: "button: disarm the vehicle" });
      },
      className: "primary",
    },
  },
  {
    id: "servosSafe",
    get label() {
      return t`Safe the servos (Servos Active)`;
    },
    where: "Actions tab",
    get hint() {
      return t`Turns the safety switch on: servos and motors stop. Dangerous in flight, so it is held by default.`;
    },
    def: { mode: "hold", holdMs: 3000 },
    sample: {
      get label() {
        return t`Servos Active`;
      },
      get confirmLabel() {
        return t`Safe the servos?`;
      },
      className: "safety-btn safety-active",
    },
  },
  {
    id: "servosLive",
    get label() {
      return t`Make servos live (Servos Safed)`;
    },
    where: "Actions tab",
    get hint() {
      return t`Turns the safety switch off`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Servos Safed`;
      },
      get confirmLabel() {
        return t`Make servos live?`;
      },
      className: "safety-btn safety-safed",
    },
  },
  {
    id: "rtl",
    get label() {
      return t`RTL mode button`;
    },
    where: "Actions tab",
    def: DOUBLE,
    sample: {
      get label() {
        return t`RTL`;
      },
    },
  },
  {
    id: "restartMission",
    get label() {
      return t`Restart Mission`;
    },
    where: "Actions tab",
    get hint() {
      return t`Makes mission item 1 the current one`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Restart Mission`;
      },
      get confirmLabel() {
        return t`Restart from 1?`;
      },
    },
  },
  {
    id: "rebootVehicle",
    get label() {
      return t`Reboot Vehicle`;
    },
    where: "Actions tab",
    get hint() {
      return t`Restarts the autopilot, which refuses while armed`;
    },
    def: { mode: "dialog", holdMs: 3000 },
    sample: {
      get label() {
        return t`Reboot Vehicle`;
      },
      get confirmLabel() {
        return t`Reboot now?`;
      },
      color: REBOOT_COLOR,
    },
  },
  {
    id: "doAction",
    get label() {
      return t`Do Action`;
    },
    where: "Actions tab",
    get hint() {
      return t`Sends the action picked in the list; some stop the motors`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Do Action`;
      },
      get confirmLabel() {
        return t`Confirm?`;
      },
    },
  },
  {
    id: "joystickOn",
    get label() {
      return t`Turn the joystick on (Actions tab, Joystick panel)`;
    },
    where: "Actions tab",
    get hint() {
      return t`The joystick or gamepad starts driving the vehicle. Turning it off never asks.`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Turn joystick on`;
      },
      get confirmLabel() {
        return t`Drive with the joystick?`;
      },
      className: "primary",
    },
  },
  {
    id: "flyToHere",
    get label() {
      return t`Fly To Here (map right-click)`;
    },
    where: "Flight map",
    get hint() {
      return t`Switches to Guided and flies to the clicked point at the current altitude`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Fly To Here`;
      },
      get confirmLabel() {
        return t`Fly here? Click again`;
      },
    },
  },
  {
    id: "flyToHereAlt",
    get label() {
      return t`Fly To Here Alt: Fly button in the altitude popup`;
    },
    where: "Flight map",
    get hint() {
      return t`Typing an altitude is already a deliberate step, so it runs on the first click by default`;
    },
    def: { mode: "none", holdMs: 3000 },
    sample: {
      get label() {
        return t({ message: "Fly", context: "button: fly to the point" });
      },
      className: "primary",
    },
  },
  {
    id: "missionWriteArmed",
    get label() {
      return t`Write mission / fence / rally while armed`;
    },
    where: "Planning",
    def: DOUBLE,
    sample: {
      get label() {
        return t`⇧ Write`;
      },
      get confirmLabel() {
        return t`ARMED: write?`;
      },
      className: "primary",
    },
  },
  {
    id: "missionClear",
    get label() {
      return t`Clear the plan`;
    },
    where: "Planning",
    def: DOUBLE,
    sample: {
      get label() {
        return t({ message: "Clear", context: "button: clear the plan" });
      },
      className: "danger",
    },
  },
  {
    id: "reboot",
    get label() {
      return t`Reboot autopilot (VEHICLE pages)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`After changes that need a restart; the autopilot refuses while armed`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`⟳ Reboot autopilot`;
      },
      get confirmLabel() {
        return t`Reboot now?`;
      },
      className: "danger",
    },
  },
  {
    id: "disconnect",
    get label() {
      return t`DISCONNECT (top bar)`;
    },
    where: "Connection",
    get hint() {
      return t`Closes the link to the vehicle. CONNECT, and ending a log's playback, never ask`;
    },
    def: { ...DOUBLE, onlyArmed: true },
    alwaysAllowArmed: true,
    sample: {
      get label() {
        return t`DISCONNECT`;
      },
      get confirmLabel() {
        return t`DISCONNECT?`;
      },
      className: "danger",
    },
  },
  {
    id: "resetScreens",
    get label() {
      return t`RESET SCREENS`;
    },
    where: "Screens and settings",
    def: DOUBLE,
    sample: {
      get label() {
        return t`⟲ RESET SCREENS`;
      },
      get confirmLabel() {
        return t`⟲ CONFIRM`;
      },
    },
  },
  {
    id: "resetAllUi",
    get label() {
      return t`Reset all UI (⚙ menu)`;
    },
    where: "Screens and settings",
    def: DOUBLE,
    sample: {
      get label() {
        return t`Reset all UI…`;
      },
      get confirmLabel() {
        return t`Click again: deletes your screens`;
      },
    },
  },
  {
    id: "recoveryDefaultLayouts",
    get label() {
      return t`Reload with default layouts (recovery page)`;
    },
    where: "Screens and settings",
    def: DOUBLE,
    sample: {
      get label() {
        return t`Reload with default layouts`;
      },
      get confirmLabel() {
        return t`Click again: resets the layouts`;
      },
    },
  },
  {
    id: "deleteScreen",
    get label() {
      return t`Delete a screen`;
    },
    where: "Screens and settings",
    def: DOUBLE,
    sample: {
      get label() {
        return t`Delete screen`;
      },
      get confirmLabel() {
        return t`Click again to delete`;
      },
    },
  },
  {
    id: "delete",
    get label() {
      return t`Delete (logic functions, buttons, groups, presets, overlays, surveys)`;
    },
    where: "Editing",
    get hint() {
      return t`The small delete / remove buttons in editors`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t({ message: "Delete", context: "button" });
      },
      get confirmLabel() {
        return t`Delete it?`;
      },
    },
  },
  {
    id: "overwritePreset",
    get label() {
      return t`Overwrite a HUD preset`;
    },
    where: "Editing",
    def: DOUBLE,
    sample: {
      get label() {
        return t`Preset 1`;
      },
      get confirmLabel() {
        return t`Overwrite?`;
      },
    },
  },
  {
    id: "ftpDelete",
    get label() {
      return t`Delete a file or folder on the vehicle (VEHICLE > MAVFTP)`;
    },
    where: "Vehicle files",
    get hint() {
      return t`Removes it from the vehicle's storage: there is no undo`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t({ message: "Delete", context: "button" });
      },
      get confirmLabel() {
        return t`Delete it?`;
      },
      className: "danger",
    },
  },
  {
    id: "motorTest",
    get label() {
      return t`Spin one motor (VEHICLE > Motor Test)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`Spins the motor for real: propellers off first`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Spin A (Motor 1)`;
      },
      get confirmLabel() {
        return t`Spin A? Props off?`;
      },
    },
  },
  {
    id: "motorTestAll",
    get label() {
      return t`Spin all motors in sequence (VEHICLE > Motor Test)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`Spins every motor in turn: propellers off first`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Spin all in sequence`;
      },
      get confirmLabel() {
        return t`Spin all? Props off?`;
      },
      className: "danger",
    },
  },
  {
    id: "escCalibration",
    get label() {
      return t`Set an ESC calibration (VEHICLE > ESC Calibration)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`The motors get full throttle when it runs: propellers off first`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Calibrate at next start`;
      },
      get confirmLabel() {
        return t`Props off? Set it?`;
      },
      className: "danger",
    },
  },
  {
    id: "osdCopy",
    get label() {
      return t`Copy an OSD screen's layout (VEHICLE > OSD)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`Overwrites the other screen's items and positions on the vehicle`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t({ message: "Copy", context: "button: copy an OSD screen's layout" });
      },
      get confirmLabel() {
        return t`Overwrite?`;
      },
    },
  },
  {
    id: "osdReset",
    get label() {
      return t`Reset an OSD screen's layout to defaults (VEHICLE > OSD)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`Overwrites the screen's items and positions on the vehicle`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Reset to defaults`;
      },
      get confirmLabel() {
        return t`Overwrite?`;
      },
    },
  },
  {
    id: "spektrumBind",
    get label() {
      return t`Bind a Spektrum satellite (VEHICLE > Radio Calibration)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`Puts the satellite receiver on the DSM port into bind mode; sent only while disarmed`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Bind DSMX`;
      },
      get confirmLabel() {
        return t`Bind now?`;
      },
    },
  },
  {
    id: "canRestart",
    get label() {
      return t`Restart a CAN node (VEHICLE > DroneCAN)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`The device (GPS, compass, ESC…) stops working while it restarts`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t({ message: "Restart", context: "button: restart a CAN node" });
      },
      get confirmLabel() {
        return t`Restart it?`;
      },
      className: "danger",
    },
  },
  {
    id: "firmwareFlash",
    get label() {
      return t`Load firmware onto the flight controller (VEHICLE > Install Firmware)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`Erases the board's firmware and writes the file's; the board is out of action until it ends`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Load firmware`;
      },
      get confirmLabel() {
        return t`Load it?`;
      },
      className: "danger",
    },
  },
  {
    id: "firmwareUpdateBootloader",
    get label() {
      return t`Update the autopilot's bootloader (VEHICLE > Install Firmware)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`ArduPilot rewrites its bootloader; losing power while it writes leaves the board needing DFU mode`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Update bootloader`;
      },
      get confirmLabel() {
        return t`Update it?`;
      },
      className: "danger",
    },
  },
  {
    id: "firmwareInstallBootloader",
    get label() {
      return t`Install a bootloader through DFU mode (VEHICLE > Install Firmware)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`Erases the start of the chip's flash and writes the bootloader file`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Install bootloader`;
      },
      get confirmLabel() {
        return t`Install it?`;
      },
      className: "danger",
    },
  },
  {
    id: "canUpdate",
    get label() {
      return t`Update a CAN node's firmware (VEHICLE > DroneCAN)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`The device is out of action until the update ends`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t({ message: "Update", context: "button: update firmware" });
      },
      get confirmLabel() {
        return t`Update it?`;
      },
      className: "danger",
    },
  },
  {
    id: "canParamsReset",
    get label() {
      return t`Reset a CAN node's parameters to defaults (VEHICLE > DroneCAN)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`Erases its saved parameters: defaults after it restarts`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Reset to defaults`;
      },
      get confirmLabel() {
        return t`Erase them?`;
      },
      className: "danger",
    },
  },
  {
    id: "gcsSysid",
    get label() {
      return t`Change This GCS ID (SETTINGS > General, VEHICLE > Failsafes)`;
    },
    where: "Connection",
    get hint() {
      return t`The open link switches at once: a vehicle whose SYSID_MYGCS is the old id stops counting MCS's heartbeats (its GCS failsafe trips) and RC overrides`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t({ message: "Apply", context: "button" });
      },
      get confirmLabel() {
        return t`Change id?`;
      },
    },
  },
  {
    id: "relayControl",
    get label() {
      return t`Give a relayed ground station control (SETTINGS > GCS Relay)`;
    },
    where: "Connection",
    get hint() {
      return t`Lets the ground stations on that endpoint arm, change modes, write missions and parameters`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Full control`;
      },
      get confirmLabel() {
        return t`Allow control?`;
      },
      className: "danger",
    },
  },
  {
    id: "rtkBase",
    get label() {
      return t`Restart the RTK base's survey-in or set it to a saved position (SETTINGS > RTK / GPS Inject)`;
    },
    where: "Connection",
    get hint() {
      return t`The corrections stop or change while the base starts over: a vehicle using them loses RTK Fixed`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Restart survey-in`;
      },
      get confirmLabel() {
        return t`Restart it?`;
      },
    },
  },
  {
    id: "canSlcan",
    get label() {
      return t`Switch the autopilot's USB to SLCAN (VEHICLE > DroneCAN)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`Closes MAVLink on that port until DroneCAN disconnects`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t({ message: "Connect", context: "button: connect DroneCAN" });
      },
      get confirmLabel() {
        return t`Switch to SLCAN?`;
      },
      className: "primary",
    },
  },
  {
    id: "serialPassthrough",
    get label() {
      return t`Start serial passthrough (VEHICLE > Passthrough)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`MCS disconnects and leaves the autopilot's USB port to another program`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Start passthrough`;
      },
      get confirmLabel() {
        return t`Hand the port over?`;
      },
      className: "primary",
    },
  },
  {
    id: "passthroughKeep",
    get label() {
      return t`Leave a passthrough's settings on the vehicle (VEHICLE > Passthrough)`;
    },
    where: "Vehicle setup",
    get hint() {
      return t`MCS forgets the values the parameters had before`;
    },
    def: DOUBLE,
    sample: {
      get label() {
        return t`Leave them as they are`;
      },
      get confirmLabel() {
        return t`Forget the old values?`;
      },
    },
  },
];

export const CONFIRMABLE_BY_ID = new Map(CONFIRMABLE.map((c) => [c.id, c]));

export const MODE_LABEL: Record<ConfirmMode, string> = {
  get double() {
    return t`Click twice`;
  },
  get hold() {
    return t`Click, then hold`;
  },
  get dialog() {
    return t`Confirm window`;
  },
  get none() {
    return t`No confirmation`;
  },
};

/** A ConfirmableDef's `where` (a key) as shown, in the UI's language. */
export function whereLabel(where: ConfirmableDef["where"]): string {
  switch (where) {
    case "Actions tab":
      return t`Actions tab`;
    case "Flight map":
      return t`Flight map`;
    case "Planning":
      return t`Planning`;
    case "Vehicle setup":
      return t`Vehicle setup`;
    case "Connection":
      return t`Connection`;
    case "Screens and settings":
      return t`Screens and settings`;
    case "Editing":
      return t`Editing`;
    case "Vehicle files":
      return t`Vehicle files`;
  }
}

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
