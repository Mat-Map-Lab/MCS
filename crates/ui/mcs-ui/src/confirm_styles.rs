//! How each risky button asks (src/shell/confirmStyles.ts): the list of them, their defaults and
//! what the user chose instead. Saved as the app saves `confirm.styles.v1`.

use crate::tr;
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
pub enum Sample<'a> {
    Plain(&'a str, &'a str),
    Primary(&'a str, &'a str),
    Danger(&'a str, &'a str),
    Safed(&'a str, &'a str),
    Active(&'a str, &'a str),
    Reboot(&'a str, &'a str),
}

pub struct Confirmable {
    pub id: &'static str,
    pub label: &'static str,
    pub place: Place,
    pub hint: &'static str,
    pub def: Style,
    /// No "Allow while armed" choice: MCS must always be able to disarm, and to close a link.
    pub always: bool,
    pub sample: Sample<'static>,
}

/// In the order of the page.
pub const CONFIRMABLE: [Confirmable; 40] = [
    Confirmable {
        id: "arm",
        label: "Arm",
        place: Place::Actions,
        hint: "",
        def: TWICE,
        always: true,
        sample: Sample::Danger("Arm", ""),
    },
    Confirmable {
        id: "disarm",
        label: "Disarm",
        place: Place::Actions,
        hint: "",
        def: TWICE,
        always: true,
        sample: Sample::Primary("Disarm", ""),
    },
    Confirmable {
        id: "servosSafe",
        label: "Safe the servos (Servos Active)",
        place: Place::Actions,
        hint: "Turns the safety switch on: servos and motors stop. Dangerous in flight, so it is held by default.",
        def: style(Mode::Hold),
        always: false,
        sample: Sample::Active("Servos Active", "Safe the servos?"),
    },
    Confirmable {
        id: "servosLive",
        label: "Make servos live (Servos Safed)",
        place: Place::Actions,
        hint: "Turns the safety switch off",
        def: TWICE,
        always: false,
        sample: Sample::Safed("Servos Safed", "Make servos live?"),
    },
    Confirmable {
        id: "rtl",
        label: "RTL mode button",
        place: Place::Actions,
        hint: "",
        def: TWICE,
        always: false,
        sample: Sample::Plain("RTL", ""),
    },
    Confirmable {
        id: "restartMission",
        label: "Restart Mission",
        place: Place::Actions,
        hint: "Makes mission item 1 the current one",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Restart Mission", "Restart from 1?"),
    },
    Confirmable {
        id: "rebootVehicle",
        label: "Reboot Vehicle",
        place: Place::Actions,
        hint: "Restarts the autopilot, which refuses while armed",
        def: style(Mode::Dialog),
        always: false,
        sample: Sample::Reboot("Reboot Vehicle", "Reboot now?"),
    },
    Confirmable {
        id: "doAction",
        label: "Do Action",
        place: Place::Actions,
        hint: "Sends the action picked in the list; some stop the motors",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Do Action", "Confirm?"),
    },
    Confirmable {
        id: "joystickOn",
        label: "Turn the joystick on (Actions tab, Joystick panel)",
        place: Place::Actions,
        hint: "The joystick or gamepad starts driving the vehicle. Turning it off never asks.",
        def: TWICE,
        always: false,
        sample: Sample::Primary("Turn joystick on", "Drive with the joystick?"),
    },
    Confirmable {
        id: "flyToHere",
        label: "Fly To Here (map right-click)",
        place: Place::Map,
        hint: "Switches to Guided and flies to the clicked point at the current altitude",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Fly To Here", "Fly here? Click again"),
    },
    Confirmable {
        id: "flyToHereAlt",
        label: "Fly To Here Alt: Fly button in the altitude popup",
        place: Place::Map,
        hint: "Typing an altitude is already a deliberate step, so it runs on the first click by default",
        def: style(Mode::None),
        always: false,
        sample: Sample::Primary("Fly", ""),
    },
    Confirmable {
        id: "missionWriteArmed",
        label: "Write mission / fence / rally while armed",
        place: Place::Planning,
        hint: "",
        def: TWICE,
        always: false,
        sample: Sample::Primary("⇧ Write", "ARMED: write?"),
    },
    Confirmable {
        id: "missionClear",
        label: "Clear the mission",
        place: Place::Planning,
        hint: "",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Clear", ""),
    },
    Confirmable {
        id: "reboot",
        label: "Reboot autopilot (VEHICLE pages)",
        place: Place::Setup,
        hint: "After changes that need a restart; the autopilot refuses while armed",
        def: TWICE,
        always: false,
        sample: Sample::Danger("⟳ Reboot autopilot", "Reboot now?"),
    },
    Confirmable {
        id: "disconnect",
        label: "DISCONNECT (top bar)",
        place: Place::Connection,
        hint: "Closes the link to the vehicle. CONNECT, and ending a log's playback, never ask",
        def: Style { only_armed: true, ..TWICE },
        always: true,
        sample: Sample::Danger("DISCONNECT", "DISCONNECT?"),
    },
    Confirmable {
        id: "resetScreens",
        label: "RESET SCREENS",
        place: Place::Screens,
        hint: "",
        def: TWICE,
        always: false,
        sample: Sample::Plain("⟲ RESET SCREENS", "⟲ CONFIRM"),
    },
    Confirmable {
        id: "resetAllUi",
        label: "Reset all UI (⚙ menu)",
        place: Place::Screens,
        hint: "",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Reset all UI…", "Click again: deletes your screens"),
    },
    Confirmable {
        id: "recoveryDefaultLayouts",
        label: "Reload with default layouts (recovery page)",
        place: Place::Screens,
        hint: "",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Reload with default layouts", "Click again: resets the layouts"),
    },
    Confirmable {
        id: "deleteScreen",
        label: "Delete a screen",
        place: Place::Screens,
        hint: "",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Delete screen", "Click again to delete"),
    },
    Confirmable {
        id: "delete",
        label: "Delete (logic functions, buttons, groups, presets, overlays, surveys)",
        place: Place::Editing,
        hint: "The small delete / remove buttons in editors",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Delete", "Delete it?"),
    },
    Confirmable {
        id: "overwritePreset",
        label: "Overwrite a HUD preset",
        place: Place::Editing,
        hint: "",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Preset 1", "Overwrite?"),
    },
    Confirmable {
        id: "ftpDelete",
        label: "Delete a file or folder on the vehicle (VEHICLE > MAVFTP)",
        place: Place::Files,
        hint: "Removes it from the vehicle's storage: there is no undo",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Delete", "Delete it?"),
    },
    Confirmable {
        id: "motorTest",
        label: "Spin one motor (VEHICLE > Motor Test)",
        place: Place::Setup,
        hint: "Spins the motor for real: propellers off first",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Spin A (Motor 1)", "Spin A? Props off?"),
    },
    Confirmable {
        id: "motorTestAll",
        label: "Spin all motors in sequence (VEHICLE > Motor Test)",
        place: Place::Setup,
        hint: "Spins every motor in turn: propellers off first",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Spin all in sequence", "Spin all? Props off?"),
    },
    Confirmable {
        id: "escCalibration",
        label: "Set an ESC calibration (VEHICLE > ESC Calibration)",
        place: Place::Setup,
        hint: "The motors get full throttle when it runs: propellers off first",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Calibrate at next start", "Props off? Set it?"),
    },
    Confirmable {
        id: "osdCopy",
        label: "Copy an OSD screen's layout (VEHICLE > OSD)",
        place: Place::Setup,
        hint: "Overwrites the other screen's items and positions on the vehicle",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Copy", "Overwrite?"),
    },
    Confirmable {
        id: "osdReset",
        label: "Reset an OSD screen's layout to defaults (VEHICLE > OSD)",
        place: Place::Setup,
        hint: "Overwrites the screen's items and positions on the vehicle",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Reset to defaults", "Overwrite?"),
    },
    Confirmable {
        id: "spektrumBind",
        label: "Bind a Spektrum satellite (VEHICLE > Radio Calibration)",
        place: Place::Setup,
        hint: "Puts the satellite receiver on the DSM port into bind mode; sent only while disarmed",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Bind DSMX", "Bind now?"),
    },
    Confirmable {
        id: "canRestart",
        label: "Restart a CAN node (VEHICLE > DroneCAN)",
        place: Place::Setup,
        hint: "The device (GPS, compass, ESC…) stops working while it restarts",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Restart", "Restart it?"),
    },
    Confirmable {
        id: "firmwareFlash",
        label: "Load firmware onto the flight controller (VEHICLE > Install Firmware)",
        place: Place::Setup,
        hint: "Erases the board's firmware and writes the file's; the board is out of action until it ends",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Load firmware", "Load it?"),
    },
    Confirmable {
        id: "firmwareUpdateBootloader",
        label: "Update the autopilot's bootloader (VEHICLE > Install Firmware)",
        place: Place::Setup,
        hint: "ArduPilot rewrites its bootloader; losing power while it writes leaves the board needing DFU mode",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Update bootloader", "Update it?"),
    },
    Confirmable {
        id: "firmwareInstallBootloader",
        label: "Install a bootloader through DFU mode (VEHICLE > Install Firmware)",
        place: Place::Setup,
        hint: "Erases the start of the chip's flash and writes the bootloader file",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Install bootloader", "Install it?"),
    },
    Confirmable {
        id: "canUpdate",
        label: "Update a CAN node's firmware (VEHICLE > DroneCAN)",
        place: Place::Setup,
        hint: "The device is out of action until the update ends",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Update", "Update it?"),
    },
    Confirmable {
        id: "canParamsReset",
        label: "Reset a CAN node's parameters to defaults (VEHICLE > DroneCAN)",
        place: Place::Setup,
        hint: "Erases its saved parameters: defaults after it restarts",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Reset to defaults", "Erase them?"),
    },
    Confirmable {
        id: "gcsSysid",
        label: "Change This GCS ID (SETTINGS > General, VEHICLE > Failsafes)",
        place: Place::Connection,
        hint: "The open link switches at once: a vehicle whose SYSID_MYGCS is the old id stops counting MCS's heartbeats (its GCS failsafe trips) and RC overrides",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Apply", "Change id?"),
    },
    Confirmable {
        id: "relayControl",
        label: "Give a relayed ground station control (SETTINGS > GCS Relay)",
        place: Place::Connection,
        hint: "Lets the ground stations on that endpoint arm, change modes, write missions and parameters",
        def: TWICE,
        always: false,
        sample: Sample::Danger("Full control", "Allow control?"),
    },
    Confirmable {
        id: "rtkBase",
        label: "Restart the RTK base's survey-in or set it to a saved position (SETTINGS > RTK / GPS Inject)",
        place: Place::Connection,
        hint: "The corrections stop or change while the base starts over: a vehicle using them loses RTK Fixed",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Restart survey-in", "Restart it?"),
    },
    Confirmable {
        id: "canSlcan",
        label: "Switch the autopilot's USB to SLCAN (VEHICLE > DroneCAN)",
        place: Place::Setup,
        hint: "Closes MAVLink on that port until DroneCAN disconnects",
        def: TWICE,
        always: false,
        sample: Sample::Primary("Connect", "Switch to SLCAN?"),
    },
    Confirmable {
        id: "serialPassthrough",
        label: "Start serial passthrough (VEHICLE > Passthrough)",
        place: Place::Setup,
        hint: "MCS disconnects and leaves the autopilot's USB port to another program",
        def: TWICE,
        always: false,
        sample: Sample::Primary("Start passthrough", "Hand the port over?"),
    },
    Confirmable {
        id: "passthroughKeep",
        label: "Leave a passthrough's settings on the vehicle (VEHICLE > Passthrough)",
        place: Place::Setup,
        hint: "MCS forgets the values the parameters had before",
        def: TWICE,
        always: false,
        sample: Sample::Plain("Leave them as they are", "Forget the old values?"),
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
                ("disconnect", Mode::Double)
            ]
        );
        let always: Vec<_> = CONFIRMABLE.iter().filter(|c| c.always).map(|c| c.id).collect();
        assert_eq!(always, ["arm", "disarm", "disconnect"]);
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
        assert_eq!(read(&serde_json::to_string(&s).unwrap()), s);
    }
}
