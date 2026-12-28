//! The SETTINGS screen: this program on this PC, never the vehicle's setup (src/shell/SystemView.tsx).

mod adsb;
mod bodies;
mod general;
pub mod link;
mod logs;
mod map_data;
mod online;
mod param_docs;
mod profiles;
mod spoken;
mod theme_page;
mod tile_servers;

use eframe::egui::Ui;
use mcs_ui::msg;

use crate::actions::editor::Editor;
use crate::dock::Dock;
use crate::platform::{DESKTOP, Edition, edition};
use crate::services::Page;
use crate::services::Services;
use crate::settings::Key;
use crate::setup_screen::{self, Group, Lends, SetupScreen, page};
use bodies::Confirmations;

/// What SETTINGS' pages get beside what every page has ([`setup_screen::Cx`]).
pub struct Lent;

impl Lends for Lent {
    type Services = Services;
    type Dock = Dock;
}

pub type Cx<'a> = setup_screen::Cx<'a, Lent>;

const PAGE: Key<String> = Key::new("system.page", || "settings".into());

/// The pages, in the app's order (SystemView.tsx). A page is added here once it does something.
fn groups() -> Vec<Group<Lent>> {
    let general = if DESKTOP {
        msg!("Units, mission planning, connection, spoken alerts, telemetry logs, map and terrain data, theme")
    } else {
        msg!("Units, mission planning, 3D terrain, theme")
    };
    vec![
        Group {
            label: msg!("Controls"),
            pages: vec![
                page(
                    "controls",
                    msg!("Buttons & Switches"),
                    msg!("Your own buttons and switches: modes, commands, reboot…"),
                    Page::Controls,
                ),
                page("logic", msg!("Logic Functions"), msg!("When … then …: HUD text, speech, sounds, commands"), Page::Logic).find("automation rules conditions"),
                page(
                    "actions",
                    msg!("Actions tab"),
                    msg!("The tab's button grid (lockable); how its buttons confirm"),
                    Editor::default(),
                )
                .find("layout tiles presets"),
                page(
                    "confirm",
                    msg!("Confirmations"),
                    msg!("How every risky button asks: click twice, hold, window…"),
                    Confirmations,
                ),
            ],
        },
        Group {
            label: msg!("Display"),
            pages: vec![
                page(
                    "hud",
                    msg!("AHRS / HUD"),
                    msg!("Move, resize, show or hide the HUD's elements"),
                    crate::hud::editor::Editor::new(crate::services::logic::hud_texts),
                )
                .find("layout horizon tapes airspeed altitude user items"),
                page(
                    "adsb",
                    msg!("ADS-B traffic"),
                    msg!("Aircraft on the Flight Map: on / off, icons, range, altitude, types"),
                    adsb::page as fn(&mut Ui, &mut Cx<'_>),
                )
                .find("aircraft receiver transponder squawk airplane"),
            ],
        },
        Group {
            label: msg!("Connections"),
            pages: vec![
                page(
                    "relay",
                    msg!("GCS Relay"),
                    msg!("Share the vehicle link with other ground stations, with or without control"),
                    Page::Relay,
                )
                .find("forward udp tcp serial"),
                page(
                    "rtk",
                    msg!("RTK / GPS Inject"),
                    msg!("Corrections for the vehicle's RTK GPS: a base GPS (survey-in), an NTRIP caster, TCP or UDP"),
                    Page::Rtk,
                )
                .find("rtcm ntrip base station survey in gps inject dgps caster mountpoint u-blox f9p m8p"),
                page(
                    "video",
                    msg!("Video streams"),
                    msg!("Cameras, web and UDP streams and capture devices for the Video panel and the HUD"),
                    crate::video::Page::default(),
                )
                .find("rtsp camera webcam hdmi capture hls mjpeg udp rtp gstreamer fpv gimbal"),
                page(
                    "net",
                    msg!("Online services"),
                    msg!("What MCS may reach outside this PC: Online, Mirrors only or Offline, and each service"),
                    online::Online::default(),
                )
                .find("network offline proxy mirror policy google bing tiles downloads metered"),
            ],
        },
        Group {
            label: msg!("Program"),
            pages: vec![
                page("settings", msg!("General"), general, general::General::default()).find(
                    "settings colors position format coordinates utm mgrs caution distance clearance gcs id data folder terrain radius memory spoken alerts voice speech \
                 sleep reconnect telemetry logs tlog record recording frame rate fps vsync refresh limit",
                ),
                page(
                    "profiles",
                    msg!("Profiles"),
                    msg!("Save the whole setup or parts of it, load one, MCS defaults"),
                    profiles::Profiles::default(),
                )
                .find("export import backup preset share another computer reset"),
                page(
                    "plugins",
                    msg!("Plugins"),
                    msg!("Programs that add to MCS: add their folder, set them up, run them"),
                    Page::Plugins,
                )
                .find("extensions python"),
                page(
                    "mcp",
                    msg!("AI assistants"),
                    msg!("Let an AI assistant on this PC plan with you: mission files, or the mission open here (MCP)"),
                    Page::Mcp,
                )
                .find("mcp model context protocol claude chatgpt llm agent"),
            ],
        },
    ]
}

/// Whether that MCS has the page: the others need the PC, or a vehicle.
fn is_in(id: &str, e: Edition) -> bool {
    match e {
        Edition::Desktop => true,
        Edition::Planner => ["settings", "confirm"].contains(&id),
        Edition::Demo => ["settings", "confirm", "actions", "hud", "adsb", "profiles"].contains(&id),
        Edition::Remote => ["settings", "confirm", "actions", "hud"].contains(&id),
    }
}

pub fn screen() -> SetupScreen<Lent> {
    let mut groups = groups();
    groups.iter_mut().for_each(|g| g.pages.retain(|p| is_in(p.id, edition())));
    let subject = if DESKTOP {
        msg!("This program on this PC, not the vehicle")
    } else {
        msg!("Kept in this browser")
    };
    SetupScreen::new(msg!("Settings"), subject, |t| t.mcs_accent, PAGE, groups)
}

impl crate::setup_screen::Body<Lent> for crate::video::Page {
    fn ui(&mut self, ui: &mut Ui, _: &mut Cx<'_>) {
        self.ui(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Those of the earlier web demo that worked there.
    #[test]
    fn the_demo_has_the_pages_that_work_in_a_browser() {
        let groups = groups();
        let shown = |e| groups.iter().flat_map(|g| &g.pages).map(|p| p.id).filter(|id| is_in(id, e)).collect::<Vec<_>>();
        assert_eq!(shown(Edition::Demo), ["actions", "confirm", "hud", "adsb", "settings", "profiles"]);
        assert_eq!(shown(Edition::Planner), ["confirm", "settings"]);
        assert_eq!(shown(Edition::Remote), ["actions", "confirm", "hud", "settings"]);
    }
}
