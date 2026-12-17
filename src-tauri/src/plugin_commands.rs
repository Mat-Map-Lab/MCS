//! Vehicle commands from plugins (the `command` permission): a service's `command` message, or its
//! page's (`plugin_page_command`). Checked here against the plugin's current permissions, then
//! carried out by the logic runner (`mcs_logic::runner::Logic::request`): it asks the user first
//! (Send / Don't send, as for a logic function) unless they let this plugin send without asking
//! (arm / disarm always ask), sends, waits for the vehicle's answer and logs it on the Messages tab.
//!
//! A plugin may have at most [`MAX_IN_FLIGHT`] commands waiting (for the user or the vehicle);
//! more are refused, so a plugin can't stack up questions or flood the link.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use mcs_logic::model::{Action, ActionKind, Scalar, When};
use mcs_logic::runner::Request;
use mcs_plugin::manifest::PluginPermission;
use mcs_vehicle::mission::Mission;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::logic::LogicApp;
use crate::plugins::PluginHost;

/// Commands a plugin may have waiting at once.
pub(crate) const MAX_IN_FLIGHT: usize = 4;
/// Longest a page's command call waits (a question is 20 s; a mission transfer can take a while).
const PAGE_WAIT: Duration = Duration::from_secs(600);

/// What a plugin may ask a vehicle to do (the logic functions' vehicle actions, plus a mission it
/// supplies for `writeMission`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) enum PluginCommandKind {
    /// `mode`: a mode name of the vehicle's firmware ("RTL", "Loiter").
    SetMode,
    Rtl,
    /// `seq`: the mission item to fly to (vehicle numbering: ArduPilot home = 0).
    GotoWp,
    /// `servo`, `pwm` (µs).
    SetServo,
    /// `relay`, `state` ("on" / "off").
    SetRelay,
    /// `name`, `value`.
    SetParam,
    Arm,
    Disarm,
    /// The vehicle's mission comes back in the result's `mission`.
    ReadMission,
    /// Writes the result's `mission` (needed; an empty one is refused).
    WriteMission,
    /// Any COMMAND_LONG: `command` (MAV_CMD number), `p1`…`p7`.
    Command,
}

impl PluginCommandKind {
    fn action(self) -> ActionKind {
        match self {
            Self::SetMode => ActionKind::SetMode,
            Self::Rtl => ActionKind::Rtl,
            Self::GotoWp => ActionKind::GotoWp,
            Self::SetServo => ActionKind::SetServo,
            Self::SetRelay => ActionKind::SetRelay,
            Self::SetParam => ActionKind::SetParam,
            Self::Arm => ActionKind::Arm,
            Self::Disarm => ActionKind::Disarm,
            Self::ReadMission => ActionKind::ReadMission,
            Self::WriteMission => ActionKind::WriteMission,
            Self::Command => ActionKind::Command,
        }
    }
}

/// A vehicle command from a plugin (service: `{ type: "command", … }`; page: the same fields).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PluginCommand {
    /// The plugin's own id for it, echoed in the result.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub id: Option<String>,
    /// The vehicle; default: the one selected in MCS, else the first.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sysid: Option<u8>,
    pub kind: PluginCommandKind,
    /// SI numbers, as a logic function's action.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<BTreeMap<String, Scalar>>"))]
    pub params: BTreeMap<String, Scalar>,
    /// For `writeMission`.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub mission: Option<Mission>,
}

/// What became of a plugin's command (service: `{ type: "commandResult", … }`).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginCommandResult {
    pub id: Option<String>,
    /// The command in words ("change mode to RTL").
    pub what: String,
    pub ok: bool,
    /// "accepted", "sent", "read", "written", or why not ("not sent (the user said no)",
    /// "denied", "no answer", "no vehicle connected", "the command permission isn't granted"…).
    pub detail: String,
    /// The mission `readMission` read.
    pub mission: Option<Mission>,
}

/// Commands waiting, per plugin id.
#[derive(Default)]
pub(crate) struct InFlight(Mutex<HashMap<String, usize>>);

static NEXT: AtomicU64 = AtomicU64::new(1);

/// Carry out plugin `plugin`'s command; `done` gets the result (at once when it is refused).
pub(crate) fn run<R: Runtime>(app: &AppHandle<R>, plugin: &str, cmd: PluginCommand, done: impl FnOnce(PluginCommandResult) + Send + 'static) {
    let refused = |done: Box<dyn FnOnce(PluginCommandResult) + Send>, detail: String| {
        log::warn!("plugin {plugin}: command {:?} refused: {detail}", cmd.kind);
        done(PluginCommandResult {
            id: cmd.id.clone(),
            what: format!("{:?}", cmd.kind),
            ok: false,
            detail,
            mission: None,
        });
    };
    let done: Box<dyn FnOnce(PluginCommandResult) + Send> = Box::new(done);
    // Its permissions now (not as they were when its service started).
    let info = match app.state::<PluginHost>().registry().find(plugin) {
        Ok(info) => info,
        Err(e) => return refused(done, e),
    };
    if !info.granted.contains(&PluginPermission::Command) {
        return refused(done, "the command permission isn't granted (SETTINGS > Plugins)".into());
    }
    if cmd.kind == PluginCommandKind::WriteMission && cmd.mission.is_none() {
        return refused(done, "writeMission needs the mission to write".into());
    }
    let in_flight = app.state::<InFlight>();
    {
        let mut n = in_flight.0.lock().unwrap();
        let count = n.entry(plugin.to_string()).or_default();
        if *count >= MAX_IN_FLIGHT {
            return refused(done, format!("{MAX_IN_FLIGHT} commands are already waiting"));
        }
        *count += 1;
    }
    let name = info.manifest.as_ref().map_or_else(|| plugin.to_string(), |m| m.name.clone());
    let action = Action {
        id: format!("plugin-{}", NEXT.fetch_add(1, Ordering::Relaxed)),
        kind: cmd.kind.action(),
        when: When::Start,
        params: cmd.params,
    };
    log::info!(
        "plugin {plugin}: command {:?} ({})",
        cmd.kind,
        match (info.send_without_asking, info.send_without_asking_armed) {
            (false, _) => "asks first",
            (true, false) => "sent without asking unless armed",
            (true, true) => "sent without asking",
        }
    );
    let (app2, plugin2, id) = (app.clone(), plugin.to_string(), cmd.id);
    app.state::<LogicApp>().0.request(
        Request {
            from: name,
            action,
            sysid: cmd.sysid,
            ask: !info.send_without_asking,
            ask_when_armed: !info.send_without_asking_armed,
            mission: cmd.mission,
        },
        move |o, mission| {
            if let Some(c) = app2.state::<InFlight>().0.lock().unwrap().get_mut(&plugin2) {
                *c = c.saturating_sub(1);
            }
            done(PluginCommandResult {
                id,
                what: o.what,
                ok: o.ok,
                detail: o.detail,
                mission,
            });
        },
    );
}

/// A page of plugin `id` sends a vehicle command; resolves with its result (after the user's
/// answer and the vehicle's, when asked).
#[tauri::command]
pub async fn plugin_page_command<R: Runtime>(app: AppHandle<R>, id: String, command: PluginCommand) -> Result<PluginCommandResult, String> {
    let (tx, rx) = mpsc::channel();
    run(&app, &id, command, move |r| drop(tx.send(r)));
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(PAGE_WAIT).map_err(|_| "no answer from MCS".to_string()))
        .await
        .map_err(|e| e.to_string())?
}
