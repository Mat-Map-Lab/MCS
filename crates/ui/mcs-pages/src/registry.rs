//! Every panel there is (src/panels/registry.ts), in one table.
//!
//! To add a panel: one line in `panels!` below, and its drawing in `App::panels` (lib.rs; the
//! compiler asks for it). Its place in the "Add panel here" menu, its tab title, whether it can be
//! open more than once and who takes the room of a growing window all come from the line.
//!
//! - The id (first) is saved in layouts: never rename it.
//! - The group is the screen it belongs to: its column in the menu. It can be opened on any screen.
//! - The title is what `--panel` finds and profiles name it by; `msg!` has it once more, to be read
//!   in the user's language.
//! - `Many`: any number, each with settings of its own: read and saved with
//!   `settings::Key::at(&at.copy)`, and what it keeps while open in `copies::Copies`.
//!   `One`: only for what there is one of (the simulator, the joystick), whose settings are that
//!   thing's: one per screen, "add" moves it. `Soon`: not made yet, so not in the menu.
//! - `Rest`; `First` for what is better larger (maps, graphs), `Last` for what keeps its size (HUD).

use egui::Color32;
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use serde::{Deserialize, Serialize};

use mcs_platform::{Edition, edition};
use mcs_ui::theme::Theme;

macro_rules! panels {
    ($($id:ident, $title:literal, $shown:expr, $group:ident, $copies:ident, $room:ident;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum Panel { $($id,)* }

        const TABLE: &[Entry] = &[$(Panel::$id.entry(),)*];

        impl Panel {
            const fn entry(self) -> Entry {
                match self {
                    $(Self::$id => Entry { panel: self, title: $title, shown: $shown, group: Group::$group, copies: Copies::$copies, room: Room::$room },)*
                }
            }
        }
    };
}

panels! {
    // id, title, title as shown, group, copies, room
    Hud, "HUD", msg!("panel name: head-up display" => "HUD"), Flight, Many, Last;
    Map, "Flight Map", msg!("Flight Map"), Flight, Many, First;
    Quick, "Quick", msg!("panel name: big readouts" => "Quick"), Flight, Many, Rest;
    Actions, "Actions", msg!("panel name" => "Actions"), Flight, Many, Rest;
    Messages, "Messages", msg!("panel name" => "Messages"), Flight, Many, Rest;
    Status, "Status", msg!("panel name: every telemetry value" => "Status"), Flight, Many, Rest;
    DataGraph, "Data Graph", msg!("Data Graph"), Flight, Many, Rest;
    LinkStats, "Link Stats", msg!("Link Stats"), Flight, Many, Rest;
    Video, "Video", msg!("panel name" => "Video"), Flight, Many, Rest;
    Imu, "Gyro / Accel", msg!("Gyro / Accel"), Flight, Many, Rest;
    Prearm, "Pre-arm checks", msg!("Pre-arm checks"), Flight, Many, Rest;
    Ekf, "EKF status", msg!("EKF status"), Flight, Many, Rest;
    Vibe, "Vibration (m/s²)", msg!("Vibration (m/s²)"), Flight, Many, Rest;
    PlanMap, "Mission Map", msg!("Mission Map"), Mission, Many, First;
    Waypoints, "Mission", msg!("panel name: the waypoint table" => "Mission"), Mission, Many, Rest;
    MissionGraph, "Mission Graph", msg!("Mission Graph"), Mission, Many, First;
    Elements, "Elements", msg!("Elements"), Mission, Many, Rest;
    UndoHistory, "Undo History", msg!("Undo History"), Mission, Many, Rest;
    Plugin, "Plugin", msg!("panel name" => "Plugin"), Mission, Many, Rest;
    LogMap, "Log Map", msg!("Log Map"), Review, Many, First;
    LogGraph, "Log Graph", msg!("Log Graph"), Review, Many, First;
    LogParams, "Log Parameters", msg!("Log Parameters"), Review, Many, Rest;
    LogMessages, "Log Messages", msg!("Log Messages"), Review, Many, Rest;
    LogPlayback, "Log Playback", msg!("Log Playback"), Review, Many, Rest;
    Parameters, "Parameters", msg!("Parameters"), Vehicle, Many, Rest;
    ParamGroups, "Param Groups", msg!("Param Groups"), Vehicle, Many, Rest;
    PidTuning, "PID Tuning", msg!("PID Tuning"), Vehicle, Many, Rest;
    PidGraph, "PID Graph", msg!("PID Graph"), Vehicle, Many, Rest;
    LogicControls, "Logic Controls", msg!("Logic Controls"), Settings, Many, Rest;
    Joystick, "Joystick", msg!("Joystick"), Settings, One, Rest;
    SimSetup, "Simulator", msg!("panel name" => "Simulator"), Simulate, One, Rest;
    SimLog, "Simulator Log", msg!("Simulator Log"), Simulate, Many, Rest;
    Inspector, "MAVLink Inspector", msg!("MAVLink Inspector"), Debug, Many, Rest;
    SystemLog, "System Log", msg!("System Log"), Debug, Many, Rest;
}

struct Entry {
    panel: Panel,
    title: &'static str,
    shown: Msg,
    group: Group,
    copies: Copies,
    room: Room,
}

impl Entry {
    fn is_made(&self) -> bool {
        self.copies != Copies::Soon && self.panel.is_in(edition())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Copies {
    One,
    Many,
    Soon,
}

/// Who takes the room when the window grows, and gives it when it shrinks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Room {
    Last,
    Rest,
    First,
}

/// The columns of the "Add panel here" menu, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Flight,
    Mission,
    Review,
    Vehicle,
    Settings,
    Simulate,
    Debug,
}

impl Group {
    const ALL: [Self; 7] = [
        Self::Flight,
        Self::Mission,
        Self::Review,
        Self::Vehicle,
        Self::Settings,
        Self::Simulate,
        Self::Debug,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Flight => tr!("screen name: column of the add-panel menu" => "Flight"),
            Self::Mission => tr!("screen name: column of the add-panel menu" => "Mission"),
            Self::Review => tr!("Review"),
            Self::Vehicle => tr!("Vehicle"),
            Self::Settings => tr!("Settings"),
            Self::Simulate => tr!("screen name: column of the add-panel menu" => "Simulate"),
            Self::Debug => tr!("screen name: column of the add-panel menu" => "Debug"),
        }
    }

    pub fn color(self, t: &Theme) -> Color32 {
        let c = match self {
            Self::Flight => Color32::from_rgb(0x8c, 0xc6, 0x3f),
            Self::Mission => Color32::from_rgb(0xff, 0xe1, 0x4d),
            Self::Review => t.accent,
            Self::Vehicle => Color32::from_rgb(0x7f, 0xd0, 0xff),
            Self::Settings => t.mcs_accent,
            Self::Simulate => t.warn,
            Self::Debug => t.text_muted,
        };
        // Readable on a light theme too.
        if t.light { c.lerp_to_gamma(Color32::BLACK, 0.45) } else { c }
    }

    /// Drawn below this one's column, to keep the columns about as long as each other.
    fn under(self) -> Option<Self> {
        match self {
            Self::Review => Some(Self::Mission),
            Self::Settings => Some(Self::Vehicle),
            Self::Debug => Some(Self::Simulate),
            _ => None,
        }
    }

    pub fn panels(self) -> impl Iterator<Item = Panel> {
        TABLE.iter().filter(move |e| e.group == self && e.is_made()).map(|e| e.panel)
    }

    /// The menu's columns: the groups that have panels.
    pub fn columns() -> Vec<Vec<Self>> {
        let shown: Vec<Self> = Self::ALL.into_iter().filter(|g| g.panels().next().is_some()).collect();
        let below = |g: &Self| g.under().filter(|u| shown.contains(u));
        let top = shown.iter().filter(|g| below(g).is_none());
        top.map(|t| std::iter::once(*t).chain(shown.iter().copied().filter(|g| below(g) == Some(*t))).collect())
            .collect()
    }
}

impl Panel {
    /// By its title, without regard to case and spaces (`--panel systemlog`).
    pub fn named(name: &str) -> Option<Self> {
        let plain = |s: &str| s.replace(' ', "").to_lowercase();
        TABLE.iter().find(|e| e.is_made() && plain(e.title) == plain(name)).map(|e| e.panel)
    }

    /// In English in any language: to find it by. On screen: `shown`.
    pub fn title(self) -> &'static str {
        self.entry().title
    }

    /// The title in the user's language.
    pub fn shown(self) -> &'static str {
        self.entry().shown.tr()
    }

    /// Whether that MCS has it: not what needs a real vehicle's link, or this PC's devices and files.
    pub fn is_in(self, e: Edition) -> bool {
        match e {
            Edition::Desktop => true,
            Edition::Planner => matches!(self, Self::PlanMap | Self::Waypoints | Self::MissionGraph | Self::Elements | Self::UndoHistory),
            Edition::Demo => !matches!(
                self,
                Self::Video
                    | Self::LinkStats
                    | Self::LogMap
                    | Self::LogGraph
                    | Self::LogParams
                    | Self::LogMessages
                    | Self::LogPlayback
                    | Self::LogicControls
                    | Self::Joystick
                    | Self::Plugin
                    | Self::Inspector
            ),
            Edition::Remote => matches!(
                self,
                Self::Map
                    | Self::Hud
                    | Self::Quick
                    | Self::Status
                    | Self::Messages
                    | Self::Actions
                    | Self::DataGraph
                    | Self::Imu
                    | Self::Prearm
                    | Self::Ekf
                    | Self::Vibe
                    | Self::SystemLog
                    | Self::PlanMap
                    | Self::Waypoints
                    | Self::MissionGraph
                    | Self::Elements
                    | Self::UndoHistory
            ),
        }
    }

    pub fn is_multi(self) -> bool {
        self.entry().copies == Copies::Many
    }

    pub fn room(self) -> Room {
        self.entry().room
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_panel_is_in_the_menu_once() {
        let menu: Vec<Panel> = Group::columns().into_iter().flatten().flat_map(Group::panels).collect();
        assert_eq!(menu.len(), TABLE.iter().filter(|e| e.is_made()).count());
        assert!(
            TABLE
                .iter()
                .all(|e| e.shown.tr() == e.title && e.panel.entry().title == e.title && menu.contains(&e.panel) == e.is_made())
        );
    }
}
