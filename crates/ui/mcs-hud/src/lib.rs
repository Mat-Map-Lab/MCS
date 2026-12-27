//! The HUD (src/panels/hud/): the elements where the user put them ([`layout`]), their own items
//! ([`items`]), and how the tapes, the horizon and the gauge look ([`tapes`], [`style`]). The
//! attitude is carried on between messages, so the horizon turns smoothly at any rate they come in.

#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod background;
pub mod draw;
pub mod editor;
pub mod items;
pub mod layout;
pub mod link_stats;
mod pen;
pub mod plots;
pub mod readouts;
mod smooth;
pub mod style;
pub mod tapes;

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use egui::{self, CursorIcon, Id, Rect, Sense, Vec2};
use mcs_util::local_time::{self, LocalTime};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::playback::PlaybackStatus;
use mcs_vehicle::vehicle::VehicleState;

use self::draw::{Look, Scene};
use self::layout::{Element, Kind};
use self::smooth::Smooth;
use self::tapes::LimitSpeeds;
use mcs_pages::messages::Message;
use mcs_pages::motion::{self, Attitude, Fix, Motion};
use mcs_pages::params::Params;
use mcs_pages::registry::Panel;
use mcs_pages::screen::{Place, Screen};
use mcs_ui::units;

/// How long the vehicle's last message shows, and ARMED after arming.
pub const MESSAGE: Duration = Duration::from_secs(8);
const ARMED: Duration = Duration::from_secs(5);

/// A detail opens as a tab with the first of these that is open, so not over the HUD or a map.
pub const DETAILS_BESIDE: [Panel; 7] = [
    Panel::Prearm,
    Panel::Ekf,
    Panel::Vibe,
    Panel::Quick,
    Panel::Actions,
    Panel::Messages,
    Panel::Status,
];

/// Where a map has its credits, over which a HUD on it draws nothing.
pub const CREDITS: f32 = 20.0;

/// The user's own texts (logic functions'), in order: the text, its color and whether it is large.
pub type Texts = fn(&egui::Context) -> Vec<(String, egui::Color32, bool)>;

#[derive(Default)]
pub struct Hud {
    texts: Option<Texts>,
    of: Option<u8>,
    motion: Motion,
    armed: Option<Instant>,
    smooth: RefCell<Smooth>,
    limits: LimitSpeeds,
    /// Unix time in the log playing, s.
    log_time: Option<u64>,
    /// One was drawn in the last frame: what it shows is read from the vehicle.
    drawn: Cell<bool>,
}

/// What a HUD is drawn over.
#[derive(Clone, Copy, PartialEq)]
enum Behind {
    Horizon,
    /// Video: not in a browser.
    #[cfg(not(target_arch = "wasm32"))]
    Picture,
    /// Its own, for want of the scene that belongs there.
    NoScene,
    /// A view with these angles.
    View([f64; 3]),
}

impl Hud {
    pub fn new(texts: Texts) -> Self {
        Self {
            texts: Some(texts),
            ..Self::default()
        }
    }

    /// The selected vehicle's state (every one, whether or not the panel shows).
    pub fn update(&mut self, v: Option<&VehicleState>, at: Instant) {
        let sysid = v.map(|v| v.sysid);
        if sysid != self.of {
            // Of the vehicle, all but the user's own texts.
            *self = Self {
                texts: self.texts,
                of: sysid,
                ..Default::default()
            };
        }
        let Some(v) = v else { return };
        let nowhere = Fix {
            lat: 0.0,
            lon: 0.0,
            alt: 0.0,
            velocity: [0.0; 3],
        };
        let attitude = Attitude {
            angles: [v.roll, v.pitch, v.yaw].map(f64::from),
            rates: [v.roll_rate, v.pitch_rate, v.yaw_rate].map(f64::from),
        };
        self.motion.update(nowhere, attitude, at);
        self.armed = if v.armed { self.armed.or(Some(at)) } else { None };
    }

    /// Every frame, before the panels: what it needs beside the vehicle's state.
    pub fn follow(&mut self, ctx: &egui::Context, v: Option<&VehicleState>, params: &Params, hub: &Hub, playing: Option<&PlaybackStatus>) {
        self.log_time = playing.map(|p| p.start_time / 1000 + ((p.start_time % 1000) as f64 / 1000.0 + p.position.max(0.0)) as u64);
        if !self.drawn.replace(false) {
            return;
        }
        let bands = tapes::BANDS.get();
        let view = params.view();
        tapes::read_limits(&bands, v, params, &view);
        self.limits = tapes::limit_speeds(&bands, &view, false);
        items::watch(ctx, hub, params);
    }

    /// The panel; the detail clicked on it, if one was.
    pub fn ui(&self, ui: &mut egui::Ui, at: &Place, v: Option<&VehicleState>, message: Option<&Message>) -> Option<Panel> {
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        self.at(ui, at, rect);
        self.show(ui, rect, &at.copy, v, message, Behind::Horizon)
    }

    /// The panel's place: the editor's preview is as large as the first one on FLIGHT.
    pub fn at(&self, ui: &egui::Ui, at: &Place, rect: Rect) {
        if at.copy.is_empty() && at.screen == Screen::Flight {
            ui.ctx().data_mut(|d| d.insert_temp(main_size(), rect.size()));
        }
    }

    /// Over a picture (`there`: while there is one), which doesn't turn with it.
    #[cfg(not(target_arch = "wasm32"))]
    fn over_picture(&self, ui: &egui::Ui, rect: Rect, copy: &str, v: Option<&VehicleState>, message: Option<&Message>, there: bool) -> Option<Panel> {
        self.show(ui, rect, copy, v, message, if there { Behind::Picture } else { Behind::Horizon })
    }

    /// Over the 3D view out of the vehicle, turned as that is. Without `v` it has its attitude only.
    pub fn over(&self, ui: &egui::Ui, rect: Rect, v: Option<&VehicleState>, message: Option<&Message>, angles: [f64; 3]) -> Option<Panel> {
        self.show(ui, rect, "", v, message, Behind::View(angles))
    }

    /// Over Synthetic Vision, turned as that is; without `angles` there is none.
    pub fn over_scene(
        &self,
        ui: &egui::Ui,
        rect: Rect,
        copy: &str,
        v: Option<&VehicleState>,
        message: Option<&Message>,
        angles: Option<[f64; 3]>,
    ) -> Option<Panel> {
        self.show(ui, rect, copy, v, message, angles.map_or(Behind::NoScene, Behind::View))
    }

    fn show(&self, ui: &egui::Ui, rect: Rect, copy: &str, v: Option<&VehicleState>, message: Option<&Message>, behind: Behind) -> Option<Panel> {
        self.want();
        let ctx = ui.ctx();
        let look = Look::of(copy);
        let (scene, moving) = self.scene(ctx, v, message, behind, &look);
        let u = layout::unit(rect.size());
        let drawn = draw::draw(&ui.painter_at(rect), rect, u, &look, &scene);
        if moving {
            ctx.request_repaint();
        }
        // The clock, and what goes away after a while.
        ctx.request_repaint_after(Duration::from_secs(1));
        let mut clicked = None;
        for (i, r) in drawn {
            let Some(p) = look.widgets.get(i).and_then(|w| detail(&w.kind)) else {
                continue;
            };
            let r = ui.interact(r.intersect(rect), ui.scope_id().with(("hud", i)), Sense::click());
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                clicked = Some(p);
            }
        }
        clicked
    }

    /// It is drawn in this frame.
    fn want(&self) {
        self.drawn.set(true);
    }

    /// The size of the HUD on FLIGHT when it was last drawn.
    fn main_size(ctx: &egui::Context) -> Option<Vec2> {
        ctx.data(|d| d.get_temp(main_size()))
    }

    /// What it shows now, and whether that is still moving.
    fn scene<'a>(&self, ctx: &egui::Context, v: Option<&'a VehicleState>, message: Option<&'a Message>, behind: Behind, look: &Look) -> (Scene<'a>, bool) {
        let now = Instant::now();
        let smooth = motion::hud_smoothing();
        let (angles, attitude_only) = match behind {
            Behind::View(angles) => (angles, v.is_none()),
            _ => (self.motion.shown_smooth(now, smooth).map_or([0.0; 3], |p| p.angles), false),
        };
        let angles = angles.map(|a| a as f32);
        let mut heading = v.map_or(if attitude_only { angles[2].rem_euclid(360.0) } else { 0.0 }, |v| v.heading);
        let mut path = v.and_then(|v| v.flight_path);
        let mut moving = smooth && !matches!(behind, Behind::View(_)) && self.motion.changing(now);
        if smooth && v.is_some() {
            let rate = motion::playback_rate();
            let mut s = self.smooth.borrow_mut();
            (heading, path) = s.update(heading, path, now, rate.unwrap_or(1.0) as f32, rate.is_some());
            moving |= s.moving;
        }
        let own = matches!(behind, Behind::Horizon | Behind::NoScene);
        let scene = Scene {
            v,
            angles,
            heading,
            path,
            message: message.map(|m| (m.text.as_str(), m.severity)),
            just_armed: self.armed.is_some_and(|at| now.saturating_duration_since(at) < ARMED),
            clock: clock(&self.log_time.map_or_else(local_time::now, local_time::from_unix_local)),
            units: units::of(ctx),
            logic: if attitude_only {
                Vec::new()
            } else {
                self.texts.map_or_else(Vec::new, |t| t(ctx))
            },
            limits: self.limits,
            picture: look.horizon.image.as_ref().filter(|_| own).and_then(|p| p.texture(ctx)),
            over: !own,
            attitude_only,
            position_needed: behind == Behind::NoScene,
            corner: if matches!(behind, Behind::View(_) | Behind::NoScene) { CREDITS } else { 0.0 },
            editing: false,
            sample: false,
        };
        (scene, moving)
    }
}

fn clock(t: &LocalTime) -> String {
    format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second)
}

/// What clicking an element opens.
fn detail(k: &Kind) -> Option<Panel> {
    match k {
        Kind::Own(Element::Prearm) => Some(Panel::Prearm),
        Kind::Own(Element::Ekf) => Some(Panel::Ekf),
        Kind::Own(Element::Vibe) => Some(Panel::Vibe),
        _ => None,
    }
}

fn main_size() -> Id {
    Id::unique("hud main size")
}

fn opened() -> Id {
    Id::unique("hud detail")
}

/// Have a detail opened beside the panel being drawn (a HUD over a map can't do it itself).
pub fn open(ctx: &egui::Context, p: Panel) {
    ctx.data_mut(|d| d.insert_temp(opened(), Some(p)));
}

pub fn take_open(ctx: &egui::Context) -> Option<Panel> {
    ctx.data_mut(|d| d.remove_temp::<Option<Panel>>(opened())).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_texts_stay_when_a_vehicle_comes() {
        fn texts(_: &egui::Context) -> Vec<(String, egui::Color32, bool)> {
            vec![("LOW FUEL".into(), egui::Color32::RED, true)]
        }
        let mut hud = Hud::new(texts);
        for sysid in [1, 2] {
            let v = VehicleState::new(sysid, 1);
            hud.update(Some(&v), Instant::now());
            assert!(hud.of == Some(sysid) && hud.texts.is_some());
        }
        hud.update(None, Instant::now());
        assert!(hud.texts.is_some());
    }
}
