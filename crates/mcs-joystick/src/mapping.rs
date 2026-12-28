//! What the user set up for the game controller, and the arithmetic from axis to value sent.
//! Pure: no thread, no clock, no I/O.
//!
//! ArduPilot behavior followed (looked up, not remembered):
//! - Mission Planner's joystick (ardupilot.org/copter/docs/common-joystick.html): it sends
//!   RC_CHANNELS_OVERRIDE; each axis can be reversed and given expo from -100 to 100 (0 none, 100
//!   "low response around the middle, very fast response at the edges", -100 the opposite); values
//!   are scaled to the vehicle's RCx_MIN / RCx_TRIM / RCx_MAX. The flight-mode channel must not be
//!   on the joystick (the UI warns; Rust only knows channel numbers).
//! - Stick directions (common-radio-control-calibration.html, Copter and Plane): "For roll,
//!   throttle and yaw channels, the green bars should move in the same direction as the
//!   transmitter's physical sticks. For pitch, the green bar should move in the opposite
//!   direction": so the default setups reverse the pitch axis (forward gives low PWM).
//! - RC_CHANNELS_OVERRIDE (ardupilot.org/dev/docs/mavlink-rcinput.html, mavlink.io common.xml):
//!   chan1-8: 0 releases the channel back to the RC radio, UINT16_MAX ignores the field. MCS
//!   sends 0 for every channel it doesn't drive, and 0 on all eight to hand control back.
//! - ArduSub reads MANUAL_CONTROL (ArduSub_MAVLink_Messages.html: MANUAL_CONTROL is handled);
//!   x, y, r from -1000 to 1000, z from 0 (full down) through 500 (no output) to 1000 (full up),
//!   buttons a bitfield whose bit n is the vehicle's BTNn_FUNCTION (ardusub.com
//!   developers/pymavlink.html "Send Manual Control"; BTNn_FUNCTION in the Sub parameter list).

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::pad::{AxisKind, GAMEPAD_BACK, PadInfo, PadKind, PadState, device_name, gamepad_info};

/// Which message carries the sticks: chosen by the vehicle's firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OutputKind {
    /// RC_CHANNELS_OVERRIDE: ArduPlane, ArduCopter, ArduRover.
    RcOverride,
    /// MANUAL_CONTROL: ArduSub.
    ManualControl,
}

/// A MANUAL_CONTROL axis (ArduSub: x forward, y lateral, z vertical, r yaw).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ManualAxis {
    X,
    Y,
    Z,
    R,
}

/// What an axis drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AxisTarget {
    /// An RC channel, 1 to 8 (RC_CHANNELS_OVERRIDE).
    Channel { channel: u8 },
    /// A MANUAL_CONTROL axis.
    Manual { axis: ManualAxis },
}

/// An RC channel's range on the vehicle: RCn_MIN, RCn_TRIM, RCn_MAX (PWM µs; parameters are never
/// converted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelRange {
    pub min: u16,
    pub trim: u16,
    pub max: u16,
}

/// One axis of a device and what it drives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AxisBinding {
    /// The device (PadInfo.id): a setup can use several (a stick, pedals, a throttle).
    pub device: String,
    /// The device's axis (PadInfo.axes index).
    pub input: u8,
    /// A lever rests at one end (trigger, throttle, slider, pedal): idle sends RCn_MIN (Sub: no
    /// output), full travel RCn_MAX. Otherwise a stick: centered sends RCn_TRIM.
    #[serde(default)]
    pub lever: bool,
    pub target: AxisTarget,
    /// Stick: the other way. Lever: its idle end is the other one.
    #[serde(default)]
    pub reverse: bool,
    /// -100 to 100, as Mission Planner: 0 straight, 100 gentle in the middle and fast at the
    /// edges, -100 the opposite.
    #[serde(default)]
    pub expo: f32,
    /// Percent of the travel near rest that counts as rest (0 to 50).
    #[serde(default)]
    pub deadzone: f32,
    /// RC channels: the vehicle's RCn_MIN / TRIM / MAX, filled in by the UI from the parameters
    /// when it turns the joystick on (required then).
    #[serde(default)]
    pub range: Option<ChannelRange>,
}

/// What a device button does while the joystick is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ButtonAction {
    /// Sub: held = MANUAL_CONTROL button `index` (0-15), whose job is the vehicle's
    /// BTN<index>_FUNCTION.
    VehicleButton { index: u8 },
    /// An Actions tab button-bank entry (layout/actionsBank.ts id) or a flight mode
    /// (`mode:<name>`), carried out by the UI with that button's confirmation.
    Bank { item: String },
    /// Turn the joystick off (in Rust: works even when the UI doesn't).
    JoystickOff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ButtonBinding {
    /// The device (PadInfo.id).
    pub device: String,
    /// The device's button (PadInfo.buttons index).
    pub button: u16,
    pub action: ButtonAction,
}

/// The whole setup for one kind of vehicle. Each binding names its device, so one setup can take
/// pitch and roll from a stick, yaw from rudder pedals and throttle from a throttle unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JoystickConfig {
    pub output: OutputKind,
    pub axes: Vec<AxisBinding>,
    pub buttons: Vec<ButtonBinding>,
    /// How many times a second the vehicle is sent the sticks ([`MIN_RATE`] to [`MAX_RATE`]).
    #[serde(default = "default_rate")]
    pub rate_hz: u16,
}

/// Sends a second. ArduPilot's docs give no rate (common-joystick.html, mavlink-rcinput.html), only
/// timeouts, which the UI checks the rate against; they say a link shared with telemetry lags, so a
/// slow radio may need fewer.
pub const DEFAULT_RATE: u16 = 25;
pub const MIN_RATE: u16 = 5;
pub const MAX_RATE: u16 = 50;

fn default_rate() -> u16 {
    DEFAULT_RATE
}

/// Every device's latest reading, by PadInfo.id (a device not there: no entry).
pub type Readings = BTreeMap<String, PadState>;

fn axis_value(r: &Readings, b: &AxisBinding) -> f32 {
    r.get(&b.device).map_or(0.0, |p| p.axis(b.input))
}

fn pressed(r: &Readings, b: &ButtonBinding) -> bool {
    r.get(&b.device).is_some_and(|p| p.pressed(b.button))
}

/// The vehicles a default setup is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JoystickPreset {
    Plane,
    Copter,
    Rover,
    Sub,
}

/// What goes to the vehicle (`JoystickOutput` in the UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Output {
    /// RC_CHANNELS_OVERRIDE chan1-8 (0 = released to the radio).
    Rc { channels: [u16; 8] },
    /// MANUAL_CONTROL.
    Manual { x: i16, y: i16, z: i16, r: i16, buttons: u16 },
}

/// Axes within this much of rest count as let go when the joystick is turned on (or the
/// binding's deadzone, when larger), if what they would send is within it too: an expo below 0
/// makes much of a small movement.
pub const REST_TOLERANCE: f32 = 0.10;

const fn ch(channel: u8) -> AxisTarget {
    AxisTarget::Channel { channel }
}
const fn man(axis: ManualAxis) -> AxisTarget {
    AxisTarget::Manual { axis }
}

impl JoystickConfig {
    /// The setup a new user starts from, with the devices plugged in (`devices[0]` first: an
    /// XInput gamepad, else a stick; none: XInput gamepad 1).
    ///
    /// An Xbox-style gamepad, "mode 2": Plane / Copter left stick throttle and yaw, right stick
    /// roll and pitch (ArduPilot's default RCMAP: 1 roll, 2 pitch, 3 throttle, 4 yaw); Rover left
    /// stick throttle (channel 3), right stick steering (channel 1); Sub left stick vertical and
    /// yaw, right stick forward and lateral. Back turns the joystick off.
    ///
    /// A joystick: the stick rolls and pitches. Yaw: rudder pedals when there are some (a device
    /// without a stick that has a rudder or twist axis), else the stick's twist. Plane / Copter
    /// throttle, as a lever: a throttle unit when there is one (a device without a stick that has
    /// a throttle, Z or slider axis), else the stick's throttle axis (else Z, the usual throttle of
    /// a HID stick, else a slider or dial). Rover steers with X and drives with Y (a centered
    /// stick: Rover's throttle is reversible around trim). Sub forward / lateral on the stick, yaw
    /// as above. No button is bound (the user picks one for Joystick off).
    pub fn preset(p: JoystickPreset, devices: &[PadInfo]) -> JoystickConfig {
        use AxisKind::*;
        let fallback = gamepad_info(0);
        let primary = devices.first().unwrap_or(&fallback);
        let on = |d: &PadInfo, kinds: &[AxisKind]| kinds.iter().find_map(|k| d.axis(*k)).map(|i| (d.clone(), i));
        let bind = |src: Option<(PadInfo, u8)>, target: AxisTarget, reverse: bool| {
            src.and_then(|(d, i)| {
                Some(AxisBinding {
                    device: d.id.clone(),
                    input: i,
                    lever: d.axes.get(i as usize)?.lever,
                    target,
                    reverse,
                    expo: 0.0,
                    deadzone: 5.0,
                    range: None,
                })
            })
        };
        let gamepad = primary.kind == PadKind::Gamepad;
        let no_stick = |d: &&PadInfo| d.axis(X).is_none() && d.axis(Y).is_none();
        let others: Vec<&PadInfo> = if gamepad { vec![] } else { devices.iter().skip(1).filter(no_stick).collect() };
        let pedals = others.iter().find(|d| d.axis(Rudder).or(d.axis(Rz)).is_some());
        let throttle_unit = others
            .iter()
            .find(|d| Some(d.id.as_str()) != pedals.map(|p| p.id.as_str()) && d.axis(Throttle).or(d.axis(Z)).or(d.axis(Slider)).is_some());
        let (roll, pitch) = if gamepad {
            (on(primary, &[RightX]), on(primary, &[RightY]))
        } else {
            (on(primary, &[X]), on(primary, &[Y]))
        };
        let yaw = if gamepad {
            on(primary, &[LeftX])
        } else {
            pedals.and_then(|d| on(d, &[Rudder, Rz])).or_else(|| on(primary, &[Rz, Rudder]))
        };
        let throttle = if gamepad {
            on(primary, &[LeftY])
        } else {
            throttle_unit
                .and_then(|d| on(d, &[Throttle, Z, Slider]))
                .or_else(|| on(primary, &[Throttle, Z, Slider, Dial, Accelerator]))
        };
        let (output, axes) = match p {
            JoystickPreset::Plane | JoystickPreset::Copter => (
                OutputKind::RcOverride,
                vec![
                    bind(roll, ch(1), false),
                    bind(pitch, ch(2), true),
                    bind(throttle, ch(3), false),
                    bind(yaw, ch(4), false),
                ],
            ),
            JoystickPreset::Rover => {
                let drive = if gamepad { on(primary, &[LeftY]) } else { on(primary, &[Y]) };
                let steer = if gamepad { on(primary, &[RightX]) } else { on(primary, &[X, Steering]) };
                (
                    OutputKind::RcOverride,
                    vec![bind(steer, ch(1), false), bind(drive, ch(3), false).map(|b| AxisBinding { lever: false, ..b })],
                )
            }
            JoystickPreset::Sub => {
                let vertical = if gamepad { on(primary, &[LeftY]) } else { None };
                (
                    OutputKind::ManualControl,
                    vec![
                        bind(pitch, man(ManualAxis::X), false),
                        bind(roll, man(ManualAxis::Y), false),
                        bind(vertical, man(ManualAxis::Z), false),
                        bind(yaw, man(ManualAxis::R), false),
                    ],
                )
            }
        };
        let buttons = if gamepad {
            vec![ButtonBinding {
                device: primary.id.clone(),
                button: GAMEPAD_BACK,
                action: ButtonAction::JoystickOff,
            }]
        } else {
            vec![]
        };
        JoystickConfig {
            output,
            axes: axes.into_iter().flatten().collect(),
            buttons,
            rate_hz: DEFAULT_RATE,
        }
    }

    /// The time from one send to the next.
    pub fn send_period(&self) -> Duration {
        Duration::from_secs(1) / u32::from(self.rate_hz.max(1))
    }

    /// The devices it uses, each once, in the order first bound.
    pub fn devices(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for d in self.axes.iter().map(|b| &b.device).chain(self.buttons.iter().map(|b| &b.device)) {
            if !out.contains(d) {
                out.push(d.clone());
            }
        }
        out
    }

    /// Whether it can be used as it is; the text says what is wrong.
    pub fn validate(&self) -> Result<(), String> {
        if self.axes.is_empty() && self.buttons.is_empty() {
            return Err("nothing is bound: give an axis a job".into());
        }
        if self
            .axes
            .iter()
            .map(|b| &b.device)
            .chain(self.buttons.iter().map(|b| &b.device))
            .any(|d| d.is_empty())
        {
            return Err("a binding has no device".into());
        }
        if !(MIN_RATE..=MAX_RATE).contains(&self.rate_hz) {
            return Err(format!("the send rate must be from {MIN_RATE} to {MAX_RATE} Hz"));
        }
        let mut channels = [false; 9];
        for b in &self.axes {
            let axis = format!("axis {}", u32::from(b.input) + 1);
            if !(-100.0..=100.0).contains(&b.expo) || !b.expo.is_finite() {
                return Err(format!("{axis}: expo must be from -100 to 100"));
            }
            if !(0.0..=50.0).contains(&b.deadzone) || !b.deadzone.is_finite() {
                return Err(format!("{axis}: deadzone must be from 0 to 50%"));
            }
            match (self.output, b.target) {
                (OutputKind::RcOverride, AxisTarget::Channel { channel }) => {
                    if !(1..=8).contains(&channel) {
                        return Err(format!("channel {channel}: only channels 1 to 8 can be driven"));
                    }
                    if channels.get_mut(channel as usize).is_none_or(|driven| std::mem::replace(driven, true)) {
                        return Err(format!("channel {channel} is driven by two axes"));
                    }
                    if let Some(r) = b.range
                        && !(r.min < r.max && r.min <= r.trim && r.trim <= r.max)
                    {
                        return Err(format!(
                            "channel {channel}: RC{channel}_MIN / TRIM / MAX ({} / {} / {}) are out of order",
                            r.min, r.trim, r.max
                        ));
                    }
                }
                (OutputKind::ManualControl, AxisTarget::Manual { .. }) => {}
                (OutputKind::RcOverride, _) => return Err("this vehicle takes RC channels, not Sub axes".into()),
                (OutputKind::ManualControl, _) => return Err("this vehicle takes Sub axes, not RC channels".into()),
            }
        }
        let mut seen = HashSet::new();
        for b in &self.buttons {
            if !seen.insert((&b.device, b.button)) {
                return Err(format!("button {} has two jobs", u32::from(b.button) + 1));
            }
            if let ButtonAction::VehicleButton { index } = b.action {
                if self.output != OutputKind::ManualControl {
                    return Err("vehicle buttons (BTNn_FUNCTION) are for ArduSub only".into());
                }
                if index > 15 {
                    return Err(format!("vehicle button {index}: 0 to 15"));
                }
            }
        }
        Ok(())
    }

    /// Whether every device it uses is plugged in and has the axes and buttons it uses.
    pub fn fits(&self, devices: &[PadInfo]) -> Result<(), String> {
        let find = |id: &str| {
            devices
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| format!("{} isn't plugged in (plug it in, or bind other devices)", device_name(devices, id)))
        };
        for b in &self.axes {
            let d = find(&b.device)?;
            if b.input as usize >= d.axes.len() {
                return Err(format!("{} has no axis {} (the setup is for another device)", d.name, u32::from(b.input) + 1));
            }
        }
        for b in &self.buttons {
            let d = find(&b.device)?;
            if b.button as usize >= d.buttons.len() {
                return Err(format!(
                    "{} has no button {} (the setup is for another device)",
                    d.name,
                    u32::from(b.button) + 1
                ));
            }
        }
        Ok(())
    }

    /// Ready to send: valid, and every RC channel has the vehicle's range.
    pub fn ready(&self) -> Result<(), String> {
        self.validate()?;
        for b in &self.axes {
            if let (AxisTarget::Channel { channel }, None) = (b.target, b.range) {
                return Err(format!("MCS doesn't know RC{channel}_MIN / TRIM / MAX: the vehicle hasn't sent them yet"));
            }
        }
        Ok(())
    }

    /// The first axis its device hasn't told yet (or whose device isn't there), if any.
    pub fn unread(&self, pads: &Readings) -> Option<&AxisBinding> {
        self.axes.iter().find(|b| !pads.get(&b.device).is_some_and(|p| p.is_read(b.input)))
    }

    /// The first axis that isn't at rest (stick centered, lever at idle), if any.
    pub fn not_at_rest<'a>(&'a self, pads: &Readings) -> Option<&'a AxisBinding> {
        self.axes
            .iter()
            .find(|b| !let_go(b, axis_value(pads, b)) || shape(b, axis_value(pads, b)).abs() > REST_TOLERANCE)
    }

    /// Whether only its expo keeps this axis from being at rest ([`Self::not_at_rest`]).
    pub fn off_by_expo(&self, b: &AxisBinding, pads: &Readings) -> bool {
        let_go(b, axis_value(pads, b))
    }

    /// What to send for these readings. Call only on a [`validate`](Self::validate)d config.
    pub fn output(&self, pad: &Readings) -> Output {
        match self.output {
            OutputKind::RcOverride => {
                let mut channels = [0u16; 8];
                for b in &self.axes {
                    let (AxisTarget::Channel { channel }, Some(r)) = (b.target, b.range) else {
                        continue;
                    };
                    let Some(slot) = channels.get_mut(channel as usize - 1) else { continue };
                    *slot = pwm(b, axis_value(pad, b), r);
                }
                Output::Rc { channels }
            }
            OutputKind::ManualControl => {
                let mut sum = [0f32; 4];
                for b in &self.axes {
                    if let AxisTarget::Manual { axis } = b.target
                        && let Some(sum) = sum.get_mut(axis as usize)
                    {
                        let n = shape(b, axis_value(pad, b));
                        *sum += if b.reverse && !b.lever { -n } else { n };
                    }
                }
                let s = sum.map(|v| v.clamp(-1.0, 1.0));
                let buttons = self.buttons.iter().fold(0u16, |acc, b| match b.action {
                    ButtonAction::VehicleButton { index } if pressed(pad, b) => acc | (1 << index),
                    _ => acc,
                });
                Output::Manual {
                    x: (s[0] * 1000.0).round() as i16,
                    y: (s[1] * 1000.0).round() as i16,
                    z: (500.0 + s[2] * 500.0).round() as i16,
                    r: (s[3] * 1000.0).round() as i16,
                    buttons,
                }
            }
        }
    }

    /// What to send when the joystick stops: every RC channel back to the radio; Sub, sticks
    /// centered and no buttons (thrusters stop; FS_PILOT_INPUT acts after FS_PILOT_TIMEOUT).
    pub fn release(&self) -> Output {
        release(self.output)
    }
}

pub fn release(output: OutputKind) -> Output {
    match output {
        OutputKind::RcOverride => Output::Rc { channels: [0; 8] },
        OutputKind::ManualControl => Output::Manual {
            x: 0,
            y: 0,
            z: 500,
            r: 0,
            buttons: 0,
        },
    }
}

/// A lever's travel from its idle end, 0 to 1 (reverse: idle is the +1 end).
fn lever_travel(b: &AxisBinding, raw: f32) -> f32 {
    let f = (raw.clamp(-1.0, 1.0) + 1.0) / 2.0;
    if b.reverse { 1.0 - f } else { f }
}

/// How far from rest an axis is, 0 to 1.
fn from_rest(b: &AxisBinding, raw: f32) -> f32 {
    if b.lever { lever_travel(b, raw) } else { raw.abs().min(1.0) }
}

/// Near enough to rest to be let go, whatever it sends there.
fn let_go(b: &AxisBinding, raw: f32) -> bool {
    from_rest(b, raw) <= REST_TOLERANCE.max(b.deadzone / 100.0)
}

/// The axis after its deadzone and expo: sticks -1..1 (not reversed), levers 0 (idle) to 1.
pub fn shape(b: &AxisBinding, raw: f32) -> f32 {
    let v = if b.lever { lever_travel(b, raw) } else { raw.clamp(-1.0, 1.0) };
    let dz = (b.deadzone / 100.0).clamp(0.0, 0.5);
    let a = v.abs();
    let a = if a <= dz { 0.0 } else { (a - dz) / (1.0 - dz) };
    let e = (b.expo / 100.0).clamp(-1.0, 1.0);
    let a = if e >= 0.0 {
        (1.0 - e) * a + e * a.powi(3)
    } else {
        (1.0 + e) * a - e * (1.0 - (1.0 - a).powi(3))
    };
    a.copysign(v)
}

/// An axis as PWM in the channel's range. Stick: trim at rest, max / min at the ends (each half
/// scaled on its own, so an off-center trim stays the rest value). Lever: min at idle, max at full
/// travel.
pub fn pwm(b: &AxisBinding, raw: f32, r: ChannelRange) -> u16 {
    let n = shape(b, raw);
    let (min, trim, max) = (r.min as f32, r.trim as f32, r.max as f32);
    let v = if b.lever {
        min + n.clamp(0.0, 1.0) * (max - min)
    } else {
        let n = if b.reverse { -n } else { n };
        if n >= 0.0 { trim + n * (max - trim) } else { trim + n * (trim - min) }
    };
    v.round().clamp(min, max) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::pad_info;
    use crate::pad::gamepad_info;

    const R: ChannelRange = ChannelRange {
        min: 1100,
        trim: 1520,
        max: 1900,
    };
    const PAD: &str = "xinput:0";
    // Gamepad axis indices.
    const LX: u8 = 0;
    const LY: u8 = 1;
    const RT: u8 = 5;

    fn rc(input: u8, channel: u8) -> AxisBinding {
        AxisBinding {
            device: PAD.into(),
            input,
            lever: false,
            target: ch(channel),
            reverse: false,
            expo: 0.0,
            deadzone: 0.0,
            range: Some(R),
        }
    }

    fn lever(input: u8, channel: u8) -> AxisBinding {
        AxisBinding {
            lever: true,
            ..rc(input, channel)
        }
    }

    fn cfg(output: OutputKind, axes: Vec<AxisBinding>) -> JoystickConfig {
        JoystickConfig {
            output,
            axes,
            buttons: vec![],
            rate_hz: DEFAULT_RATE,
        }
    }

    fn gp(sticks: [f32; 4], triggers: [f32; 2]) -> Readings {
        Readings::from([(PAD.to_string(), PadState::gamepad(sticks, triggers, &[]))])
    }

    fn vkb() -> PadInfo {
        use AxisKind::*;
        pad_info(
            "hid:231d:0205".into(),
            "VKBsim Gladiator EVO L SEM".into(),
            &[X, Y, Z, Rx, Ry, Rz, Slider],
            &[1, 2],
            1,
        )
    }

    fn moza() -> PadInfo {
        use AxisKind::*;
        pad_info("hid:346e:1200".into(), "MOZA MRP Rudder Pedals".into(), &[Rx, Ry, Rz], &[], 0)
    }

    fn throttle_unit() -> PadInfo {
        use AxisKind::*;
        pad_info("hid:1:1".into(), "Throttle".into(), &[Z, Slider], &[1, 2, 3], 0)
    }

    /// Channel → (device, axis, lever, reverse).
    fn by_channel(c: &JoystickConfig) -> Vec<(u8, String, u8, bool, bool)> {
        c.axes
            .iter()
            .map(|b| {
                (
                    if let AxisTarget::Channel { channel } = b.target { channel } else { 0 },
                    b.device.clone(),
                    b.input,
                    b.lever,
                    b.reverse,
                )
            })
            .collect()
    }

    #[test]
    fn sticks_scale_to_the_vehicles_min_trim_max() {
        let b = rc(LY, 3);
        assert_eq!(pwm(&b, 0.0, R), 1520, "rest is the vehicle's trim, not 1500");
        assert_eq!(pwm(&b, 1.0, R), 1900);
        assert_eq!(pwm(&b, -1.0, R), 1100);
        assert_eq!(pwm(&b, 0.5, R), 1710);
        assert_eq!(pwm(&b, -0.5, R), 1310);
        let rev = AxisBinding { reverse: true, ..b };
        assert_eq!(pwm(&rev, 1.0, R), 1100);
    }

    #[test]
    fn levers_go_from_min_at_idle_to_max() {
        let b = lever(RT, 3);
        assert_eq!(pwm(&b, -1.0, R), 1100, "idle");
        assert_eq!(pwm(&b, 0.0, R), 1500, "half way");
        assert_eq!(pwm(&b, 1.0, R), 1900);
        // A throttle whose idle (pulled back) reads as its maximum: reverse picks that end.
        let rev = AxisBinding { reverse: true, ..b };
        assert_eq!(pwm(&rev, 1.0, R), 1100);
        assert_eq!(pwm(&rev, -1.0, R), 1900);
    }

    #[test]
    fn deadzone_and_expo_keep_the_ends_and_the_middle() {
        let b = AxisBinding {
            deadzone: 10.0,
            expo: 100.0,
            ..rc(LX, 1)
        };
        assert_eq!(shape(&b, 0.08), 0.0, "inside the deadzone");
        assert_eq!(shape(&b, 1.0), 1.0);
        assert_eq!(shape(&b, -1.0), -1.0);
        // Expo 100: gentle in the middle (cubic), so half travel past the deadzone is 1/8.
        assert!((shape(&b, 0.55) - 0.125).abs() < 1e-5);
        // Expo -100: fast in the middle.
        let fast = AxisBinding {
            expo: -100.0,
            deadzone: 0.0,
            ..b.clone()
        };
        assert!((shape(&fast, 0.5) - 0.875).abs() < 1e-5);
        let straight = AxisBinding { expo: 0.0, deadzone: 0.0, ..b };
        assert!((shape(&straight, 0.3) - 0.3).abs() < 1e-6);
        // A lever's deadzone is at its idle end.
        let l = AxisBinding {
            deadzone: 10.0,
            ..lever(RT, 3)
        };
        assert_eq!(shape(&l, -0.85), 0.0);
    }

    #[test]
    fn unused_channels_are_released_to_the_radio() {
        let c = cfg(OutputKind::RcOverride, vec![rc(LY, 3)]);
        assert_eq!(
            c.output(&gp([0.0, 1.0, 0.0, 0.0], [0.0; 2])),
            Output::Rc {
                channels: [0, 0, 1900, 0, 0, 0, 0, 0]
            }
        );
        assert_eq!(c.release(), Output::Rc { channels: [0; 8] });
    }

    #[test]
    fn gamepad_presets_push_pitch_forward_to_low_pwm() {
        let pad = gamepad_info(0);
        let mut c = JoystickConfig::preset(JoystickPreset::Copter, std::slice::from_ref(&pad));
        for b in &mut c.axes {
            b.range = Some(R);
            b.deadzone = 0.0;
        }
        c.validate().unwrap();
        c.fits(&[pad]).unwrap();
        // Right stick forward, left stick up, right stick right.
        let Output::Rc { channels } = c.output(&gp([0.0, 1.0, 1.0, 1.0], [0.0; 2])) else {
            unreachable!()
        };
        assert_eq!(
            channels[..4],
            [1900, 1100, 1900, 1520],
            "roll right high, pitch forward low, throttle up high, yaw centered trim"
        );
        assert_eq!(
            c.buttons,
            vec![ButtonBinding {
                device: PAD.into(),
                button: GAMEPAD_BACK,
                action: ButtonAction::JoystickOff
            }]
        );
        assert_eq!(
            JoystickConfig::preset(JoystickPreset::Copter, &[]),
            JoystickConfig::preset(JoystickPreset::Copter, &[gamepad_info(0)]),
            "nothing plugged in: gamepad 1"
        );
    }

    #[test]
    fn joystick_presets_use_the_stick_twist_and_throttle_lever() {
        let c = JoystickConfig::preset(JoystickPreset::Plane, &[vkb()]);
        let v = "hid:231d:0205".to_string();
        assert_eq!(
            by_channel(&c),
            [
                (1, v.clone(), 0, false, false),
                (2, v.clone(), 1, false, true),
                (3, v.clone(), 2, true, false),
                (4, v.clone(), 5, false, false)
            ],
            "X roll, Y pitch reversed, Z lever throttle, twist yaw"
        );
        assert!(c.buttons.is_empty());
        let rover = JoystickConfig::preset(JoystickPreset::Rover, &[vkb()]);
        assert!(rover.axes.iter().all(|b| !b.lever), "Rover's throttle is centered (reversible around trim)");
        let sub = JoystickConfig::preset(JoystickPreset::Sub, &[vkb()]);
        assert_eq!(sub.axes.len(), 3);
        sub.validate().unwrap();
        // Only pedals: just yaw (the rudder), no stick.
        let p = JoystickConfig::preset(JoystickPreset::Copter, &[moza()]);
        assert_eq!(by_channel(&p), [(4, "hid:346e:1200".to_string(), 2, false, false)]);
    }

    #[test]
    fn several_devices_stick_pedals_and_throttle_unit() {
        let all = [vkb(), moza(), throttle_unit()];
        let mut c = JoystickConfig::preset(JoystickPreset::Plane, &all);
        let (v, m, t) = ("hid:231d:0205".to_string(), "hid:346e:1200".to_string(), "hid:1:1".to_string());
        assert_eq!(
            by_channel(&c),
            [
                (1, v.clone(), 0, false, false),
                (2, v.clone(), 1, false, true),
                (3, t.clone(), 0, true, false),
                (4, m.clone(), 2, false, false)
            ],
            "roll and pitch on the stick, throttle on the throttle unit, yaw on the pedals"
        );
        assert_eq!(c.devices(), [v.clone(), t.clone(), m.clone()]);
        c.fits(&all).unwrap();
        assert!(c.fits(&all[..2]).unwrap_err().contains("hid:1:1 isn't plugged in"));
        for b in &mut c.axes {
            b.range = Some(R);
            b.deadzone = 0.0;
        }
        // Stick centered, throttle half way, right pedal pushed: each device drives its channel.
        let readings = Readings::from([
            (
                v.clone(),
                PadState {
                    axes: vec![0.0; 7],
                    buttons: vec![false; 6],
                    ..Default::default()
                },
            ),
            (
                m.clone(),
                PadState {
                    axes: vec![-1.0, -1.0, 1.0],
                    ..Default::default()
                },
            ),
            (
                t.clone(),
                PadState {
                    axes: vec![0.0, 0.0],
                    buttons: vec![false; 3],
                    ..Default::default()
                },
            ),
        ]);
        let Output::Rc { channels } = c.output(&readings) else { unreachable!() };
        assert_eq!(channels[..4], [1520, 1520, 1500, 1900]);
        assert_eq!(
            c.not_at_rest(&readings).map(|b| b.device.as_str()),
            Some("hid:1:1"),
            "the throttle isn't at idle"
        );
        // A device missing from the readings reads as rest (the runner refuses or stops first).
        let mut missing = readings.clone();
        missing.remove(&m);
        let Output::Rc { channels } = c.output(&missing) else { unreachable!() };
        assert_eq!(channels[3], 1520);
    }

    #[test]
    fn sub_sends_manual_control_with_z_around_500_and_vehicle_buttons() {
        let mut c = JoystickConfig::preset(JoystickPreset::Sub, &[gamepad_info(0)]);
        for b in &mut c.axes {
            b.deadzone = 0.0;
        }
        c.buttons.push(ButtonBinding {
            device: PAD.into(),
            button: 0,
            action: ButtonAction::VehicleButton { index: 3 },
        });
        c.validate().unwrap();
        // Right stick full forward, left stick full up, A held.
        let a_held = Readings::from([(PAD.to_string(), PadState::gamepad([0.0, 1.0, 0.0, 1.0], [0.0; 2], &[0]))]);
        assert_eq!(
            c.output(&a_held),
            Output::Manual {
                x: 1000,
                y: 0,
                z: 1000,
                r: 0,
                buttons: 1 << 3
            }
        );
        let down = c.output(&gp([0.0, -1.0, 0.0, 0.0], [0.0; 2]));
        assert_eq!(
            down,
            Output::Manual {
                x: 0,
                y: 0,
                z: 0,
                r: 0,
                buttons: 0
            }
        );
        assert_eq!(c.output(&gp([0.0; 4], [0.0; 2])), c.release(), "rest is neutral");
    }

    #[test]
    fn validation_says_what_is_wrong() {
        let two = cfg(OutputKind::RcOverride, vec![rc(LY, 3), rc(3, 3)]);
        assert!(two.validate().unwrap_err().contains("two axes"));
        let nine = JoystickConfig {
            axes: vec![rc(LY, 9)],
            ..two.clone()
        };
        assert!(nine.validate().is_err());
        let sub_on_rc = JoystickConfig {
            axes: vec![],
            buttons: vec![ButtonBinding {
                device: PAD.into(),
                button: 0,
                action: ButtonAction::VehicleButton { index: 0 },
            }],
            ..two.clone()
        };
        assert!(sub_on_rc.validate().unwrap_err().contains("ArduSub"));
        let no_range = JoystickConfig::preset(JoystickPreset::Rover, &[gamepad_info(0)]);
        no_range.validate().unwrap();
        assert!(no_range.ready().unwrap_err().contains("RC1_MIN / TRIM / MAX"));
        let bad_range = JoystickConfig {
            axes: vec![AxisBinding {
                range: Some(ChannelRange {
                    min: 1900,
                    trim: 1500,
                    max: 1100,
                }),
                ..rc(LY, 3)
            }],
            ..two.clone()
        };
        assert!(bad_range.validate().is_err());
        assert!(cfg(OutputKind::RcOverride, vec![]).validate().unwrap_err().contains("nothing is bound"));
        for (rate_hz, ok) in [(0, false), (4, false), (5, true), (50, true), (51, false)] {
            let c = JoystickConfig {
                rate_hz,
                ..cfg(OutputKind::RcOverride, vec![rc(LY, 3)])
            };
            assert_eq!(c.validate().is_ok(), ok, "{rate_hz} Hz");
        }
        let nameless = cfg(
            OutputKind::RcOverride,
            vec![AxisBinding {
                device: String::new(),
                ..rc(LY, 3)
            }],
        );
        assert!(nameless.validate().unwrap_err().contains("no device"));
        // The same button number on two devices is two buttons.
        let off = |device: &str| ButtonBinding {
            device: device.into(),
            button: 0,
            action: ButtonAction::JoystickOff,
        };
        let both = JoystickConfig {
            buttons: vec![off(PAD), off("hid:1:1")],
            ..cfg(OutputKind::RcOverride, vec![rc(LY, 3)])
        };
        both.validate().unwrap();
        let twice = JoystickConfig {
            buttons: vec![off(PAD), off(PAD)],
            ..both
        };
        assert!(twice.validate().unwrap_err().contains("two jobs"));
        let far = cfg(OutputKind::RcOverride, vec![rc(12, 3)]);
        assert!(far.fits(&[gamepad_info(0)]).unwrap_err().contains("no axis 13"));
        for p in [JoystickPreset::Plane, JoystickPreset::Copter, JoystickPreset::Rover, JoystickPreset::Sub] {
            JoystickConfig::preset(p, &[gamepad_info(0)]).validate().unwrap();
        }
    }

    #[test]
    fn rest_means_sticks_centered_and_levers_at_idle() {
        let c = cfg(OutputKind::RcOverride, vec![rc(LY, 3), lever(RT, 4)]);
        let first = |r: &Readings| c.not_at_rest(r).map(|b| b.input);
        assert_eq!(first(&gp([0.0, 0.05, 0.0, 0.0], [0.0, 0.02])), None);
        assert_eq!(first(&gp([0.0, 0.5, 0.0, 0.0], [0.0, 0.0])), Some(LY));
        assert_eq!(first(&gp([0.0, 0.0, 0.0, 0.0], [0.0, 0.9])), Some(RT));
        // An axis nothing is bound to doesn't count.
        assert_eq!(first(&gp([1.0, 0.0, 0.0, 0.0], [0.0; 2])), None);
        // A reversed lever idles at its other end.
        let rev = cfg(OutputKind::RcOverride, vec![AxisBinding { reverse: true, ..lever(RT, 3) }]);
        assert!(rev.not_at_rest(&gp([0.0; 4], [0.0, 1.0])).is_none());
        assert!(rev.not_at_rest(&gp([0.0; 4], [0.0, 0.0])).is_some());
    }

    #[test]
    fn at_rest_an_axis_sends_next_to_nothing() {
        let stick = |expo, deadzone, raw| {
            let c = cfg(OutputKind::RcOverride, vec![AxisBinding { expo, deadzone, ..rc(LY, 3) }]);
            let at = |raw| c.not_at_rest(&gp([0.0, raw, 0.0, 0.0], [0.0; 2])).is_none();
            assert_eq!(at(raw), at(-raw), "both ways alike");
            at(raw)
        };
        // Expo -100: 9% of the travel would send 25%, 3% sends 9%.
        assert!(!stick(-100.0, 0.0, 0.09));
        assert!(stick(-100.0, 0.0, 0.03) && stick(-100.0, 0.0, 0.0));
        assert!(!stick(-50.0, 0.0, 0.09) && stick(-50.0, 0.0, 0.05));
        // No expo, or a gentle middle: by the travel, however little it would send.
        for expo in [0.0, 30.0, 100.0] {
            assert!(stick(expo, 0.0, 0.09) && !stick(expo, 0.0, 0.11), "expo {expo}");
        }
        // Within the deadzone nothing is sent; just past it, by what is.
        for expo in [-100.0, 0.0, 100.0] {
            assert!(stick(expo, 20.0, 0.19) && !stick(expo, 20.0, 0.21), "expo {expo}");
        }
        assert!(stick(-100.0, 5.0, 0.07) && !stick(-100.0, 5.0, 0.09));

        // Levers, 0 (idle) to 1 of their travel: the same from the idle end, whichever it is.
        for reverse in [false, true] {
            let at = |expo, travel: f32| {
                let c = cfg(OutputKind::RcOverride, vec![AxisBinding { expo, reverse, ..lever(LY, 3) }]);
                let raw = if reverse { 1.0 - 2.0 * travel } else { 2.0 * travel - 1.0 };
                c.not_at_rest(&gp([0.0, raw, 0.0, 0.0], [0.0; 2])).is_none()
            };
            assert!(at(-100.0, 0.0) && at(-100.0, 0.03) && !at(-100.0, 0.09));
            assert!(at(0.0, 0.09) && !at(0.0, 0.11) && at(100.0, 0.09) && !at(100.0, 0.11));
            assert!(!at(0.0, 1.0));
        }
    }

    #[test]
    fn config_round_trips_as_the_ui_sends_it() {
        let c = JoystickConfig::preset(JoystickPreset::Sub, &[gamepad_info(0)]);
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains(r#""target":{"kind":"manual","axis":"x"}"#), "{json}");
        assert!(json.contains(r#""action":{"kind":"joystickOff"}"#), "{json}");
        assert!(json.contains(r#""device":"xinput:0""#), "{json}");
        assert_eq!(serde_json::from_str::<JoystickConfig>(&json).unwrap(), c);
    }
}
