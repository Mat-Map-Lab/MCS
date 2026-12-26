//! Game controllers as MCS sees them: a device with numbered axes and buttons, read as plain
//! numbers.
//!
//! Two readers on Windows, both of which report the live state whether or not an MCS window has
//! focus (Windows.Gaming.Input doesn't: it only reports input while a window of the process has
//! focus, gilrs' README "Windows", so a click into another program would freeze the sticks where
//! they were and MCS would keep sending that):
//! - XInput (`XInputGetState`): Xbox-style gamepads, up to four (`xinput:0` to `xinput:3`).
//! - Raw HID ([`crate::hid`]): every other joystick, gamepad, throttle, pedals or wheel Windows
//!   lists as a game controller (VKB, Thrustmaster, Virpil, Logitech, ...): `hid:VVVV:PPPP...`.
//!   An XInput gamepad's own HID device is skipped (it is read through XInput).
//!
//! Every axis reads -1 to 1 over its whole travel. Sticks: right and forward / up positive (HID
//! sticks report forward as their low value, so their Y axes are flipped). A trigger or lever
//! reads -1 at one end and 1 at the other ([`AxisInfo::lever`]). Buttons are numbered; a hat
//! (POV) switch is four buttons (up, right, down, left).

use serde::Serialize;

/// How many gamepads XInput can have (XUSER_MAX_COUNT).
pub const XINPUT_SLOTS: u8 = 4;

/// What an axis is (MCS's own use: default setups and names).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisKind {
    // XInput.
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
    // HID Generic Desktop (usage page 0x01).
    X,
    Y,
    Z,
    Rx,
    Ry,
    Rz,
    Slider,
    Dial,
    Wheel,
    // HID Simulation Controls (usage page 0x02).
    Throttle,
    Rudder,
    Accelerator,
    Brake,
    Steering,
}

impl AxisKind {
    pub fn label(self) -> &'static str {
        match self {
            AxisKind::LeftX => "Left stick ↔",
            AxisKind::LeftY => "Left stick ↕",
            AxisKind::RightX => "Right stick ↔",
            AxisKind::RightY => "Right stick ↕",
            AxisKind::LeftTrigger => "Left trigger",
            AxisKind::RightTrigger => "Right trigger",
            AxisKind::X => "X axis",
            AxisKind::Y => "Y axis",
            AxisKind::Z => "Z axis",
            AxisKind::Rx => "X rotation",
            AxisKind::Ry => "Y rotation",
            AxisKind::Rz => "Z rotation (twist)",
            AxisKind::Slider => "Slider",
            AxisKind::Dial => "Dial",
            AxisKind::Wheel => "Wheel",
            AxisKind::Throttle => "Throttle",
            AxisKind::Rudder => "Rudder",
            AxisKind::Accelerator => "Accelerator",
            AxisKind::Brake => "Brake",
            AxisKind::Steering => "Steering",
        }
    }

    /// Whether it usually rests at one end (a trigger, throttle lever, slider or pedal) rather
    /// than in the middle. Only the default for a new binding: the user can change it.
    pub fn lever(self) -> bool {
        matches!(
            self,
            AxisKind::LeftTrigger
                | AxisKind::RightTrigger
                | AxisKind::Z
                | AxisKind::Slider
                | AxisKind::Dial
                | AxisKind::Throttle
                | AxisKind::Accelerator
                | AxisKind::Brake
        )
    }
}

/// An axis of a device.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AxisInfo {
    /// As the user knows it ("Left stick ↕", "Z rotation (twist)", "Slider 2").
    pub name: String,
    /// It usually rests at one end (trigger, lever, slider, pedal), not in the middle.
    pub lever: bool,
    #[serde(skip)]
    pub kind: Option<AxisKind>,
}

/// What kind of device it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PadKind {
    /// An Xbox-style gamepad (XInput).
    Gamepad,
    /// Any other game controller (HID): joystick, throttle, pedals, a gamepad that isn't XInput.
    Joystick,
}

/// A game controller on this PC.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PadInfo {
    /// What a setup names it by: `xinput:<slot>`, or `hid:<vendor>:<product>` and its serial
    /// number (or `#2`, `#3` for more of the same without one).
    pub id: String,
    /// The product's name.
    pub name: String,
    pub kind: PadKind,
    /// By index ([`PadState::axes`]).
    pub axes: Vec<AxisInfo>,
    /// Button names by index ([`PadState::buttons`]).
    pub buttons: Vec<String>,
}

impl PadInfo {
    /// The index of the first axis of this kind.
    pub fn axis(&self, kind: AxisKind) -> Option<u8> {
        self.axes.iter().position(|a| a.kind == Some(kind)).map(|i| i as u8)
    }

    pub fn axis_name(&self, i: u8) -> String {
        self.axes
            .get(i as usize)
            .map_or_else(|| format!("axis {}", u32::from(i) + 1), |a| a.name.clone())
    }

    pub fn button_name(&self, i: u16) -> String {
        self.buttons.get(i as usize).cloned().unwrap_or_else(|| format!("button {}", u32::from(i) + 1))
    }
}

/// A device at one moment.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PadState {
    /// -1 to 1, by [`PadInfo::axes`] index.
    pub axes: Vec<f32>,
    /// Held, by [`PadInfo::buttons`] index.
    pub buttons: Vec<bool>,
    /// The axes the device hasn't told yet, by index: their value in `axes` means nothing. A HID
    /// device may send its axes in several reports, each only when something in it moves.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<u8>,
}

impl PadState {
    /// An axis (0 when the device has no such axis).
    pub fn axis(&self, i: u8) -> f32 {
        self.axes.get(i as usize).copied().unwrap_or(0.0)
    }

    /// Whether the device has told this axis.
    pub fn is_read(&self, i: u8) -> bool {
        usize::from(i) < self.axes.len() && !self.unread.contains(&i)
    }

    pub fn pressed(&self, i: u16) -> bool {
        self.buttons.get(i as usize).copied().unwrap_or(false)
    }

    /// An XInput gamepad: sticks -1..1, triggers 0 (released) to 1 (pulled), buttons held.
    pub fn gamepad(sticks: [f32; 4], triggers: [f32; 2], held: &[u16]) -> PadState {
        let mut buttons = vec![false; GAMEPAD_BUTTONS.len()];
        for b in held {
            if let Some(button) = buttons.get_mut(*b as usize) {
                *button = true;
            }
        }
        let t = triggers.map(|v| v * 2.0 - 1.0);
        PadState {
            axes: vec![sticks[0], sticks[1], sticks[2], sticks[3], t[0], t[1]],
            buttons,
            unread: Vec::new(),
        }
    }
}

/// Where game controllers are read from.
pub trait PadSource: Send {
    /// The devices there now (called about once a second).
    fn scan(&mut self) -> Vec<PadInfo>;
    /// A device now; None when it is gone, or (HID) hasn't reported yet.
    fn read(&mut self, id: &str) -> Option<PadState>;
}

/// XInput's buttons, in [`PadState::buttons`] order, as printed on an Xbox-style gamepad.
pub const GAMEPAD_BUTTONS: [&str; 14] = [
    "A",
    "B",
    "X",
    "Y",
    "LB",
    "RB",
    "Back",
    "Start",
    "Left stick click",
    "Right stick click",
    "D-pad up",
    "D-pad down",
    "D-pad left",
    "D-pad right",
];
/// [`GAMEPAD_BUTTONS`] index of Back (turns the joystick off in the default setups).
pub const GAMEPAD_BACK: u16 = 6;
/// XInput's axes, in [`PadState::axes`] order.
pub const GAMEPAD_AXES: [AxisKind; 6] = [
    AxisKind::LeftX,
    AxisKind::LeftY,
    AxisKind::RightX,
    AxisKind::RightY,
    AxisKind::LeftTrigger,
    AxisKind::RightTrigger,
];

fn gamepad_name(slot: u8) -> String {
    format!("Xbox-style gamepad {}", slot + 1)
}

/// A device as the user knows it, plugged in or not; as `deviceName` in src/joystick/joystick.ts
/// (a HID device's product name is known only while it is plugged in: its id otherwise).
pub fn device_name(devices: &[PadInfo], id: &str) -> String {
    match devices.iter().find(|d| d.id == id) {
        Some(d) => d.name.clone(),
        None => XInput::slot(id).map_or_else(|| id.to_string(), gamepad_name),
    }
}

/// An XInput gamepad's description.
pub fn gamepad_info(slot: u8) -> PadInfo {
    PadInfo {
        id: format!("xinput:{slot}"),
        name: gamepad_name(slot),
        kind: PadKind::Gamepad,
        axes: GAMEPAD_AXES
            .iter()
            .map(|k| AxisInfo {
                name: k.label().into(),
                lever: k.lever(),
                kind: Some(*k),
            })
            .collect(),
        buttons: GAMEPAD_BUTTONS.iter().map(|s| s.to_string()).collect(),
    }
}

/// XInput's stick value (-32768..32767) as -1..1.
pub fn stick(v: i16) -> f32 {
    (v as f32 / 32767.0).clamp(-1.0, 1.0)
}

/// XInput's trigger value (0..255) as -1 (released) to 1 (pulled).
pub fn trigger(v: u8) -> f32 {
    v as f32 / 255.0 * 2.0 - 1.0
}

/// XInput's button bits (XINPUT_GAMEPAD_*) as [`PadState::buttons`].
pub fn buttons_from_xinput(w: u16) -> Vec<bool> {
    // XINPUT_GAMEPAD_* values (XInput.h), in GAMEPAD_BUTTONS order.
    const XI: [u16; 14] = [
        0x1000, 0x2000, 0x4000, 0x8000, 0x0100, 0x0200, 0x0020, 0x0010, 0x0040, 0x0080, 0x0001, 0x0002, 0x0004, 0x0008,
    ];
    XI.iter().map(|x| w & x != 0).collect()
}

/// The PC's XInput gamepads. Elsewhere than Windows, none.
#[derive(Default)]
pub struct XInput;

impl XInput {
    fn slot(id: &str) -> Option<u8> {
        id.strip_prefix("xinput:")?.parse().ok().filter(|s| *s < XINPUT_SLOTS)
    }

    #[cfg(windows)]
    fn read_slot(slot: u8) -> Option<PadState> {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
        let mut s: XINPUT_STATE = unsafe { std::mem::zeroed() };
        // SAFETY: `s` is a valid XINPUT_STATE for the call to fill.
        if unsafe { XInputGetState(slot as u32, &mut s) } != ERROR_SUCCESS {
            return None;
        }
        let g = s.Gamepad;
        Some(PadState {
            axes: vec![
                stick(g.sThumbLX),
                stick(g.sThumbLY),
                stick(g.sThumbRX),
                stick(g.sThumbRY),
                trigger(g.bLeftTrigger),
                trigger(g.bRightTrigger),
            ],
            buttons: buttons_from_xinput(g.wButtons),
            unread: Vec::new(),
        })
    }

    #[cfg(not(windows))]
    fn read_slot(_slot: u8) -> Option<PadState> {
        None
    }
}

impl PadSource for XInput {
    fn scan(&mut self) -> Vec<PadInfo> {
        (0..XINPUT_SLOTS).filter(|s| Self::read_slot(*s).is_some()).map(gamepad_info).collect()
    }

    fn read(&mut self, id: &str) -> Option<PadState> {
        Self::read_slot(Self::slot(id)?)
    }
}

/// Every game controller on this PC: XInput gamepads, then HID devices.
#[derive(Default)]
pub struct SystemPads {
    xinput: XInput,
    hid: crate::hid::Hid,
}

impl PadSource for SystemPads {
    fn scan(&mut self) -> Vec<PadInfo> {
        let mut all = self.xinput.scan();
        all.extend(self.hid.scan());
        all
    }

    fn read(&mut self, id: &str) -> Option<PadState> {
        if id.starts_with("xinput:") { self.xinput.read(id) } else { self.hid.read(id) }
    }
}

/// Devices a test sets by hand (shared with the runner it is given to).
#[derive(Clone, Default)]
pub struct FakePads(pub std::sync::Arc<std::sync::Mutex<Vec<FakePad>>>);

/// A fake device and its state (None: it hasn't reported yet).
pub type FakePad = (PadInfo, Option<PadState>);

impl FakePads {
    /// One XInput-style gamepad, `xinput:0`, at rest.
    pub fn gamepad() -> FakePads {
        let pads = FakePads::default();
        pads.plug(gamepad_info(0), Some(PadState::gamepad([0.0; 4], [0.0; 2], &[])));
        pads
    }

    /// Plug a device in (`state` None: it hasn't reported yet).
    pub fn plug(&self, info: PadInfo, state: Option<PadState>) {
        let mut all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        all.retain(|(i, _)| i.id != info.id);
        all.push((info, state));
    }

    pub fn unplug(&self, id: &str) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|(i, _)| i.id != id);
    }

    pub fn set(&self, id: &str, state: PadState) {
        if let Some(d) = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter_mut()
            .find(|(i, _)| i.id == id)
        {
            d.1 = Some(state);
        }
    }
}

impl PadSource for FakePads {
    fn scan(&mut self) -> Vec<PadInfo> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|(i, _)| i.clone())
            .collect()
    }

    fn read(&mut self, id: &str) -> Option<PadState> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|(i, _)| i.id == id)
            .and_then(|(_, s)| s.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xinput_values_become_plain_numbers() {
        assert_eq!(stick(32767), 1.0);
        assert_eq!(stick(-32768), -1.0);
        assert_eq!(stick(0), 0.0);
        assert_eq!(trigger(255), 1.0);
        assert_eq!(trigger(0), -1.0, "a released trigger is the -1 end of a lever");
        // A (0x1000) and D-pad up (0x0001).
        let b = buttons_from_xinput(0x1001);
        assert!(b[0] && b[10] && b.iter().filter(|x| **x).count() == 2);
        assert_eq!(GAMEPAD_BUTTONS[GAMEPAD_BACK as usize], "Back");
    }

    #[test]
    fn a_gamepad_names_its_axes_and_buttons() {
        let g = gamepad_info(1);
        assert_eq!(g.id, "xinput:1");
        assert_eq!(g.axis(AxisKind::RightY), Some(3));
        assert!(g.axes[4].lever && !g.axes[0].lever);
        assert_eq!(g.button_name(6), "Back");
        assert_eq!(g.axis_name(9), "axis 10");
    }

    #[test]
    fn fake_pads_plug_and_unplug() {
        let mut p = FakePads::gamepad();
        assert_eq!(p.scan().len(), 1);
        assert_eq!(p.read("xinput:0").unwrap().axis(4), -1.0);
        p.unplug("xinput:0");
        assert!(p.read("xinput:0").is_none());
    }
}
