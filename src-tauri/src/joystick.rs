//! Joystick / gamepad control (the Joystick panel): the commands the UI uses and the `joystick`
//! event. The game controller is read and the sticks are sent by mcs-joystick's thread, so a busy or
//! reloading WebView never freezes the sticks; the Hub builds RC_CHANNELS_OVERRIDE (ArduPlane,
//! ArduCopter, ArduRover) or MANUAL_CONTROL (ArduSub) and sends them only on the link and to the
//! vehicle the joystick was turned on for.

use std::sync::Arc;

use mcs_joystick::mapping::{JoystickConfig, JoystickPreset, Output, OutputKind};
use mcs_joystick::pad::PadSource;
use mcs_joystick::runner::{Joystick, JoystickSnapshot, Sender, StopReason, Target};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::modes::Firmware;
use tauri::{AppHandle, Runtime, State};

/// The joystick (managed state).
pub(crate) struct JoystickApp(pub Joystick, pub Arc<Hub>);

/// Start the joystick thread with these game controllers (the PC's: `SystemPads`; tests: a fake).
pub(crate) fn start<R: Runtime>(app: &AppHandle<R>, hub: Arc<Hub>, pads: Box<dyn PadSource>) -> JoystickApp {
    let h = hub.clone();
    let sender: Sender = Arc::new(move |t: Target, out: &Output, release: bool| match *out {
        Output::Rc { channels } => h.rc_override(t.link, t.sysid, channels, release),
        Output::Manual { x, y, z, r, buttons } => h.manual_control(t.link, t.sysid, [x, y, z, r], buttons, release),
    });
    let handle = app.clone();
    let js = Joystick::start(pads, sender, move |e| crate::emit_ui(&handle, e));
    // Whatever closes the link (disconnect, a new link, SITL stopped) releases the sticks first,
    // while the link still works.
    let h = js.handle();
    hub.on_link_closing(move || h.stop_and_release(StopReason::User, "the link it was on was closed in MCS"));
    JoystickApp(js, hub)
}

/// The message a firmware takes the sticks in (None: MCS can't drive it yet).
pub(crate) fn output_for(firmware: Firmware) -> Option<OutputKind> {
    match firmware {
        Firmware::ArduPlane | Firmware::ArduCopter | Firmware::ArduRover => Some(OutputKind::RcOverride),
        Firmware::ArduSub => Some(OutputKind::ManualControl),
        Firmware::Px4 | Firmware::Unknown => None,
    }
}

/// The setup a new user starts from, for a firmware, with the game controllers plugged in (a
/// stick, and rudder pedals or a throttle unit when there are some; none: XInput gamepad 1).
/// None: the firmware isn't supported.
#[tauri::command]
pub async fn joystick_preset(js: State<'_, JoystickApp>, firmware: Firmware) -> Result<Option<JoystickConfig>, String> {
    let p = match firmware {
        Firmware::ArduPlane => JoystickPreset::Plane,
        Firmware::ArduCopter => JoystickPreset::Copter,
        Firmware::ArduRover => JoystickPreset::Rover,
        Firmware::ArduSub => JoystickPreset::Sub,
        Firmware::Px4 | Firmware::Unknown => return Ok(None),
    };
    Ok(Some(JoystickConfig::preset(p, &js.0.devices())))
}

/// The gamepads, what would be sent, whether it is on (the panel asks while it is shown).
#[tauri::command]
pub async fn joystick_state(js: State<'_, JoystickApp>) -> Result<JoystickSnapshot, String> {
    Ok(js.0.snapshot())
}

/// The setup for the vehicle the user works with (None: none). A different one while on turns it
/// off.
#[tauri::command]
pub async fn joystick_set_config(js: State<'_, JoystickApp>, config: Option<JoystickConfig>) -> Result<(), String> {
    js.0.set_config(config)
}

/// Turn the joystick on for vehicle `sysid` on the open link with `config`: the setup the UI
/// checked against that vehicle (it becomes the setup; a different one set later turns it off).
#[tauri::command]
pub async fn joystick_start(js: State<'_, JoystickApp>, sysid: u8, config: JoystickConfig) -> Result<(), String> {
    let hub = &js.1;
    if hub.playback().is_some() {
        return Err("a telemetry log is playing: nothing can be sent".into());
    }
    let (_, firmware) = hub.vehicle_target(sysid)?;
    let output = output_for(firmware).ok_or_else(|| format!("MCS can't drive {firmware:?} with a joystick yet"))?;
    // No link change in between: a start can't land on a link after its closing release went out.
    hub.with_steady_link(|link| js.0.start_with(Target { link, sysid }, output, config))
}

/// Turn the joystick off (hands the channels back to the RC radio).
#[tauri::command]
pub async fn joystick_stop(js: State<'_, JoystickApp>) -> Result<(), String> {
    js.0.stop(StopReason::User, "turned off in MCS");
    Ok(())
}

/// Turn it off and send the whole release now, before the link is taken away by something the
/// Hub doesn't close itself (DroneCAN's SLCAN switching the autopilot's port).
pub(crate) fn release_now<R: Runtime>(app: &AppHandle<R>, detail: &str) {
    use tauri::Manager;
    if let Some(js) = app.try_state::<JoystickApp>() {
        js.0.stop_and_release(StopReason::User, detail);
    }
}

/// How long MCS closing waits for the release (a link that stopped taking writes must not hold
/// the exit up).
const EXIT_RELEASE_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

/// MCS is closing: the release, on its own thread, waited for at most [`EXIT_RELEASE_WAIT`].
pub(crate) fn release_on_exit<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let (done, wait) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("joystick-exit".into()).spawn(move || {
        release_now(&app, "MCS is closing");
        let _ = done.send(());
    });
    if spawned.is_ok() && wait.recv_timeout(EXIT_RELEASE_WAIT).is_err() {
        log::warn!("joystick: the release on exit didn't finish within {EXIT_RELEASE_WAIT:?}");
    }
}
