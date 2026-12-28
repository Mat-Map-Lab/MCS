//! How each risky button asks (src/shell/confirmStyles.ts): the list of them, their defaults and
//! what the user chose instead. Saved as the app saves `confirm.styles.v1`.

use crate::i18n::Msg;
use crate::{msg, tr};
use std::collections::BTreeMap;

use egui::{Context, Id};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use mcs_platform::settings::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Click, then click again within 3 s.
    Double,
    /// Click, then press and hold.
    Hold,
    /// A window with Confirm and Cancel.
    Dialog,
    /// Runs on the first click.
    None,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::Double, Self::Hold, Self::Dialog, Self::None];

    pub fn label(self) -> &'static str {
        match self {
            Self::Double => tr!("Click twice"),
            Self::Hold => tr!("Click, then hold"),
            Self::Dialog => tr!("Confirm window"),
            Self::None => tr!("No confirmation"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Double => tr!("Click, then click again within 3 s"),
            Self::Hold => tr!("Click, then press and hold for the set time (letting go cancels); a double click can't trigger it"),
            Self::Dialog => tr!("A window asks: Confirm or Cancel"),
            Self::None => tr!("Runs on the first click"),
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "double" => Some(Self::Double),
            "hold" => Some(Self::Hold),
            "dialog" => Some(Self::Dialog),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    pub mode: Mode,
    pub hold_ms: u32,
    /// Off: it works only while the vehicle is disarmed.
    pub allow_armed: bool,
    /// While disarmed it runs on the first click. Only for buttons whose default has it.
    pub only_armed: bool,
}

pub const MIN_HOLD_MS: u32 = 500;
pub const MAX_HOLD_MS: u32 = 10_000;

const fn style(mode: Mode) -> Style {
    Style {
        mode,
        hold_ms: 3000,
        allow_armed: true,
        only_armed: false,
    }
}

pub const TWICE: Style = style(Mode::Double);

impl Style {
    /// Asks the same way, at the same times.
    pub fn same(self, o: Self) -> bool {
        self.mode == o.mode && (self.mode != Mode::Hold || self.hold_ms == o.hold_ms) && self.allow_armed == o.allow_armed && self.only_armed == o.only_armed
    }
}

/// Where a button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Actions,
    Map,
    Planning,
    Setup,
    Connection,
    Screens,
    Editing,
    Files,
}

impl Place {
    pub fn label(self) -> &'static str {
        match self {
            Self::Actions => tr!("Actions tab"),
            Self::Map => tr!("Flight map"),
            Self::Planning => tr!("Planning"),
            Self::Setup => tr!("Vehicle setup"),
            Self::Connection => tr!("Connection"),
            Self::Screens => tr!("Screens and settings"),
            Self::Editing => tr!("Editing"),
            Self::Files => tr!("Vehicle files"),
        }
    }
}

/// The button as it looks in MCS: its label and question ("": the usual one).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sample<T> {
    Plain(T, T),
    Primary(T, T),
    Danger(T, T),
    Safed(T, T),
    Active(T, T),
    Reboot(T, T),
}

impl<T> Sample<T> {
    pub fn map<U>(self, f: impl Fn(T) -> U) -> Sample<U> {
        match self {
            Self::Plain(l, q) => Sample::Plain(f(l), f(q)),
            Self::Primary(l, q) => Sample::Primary(f(l), f(q)),
            Self::Danger(l, q) => Sample::Danger(f(l), f(q)),
            Self::Safed(l, q) => Sample::Safed(f(l), f(q)),
            Self::Active(l, q) => Sample::Active(f(l), f(q)),
            Self::Reboot(l, q) => Sample::Reboot(f(l), f(q)),
        }
    }
}

pub struct Confirmable {
    pub id: &'static str,
    pub label: Msg,
    pub place: Place,
    pub hint: Msg,
    pub def: Style,
    /// No "Allow while armed" choice: MCS must always be able to disarm, and to close a link.
    pub always: bool,
    pub sample: Sample<Msg>,
}

const NOTHING: Msg = Msg::as_is("");

/// Closing the window: no button of MCS's that could ask in its place (Alt+F4, the taskbar), so
/// it asks in a window or not at all.
pub const CLOSE_ARMED: &str = "closeArmed";

/// The ways this button can ask.
pub fn modes(id: &str) -> &'static [Mode] {
    if id == CLOSE_ARMED { &[Mode::Dialog, Mode::None] } else { &Mode::ALL }
}

/// In the order of the page.
pub const CONFIRMABLE: [Confirmable; 41] = [
    Confirmable {
        id: "arm",
        label: msg!("button: arm the vehicle" => "Arm"),
        place: Place::Actions,
        hint: NOTHING,
        def: TWICE,
        always: true,
        sample: Sample::Danger(msg!("button: arm the vehicle" => "Arm"), NOTHING),
    },
    Confirmable {
        id: "disarm",
        label: msg!("button: disarm the vehicle" => "Disarm"),
        place: Place::Actions,
        hint: NOTHING,
        def: TWICE,
        always: true,
        sample: Sample::Primary(msg!("button: disarm the vehicle" => "Disarm"), NOTHING),
    },
    Confirmable {
        id: "servosSafe",
        label: msg!("Safe the servos (Servos Active)"),
        place: Place::Actions,
        hint: msg!("Turns the safety switch on: servos and motors stop. Dangerous in flight, so it is held by default."),
        def: style(Mode::Hold),
        always: false,
        sample: Sample::Active(msg!("Servos Active"), msg!("Safe the servos?")),
    },
    Confirmable {
        id: "servosLive",
        label: msg!("Make servos live (Servos Safed)"),
        place: Place::Actions,
        hint: msg!("Turns the safety switch off"),
        def: TWICE,
        always: false,
        sample: Sample::Safed(msg!("Servos Safed"), msg!("Make servos live?")),
    },
    Confirmable {
        id: "rtl",
        label: msg!("RTL mode button"),
        place: Place::Actions,
        hint: NOTHING,
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("RTL"), NOTHING),
    },
    Confirmable {
        id: "restartMission",
        label: msg!("Restart Mission"),
        place: Place::Actions,
        hint: msg!("Makes mission item 1 the current one"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Restart Mission"), msg!("Restart from 1?")),
    },
    Confirmable {
        id: "rebootVehicle",
        label: msg!("Reboot Vehicle"),
        place: Place::Actions,
        hint: msg!("Restarts the autopilot, which refuses while armed"),
        def: style(Mode::Dialog),
        always: false,
        sample: Sample::Reboot(msg!("Reboot Vehicle"), msg!("Reboot now?")),
    },
    Confirmable {
        id: "doAction",
        label: msg!("Do Action"),
        place: Place::Actions,
        hint: msg!("Sends the action picked in the list; some stop the motors"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Do Action"), msg!("Confirm?")),
    },
    Confirmable {
        id: "joystickOn",
        label: msg!("Turn the joystick on (Actions tab, Joystick panel)"),
        place: Place::Actions,
        hint: msg!("The joystick or gamepad starts driving the vehicle. Turning it off never asks."),
        def: TWICE,
        always: false,
        sample: Sample::Primary(msg!("Turn joystick on"), msg!("Drive with the joystick?")),
    },
    Confirmable {
        id: "flyToHere",
        label: msg!("Fly To Here (map right-click)"),
        place: Place::Map,
        hint: msg!("Switches to Guided and flies to the clicked point at the current altitude"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Fly To Here"), msg!("Fly here? Click again")),
    },
    Confirmable {
        id: "flyToHereAlt",
        label: msg!("Fly To Here Alt: Fly button in the altitude popup"),
        place: Place::Map,
        hint: msg!("Typing an altitude is already a deliberate step, so it runs on the first click by default"),
        def: style(Mode::None),
        always: false,
        sample: Sample::Primary(msg!("button: fly to the point" => "Fly"), NOTHING),
    },
    Confirmable {
        id: "missionWriteArmed",
        label: msg!("Write mission / fence / rally while armed"),
        place: Place::Planning,
        hint: NOTHING,
        def: TWICE,
        always: false,
        sample: Sample::Primary(msg!("⇧ Write"), msg!("ARMED: write?")),
    },
    Confirmable {
        id: "missionClear",
        label: msg!("Clear the mission"),
        place: Place::Planning,
        hint: NOTHING,
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("button: clear the plan" => "Clear"), NOTHING),
    },
    Confirmable {
        id: "reboot",
        label: msg!("Reboot autopilot (VEHICLE pages)"),
        place: Place::Setup,
        hint: msg!("After changes that need a restart; the autopilot refuses while armed"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("⟳ Reboot autopilot"), msg!("Reboot now?")),
    },
    Confirmable {
        id: "disconnect",
        label: msg!("DISCONNECT (top bar)"),
        place: Place::Connection,
        hint: msg!("Closes the link to the vehicle. CONNECT, and ending a log's playback, never ask"),
        def: Style { only_armed: true, ..TWICE },
        always: true,
        sample: Sample::Danger(msg!("DISCONNECT"), msg!("DISCONNECT?")),
    },
    Confirmable {
        id: CLOSE_ARMED,
        label: msg!("Close MCS while a vehicle is armed"),
        place: Place::Connection,
        hint: msg!("Closes the link to the vehicle too. Closing it a second time never asks"),
        def: style(Mode::Dialog),
        always: true,
        sample: Sample::Danger(msg!("Close MCS"), msg!("Close MCS?")),
    },
    Confirmable {
        id: "resetScreens",
        label: msg!("RESET SCREENS"),
        place: Place::Screens,
        hint: NOTHING,
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("⟲ RESET SCREENS"), msg!("⟲ CONFIRM")),
    },
    Confirmable {
        id: "resetAllUi",
        label: msg!("Reset all UI (⚙ menu)"),
        place: Place::Screens,
        hint: NOTHING,
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Reset all UI…"), msg!("Click again: deletes your screens")),
    },
    Confirmable {
        id: "recoveryDefaultLayouts",
        label: msg!("Reload with default layouts (recovery page)"),
        place: Place::Screens,
        hint: NOTHING,
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Reload with default layouts"), msg!("Click again: resets the layouts")),
    },
    Confirmable {
        id: "deleteScreen",
        label: msg!("Delete a screen"),
        place: Place::Screens,
        hint: NOTHING,
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Delete screen"), msg!("Click again to delete")),
    },
    Confirmable {
        id: "delete",
        label: msg!("Delete (logic functions, buttons, groups, presets, overlays, surveys)"),
        place: Place::Editing,
        hint: msg!("The small delete / remove buttons in editors"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("button" => "Delete"), msg!("Delete it?")),
    },
    Confirmable {
        id: "overwritePreset",
        label: msg!("Overwrite a HUD preset"),
        place: Place::Editing,
        hint: NOTHING,
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Preset 1"), msg!("Overwrite?")),
    },
    Confirmable {
        id: "ftpDelete",
        label: msg!("Delete a file or folder on the vehicle (VEHICLE > MAVFTP)"),
        place: Place::Files,
        hint: msg!("Removes it from the vehicle's storage: there is no undo"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("button" => "Delete"), msg!("Delete it?")),
    },
    Confirmable {
        id: "motorTest",
        label: msg!("Spin one motor (VEHICLE > Motor Test)"),
        place: Place::Setup,
        hint: msg!("Spins the motor for real: propellers off first"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Spin A (Motor 1)"), msg!("Spin A? Props off?")),
    },
    Confirmable {
        id: "motorTestAll",
        label: msg!("Spin all motors in sequence (VEHICLE > Motor Test)"),
        place: Place::Setup,
        hint: msg!("Spins every motor in turn: propellers off first"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("Spin all in sequence"), msg!("Spin all? Props off?")),
    },
    Confirmable {
        id: "escCalibration",
        label: msg!("Set an ESC calibration (VEHICLE > ESC Calibration)"),
        place: Place::Setup,
        hint: msg!("The motors get full throttle when it runs: propellers off first"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("Calibrate at next start"), msg!("Props off? Set it?")),
    },
    Confirmable {
        id: "osdCopy",
        label: msg!("Copy an OSD screen's layout (VEHICLE > OSD)"),
        place: Place::Setup,
        hint: msg!("Overwrites the other screen's items and positions on the vehicle"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("button: copy an OSD screen's layout" => "Copy"), msg!("Overwrite?")),
    },
    Confirmable {
        id: "osdReset",
        label: msg!("Reset an OSD screen's layout to defaults (VEHICLE > OSD)"),
        place: Place::Setup,
        hint: msg!("Overwrites the screen's items and positions on the vehicle"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Reset to defaults"), msg!("Overwrite?")),
    },
    Confirmable {
        id: "spektrumBind",
        label: msg!("Bind a Spektrum satellite (VEHICLE > Radio Calibration)"),
        place: Place::Setup,
        hint: msg!("Puts the satellite receiver on the DSM port into bind mode; sent only while disarmed"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Bind DSMX"), msg!("Bind now?")),
    },
    Confirmable {
        id: "canRestart",
        label: msg!("Restart a CAN node (VEHICLE > DroneCAN)"),
        place: Place::Setup,
        hint: msg!("The device (GPS, compass, ESC…) stops working while it restarts"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("button: restart a CAN node" => "Restart"), msg!("Restart it?")),
    },
    Confirmable {
        id: "firmwareFlash",
        label: msg!("Load firmware onto the flight controller (VEHICLE > Install Firmware)"),
        place: Place::Setup,
        hint: msg!("Erases the board's firmware and writes the file's; the board is out of action until it ends"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("Load firmware"), msg!("Load it?")),
    },
    Confirmable {
        id: "firmwareUpdateBootloader",
        label: msg!("Update the autopilot's bootloader (VEHICLE > Install Firmware)"),
        place: Place::Setup,
        hint: msg!("ArduPilot rewrites its bootloader; losing power while it writes leaves the board needing DFU mode"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("Update bootloader"), msg!("Update it?")),
    },
    Confirmable {
        id: "firmwareInstallBootloader",
        label: msg!("Install a bootloader through DFU mode (VEHICLE > Install Firmware)"),
        place: Place::Setup,
        hint: msg!("Erases the start of the chip's flash and writes the bootloader file"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("Install bootloader"), msg!("Install it?")),
    },
    Confirmable {
        id: "canUpdate",
        label: msg!("Update a CAN node's firmware (VEHICLE > DroneCAN)"),
        place: Place::Setup,
        hint: msg!("The device is out of action until the update ends"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("button: update firmware" => "Update"), msg!("Update it?")),
    },
    Confirmable {
        id: "canParamsReset",
        label: msg!("Reset a CAN node's parameters to defaults (VEHICLE > DroneCAN)"),
        place: Place::Setup,
        hint: msg!("Erases its saved parameters: defaults after it restarts"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("Reset to defaults"), msg!("Erase them?")),
    },
    Confirmable {
        id: "gcsSysid",
        label: msg!("Change This GCS ID (SETTINGS > General, VEHICLE > Failsafes)"),
        place: Place::Connection,
        hint: msg!(
            "The open link switches at once: a vehicle whose SYSID_MYGCS is the old id stops counting MCS's heartbeats (its GCS failsafe trips) and RC overrides"
        ),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("button" => "Apply"), msg!("Change id?")),
    },
    Confirmable {
        id: "relayControl",
        label: msg!("Give a relayed ground station control (SETTINGS > GCS Relay)"),
        place: Place::Connection,
        hint: msg!("Lets the ground stations on that endpoint arm, change modes, write missions and parameters"),
        def: TWICE,
        always: false,
        sample: Sample::Danger(msg!("Full control"), msg!("Allow control?")),
    },
    Confirmable {
        id: "rtkBase",
        label: msg!("Restart the RTK base's survey-in or set it to a saved position (SETTINGS > RTK / GPS Inject)"),
        place: Place::Connection,
        hint: msg!("The corrections stop or change while the base starts over: a vehicle using them loses RTK Fixed"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Restart survey-in"), msg!("Restart it?")),
    },
    Confirmable {
        id: "canSlcan",
        label: msg!("Switch the autopilot's USB to SLCAN (VEHICLE > DroneCAN)"),
        place: Place::Setup,
        hint: msg!("Closes MAVLink on that port until DroneCAN disconnects"),
        def: TWICE,
        always: false,
        sample: Sample::Primary(msg!("button: connect DroneCAN" => "Connect"), msg!("Switch to SLCAN?")),
    },
    Confirmable {
        id: "serialPassthrough",
        label: msg!("Start serial passthrough (VEHICLE > Passthrough)"),
        place: Place::Setup,
        hint: msg!("MCS disconnects and leaves the autopilot's USB port to another program"),
        def: TWICE,
        always: false,
        sample: Sample::Primary(msg!("Start passthrough"), msg!("Hand the port over?")),
    },
    Confirmable {
        id: "passthroughKeep",
        label: msg!("Leave a passthrough's settings on the vehicle (VEHICLE > Passthrough)"),
        place: Place::Setup,
        hint: msg!("MCS forgets the values the parameters had before"),
        def: TWICE,
        always: false,
        sample: Sample::Plain(msg!("Leave them as they are"), msg!("Forget the old values?")),
    },
];

pub fn confirmable(id: &str) -> Option<&'static Confirmable> {
    CONFIRMABLE.iter().find(|c| c.id == id)
}

fn default_of(id: &str) -> Style {
    confirmable(id).map_or(TWICE, |c| c.def)
}

/// The choices that differ from the defaults, or did once.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Value")]
pub struct Styles(BTreeMap<String, Style>);

impl From<Value> for Styles {
    /// From anything saved: what makes no sense is the default.
    fn from(v: Value) -> Self {
        let all = v.as_object().into_iter().flatten();
        Self(all.map(|(id, v)| (id.clone(), clean(id, v))).collect())
    }
}

fn clean(id: &str, v: &Value) -> Style {
    let mut s = default_of(id);
    if let Some(mode) = v["mode"].as_str().and_then(Mode::parse) {
        s.mode = mode;
    }
    if let Some(ms) = v["holdMs"].as_f64() {
        s.hold_ms = ms.clamp(f64::from(MIN_HOLD_MS), f64::from(MAX_HOLD_MS)) as u32;
    }
    if v["allowArmed"] == false {
        s.allow_armed = false;
    }
    if let Some(only) = v["onlyArmed"].as_bool() {
        s.only_armed = only;
    }
    allowed(id, s)
}

/// Without the choices this button doesn't have.
fn allowed(id: &str, mut s: Style) -> Style {
    s.allow_armed |= confirmable(id).is_some_and(|c| c.always);
    s.only_armed &= default_of(id).only_armed;
    if !modes(id).contains(&s.mode) {
        s.mode = default_of(id).mode;
    }
    s
}

impl Styles {
    pub fn get(&self, id: &str) -> Style {
        self.0.get(id).copied().unwrap_or_else(|| default_of(id))
    }

    pub fn set(&mut self, id: &str, s: Style) {
        self.0.insert(id.into(), allowed(id, s));
    }

    pub fn reset(&mut self) {
        self.0.clear();
    }
}

/// What was chosen.
pub const STYLES: Key<Styles> = Key::new("confirm.styles.v1", Styles::default);

/// How this button asks now.
pub fn of(id: &str) -> Style {
    STYLES.get().get(id)
}

fn armed() -> Id {
    Id::unique("any vehicle armed")
}

/// Tell the buttons, wherever they are drawn, whether any vehicle on the link is armed (each
/// frame, before them).
pub fn share(ctx: &Context, any_armed: bool) {
    ctx.data_mut(|d| d.insert_temp(armed(), any_armed));
}

/// Not told: as if one were, which is the careful answer.
pub fn any_armed(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(armed())).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ids are saved: they stay as they are.
    #[test]
    fn every_button_has_an_id_of_its_own() {
        let ids: Vec<&str> = CONFIRMABLE.iter().map(|c| c.id).collect();
        let once: std::collections::BTreeSet<_> = ids.iter().collect();
        assert_eq!(once.len(), ids.len());
        // Those that don't ask by a second click unless the user says so.
        let others: Vec<_> = CONFIRMABLE.iter().filter(|c| c.def != TWICE).map(|c| (c.id, c.def.mode)).collect();
        assert_eq!(
            others,
            [
                ("servosSafe", Mode::Hold),
                ("rebootVehicle", Mode::Dialog),
                ("flyToHereAlt", Mode::None),
                ("disconnect", Mode::Double),
                (CLOSE_ARMED, Mode::Dialog)
            ]
        );
        let always: Vec<_> = CONFIRMABLE.iter().filter(|c| c.always).map(|c| c.id).collect();
        assert_eq!(always, ["arm", "disarm", "disconnect", CLOSE_ARMED]);
    }

    #[test]
    fn anything_saved_gives_usable_styles() {
        let read = |s: &str| serde_json::from_str::<Styles>(s).unwrap();
        for nonsense in ["null", "3", "[1]", "{\"arm\":7}", "{\"arm\":{\"mode\":\"sometimes\",\"holdMs\":\"x\"}}"] {
            assert_eq!(read(nonsense).get("arm"), TWICE, "{nonsense}");
        }
        let s = read(
            r#"{"arm":{"mode":"none","holdMs":3000,"allowArmed":false,"onlyArmed":true},
                "rtl":{"mode":"hold","holdMs":1,"allowArmed":false,"onlyArmed":true},
                "disconnect":{"mode":"dialog","holdMs":99999,"onlyArmed":false}}"#,
        );
        assert_eq!(s.get("arm"), style(Mode::None), "disarming is never locked out");
        assert_eq!(
            s.get("rtl"),
            Style {
                mode: Mode::Hold,
                hold_ms: MIN_HOLD_MS,
                allow_armed: false,
                only_armed: false
            }
        );
        assert_eq!(s.get("disconnect").hold_ms, MAX_HOLD_MS);
        assert!(!s.get("disconnect").only_armed && default_of("disconnect").only_armed);
        assert_eq!(s.get("servosSafe").mode, Mode::Hold);
        assert_eq!(s.get("not known"), TWICE);
        let close = |mode: &str| read(&format!(r#"{{"closeArmed":{{"mode":"{mode}","allowArmed":false}}}}"#)).get(CLOSE_ARMED);
        assert_eq!(close("hold").mode, Mode::Dialog, "there is no button to hold");
        assert_eq!(close("none"), style(Mode::None), "never refused");
        assert_eq!(read(&serde_json::to_string(&s).unwrap()), s);
    }
}
