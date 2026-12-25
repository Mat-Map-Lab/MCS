//! Vehicle commands from a plugin's service (src-tauri/src/plugin_commands.rs): checked against
//! its permissions now, then carried out by the logic functions' runner, which asks the user first
//! unless they let this plugin send without asking (arm / disarm always ask).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mcs_logic::model::{Action, ActionKind, Scalar, When};
use mcs_logic::runner::Request;
use mcs_plugin::manifest::PluginPermission;
use mcs_util::sync::lock;
use mcs_vehicle::mission::Mission;
use serde::{Deserialize, Serialize};

use super::host::Host;

/// Commands a plugin may have waiting at once, for the user or the vehicle.
pub const MAX_IN_FLIGHT: usize = 4;

/// What a plugin may ask a vehicle to do (docs/plugins.md, "Vehicle commands").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    SetMode,
    Rtl,
    GotoWp,
    SetServo,
    SetRelay,
    SetParam,
    Arm,
    Disarm,
    ReadMission,
    WriteMission,
    Command,
}

impl Kind {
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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Command {
    /// The plugin's own id for it, given back in the result.
    #[serde(default)]
    id: Option<String>,
    /// The vehicle; else the one selected, else the first.
    #[serde(default)]
    sysid: Option<u8>,
    kind: Kind,
    #[serde(default)]
    params: BTreeMap<String, Scalar>,
    /// For `writeMission`.
    #[serde(default)]
    mission: Option<Mission>,
}

/// What became of it (`commandResult`).
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub id: Option<String>,
    /// In words ("change mode to RTL").
    pub what: String,
    pub ok: bool,
    /// "accepted", "sent", "read", "written", or why not.
    pub detail: String,
    /// What `readMission` read.
    pub mission: Option<Mission>,
}

/// Carry out plugin `plugin`'s command; `done` gets the result (at once when it is refused).
pub fn run(host: &Arc<Host>, plugin: &str, cmd: Command, done: impl FnOnce(Outcome) + Send + 'static) {
    let refused = |detail: String| Outcome {
        id: cmd.id.clone(),
        what: format!("{:?}", cmd.kind),
        ok: false,
        detail,
        mission: None,
    };
    // As it is now, not as it was when its service started.
    let info = match host.registry.find(plugin) {
        Ok(info) => info,
        Err(e) => return done(refused(e)),
    };
    if !info.granted.contains(&PluginPermission::Command) {
        return done(refused("the command permission isn't granted (SETTINGS > Plugins)".into()));
    }
    if cmd.kind == Kind::WriteMission && cmd.mission.is_none() {
        return done(refused("writeMission needs the mission to write".into()));
    }
    {
        let mut waiting = lock(&host.commands);
        let n = waiting.entry(plugin.into()).or_default();
        if *n >= MAX_IN_FLIGHT {
            drop(waiting);
            return done(refused(format!("{MAX_IN_FLIGHT} commands are already waiting")));
        }
        *n += 1;
    }
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let request = Request {
        from: info.manifest.map_or_else(|| plugin.to_string(), |m| m.name),
        action: Action {
            id: format!("plugin-{}", NEXT.fetch_add(1, Ordering::Relaxed)),
            kind: cmd.kind.action(),
            when: When::Start,
            params: cmd.params,
        },
        sysid: cmd.sysid,
        ask: !info.send_without_asking,
        ask_when_armed: !info.send_without_asking_armed,
        mission: cmd.mission,
    };
    let (h, plugin, id) = (host.clone(), plugin.to_string(), cmd.id);
    host.logic.request(request, move |o, mission| {
        if let Some(n) = lock(&h.commands).get_mut(&plugin) {
            *n = n.saturating_sub(1);
        }
        done(Outcome {
            id,
            what: o.what,
            ok: o.ok,
            detail: o.detail,
            mission,
        });
    });
}
