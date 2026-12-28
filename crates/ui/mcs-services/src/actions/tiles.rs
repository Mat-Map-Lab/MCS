//! The tiles of the Actions tab (src/panels/actions/actionTiles.tsx). Each fills its cells. Text
//! is as large as fits its place, to be read in sunlight.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::HashMap;
use std::sync::Arc;

use egui::{self, Align2, Button, Color32, FontId, Layout, Rect, RichText, Stroke, StrokeKind, TextStyle, Ui, UiBuilder, pos2, vec2};
use mcs_logic::model::LogicControl;
use mcs_mission::{MissionItem, mission_commands as catalog};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::modes::{self, Firmware, ModeInfo};
use mcs_vehicle::vehicle::{VehicleClass, VehicleState};

use super::grid::{Grid, GridTile, Info, Kind};
use super::{Commands, current_row, first_item};
use crate::joystick::Handle;
use crate::logic;
use crate::logic::common::{AUX_FUNCTION, COMMON, Common};
use mcs_pages::params::{Params, is_integer};
use mcs_ui::button_color::{self, Look, REBOOT_COLOR};
use mcs_ui::confirm::{DISARMED_ONLY, Risky};
use mcs_ui::confirm_styles;
use mcs_ui::draw;
use mcs_ui::theme::{self, Theme};
use mcs_ui::units::{self, Quantity, trimmed};

pub struct TileDef {
    pub kind: Kind,
    pub label: Msg,
    pub hint: Msg,
    pub group: Msg,
    /// Its usual size.
    pub w: usize,
    pub h: usize,
    /// Its button can be given a color: not Arm and the safety switch, whose color is the
    /// vehicle's state.
    pub color: bool,
}

const fn def(kind: Kind, label: Msg, hint: Msg, group: Msg, w: usize, color: bool) -> TileDef {
    TileDef {
        kind,
        label,
        hint,
        group,
        w,
        h: 1,
        color,
    }
}

const ARMING: Msg = msg!("Actions tab button group" => "Arming");
const MODES: Msg = msg!("Actions tab button group" => "Flight mode");
const MISSION: Msg = msg!("Actions tab button group" => "Mission");
const CHANGE: Msg = msg!("Actions tab button group" => "Speed, altitude & loiter");

/// In the button bank's order.
pub const TILE_DEFS: [TileDef; 19] = [
    def(
        Kind::Heading,
        msg!("a section heading on the Actions tab" => "Heading"),
        msg!("A section heading (its text, optionally the current mode / mission item)"),
        msg!("Actions tab button group" => "Layout"),
        4,
        false,
    ),
    def(Kind::Arm, msg!("Arm / Disarm"), msg!("Arm, or Disarm when armed"), ARMING, 1, false),
    def(
        Kind::Force,
        msg!("checkbox: force arm / disarm" => "Force"),
        msg!("Bypass pre-arm checks / disarm in flight (used by Arm / Disarm)"),
        ARMING,
        1,
        false,
    ),
    def(Kind::ArmedState, msg!("Armed indicator"), msg!("ARMED / DISARMED"), ARMING, 1, false),
    def(Kind::Safety, msg!("Safety switch"), msg!("Servos Safed / Servos Active"), ARMING, 1, false),
    def(
        Kind::Reboot,
        msg!("Reboot Vehicle"),
        msg!("Restart the autopilot (it refuses while armed)"),
        ARMING,
        1,
        true,
    ),
    def(
        Kind::DoAction,
        msg!("Do Action"),
        msg!("Pick a ready-made command (calibrate, start the mission, reset a battery…) and send it"),
        ARMING,
        4,
        true,
    ),
    def(
        Kind::Mode,
        msg!("Mode button"),
        msg!("One flight mode (a quick mode of the vehicle's type, or a fixed mode)"),
        MODES,
        1,
        true,
    ),
    def(
        Kind::ModeSelect,
        msg!("Mode list + Set Mode"),
        msg!("Every mode of the vehicle"),
        MODES,
        2,
        true,
    ),
    def(Kind::CurrentMode, msg!("Current mode"), msg!("Shows the flight mode"), MODES, 2, false),
    def(
        Kind::WpPick,
        msg!("Mission item + Execute"),
        msg!("Pick a mission item and make it the current one"),
        MISSION,
        2,
        true,
    ),
    def(
        Kind::WpPrev,
        msg!("Execute Previous WP"),
        msg!("Back to the previous mission item"),
        MISSION,
        2,
        true,
    ),
    def(
        Kind::WpNext,
        msg!("Execute Next WP"),
        msg!("Skip ahead to the next mission item"),
        MISSION,
        2,
        true,
    ),
    def(
        Kind::RestartMission,
        msg!("Restart Mission"),
        msg!("Back to mission item 1 (asks first)"),
        MISSION,
        1,
        true,
    ),
    def(Kind::Speed, msg!("Change Speed"), msg!("Target airspeed / ground speed"), CHANGE, 4, true),
    def(
        Kind::Altitude,
        msg!("Change Altitude"),
        msg!("Target altitude, with its frame"),
        CHANGE,
        4,
        true,
    ),
    def(Kind::Loiter, msg!("Loiter Radius"), msg!("WP_LOITER_RAD / LOIT_RADIUS"), CHANGE, 4, true),
    def(
        Kind::Joystick,
        msg!("Joystick On / Off"),
        msg!("Turn joystick / gamepad control on or off (set up in the Joystick panel)"),
        msg!("Actions tab button group" => "Joystick"),
        1,
        false,
    ),
    def(
        Kind::Control,
        msg!("Your button / switch"),
        msg!("A button or switch made on SETTINGS > Buttons & Switches"),
        msg!("Actions tab button group" => "Your buttons & switches"),
        1,
        false,
    ),
];

/// Whether this MCS has it. A page of a PC's MCS: not what runs on the PC.
pub fn is_here(kind: Kind) -> bool {
    mcs_platform::edition() != mcs_platform::Edition::Remote || !matches!(kind, Kind::Joystick | Kind::Control)
}

pub fn def_of(kind: Kind) -> &'static TileDef {
    TILE_DEFS.iter().find(|d| d.kind == kind).unwrap_or(&TILE_DEFS[0])
}

/// Its button's color until the user picks one; None: an ordinary button's.
pub fn default_color(kind: Kind) -> Option<&'static str> {
    (kind == Kind::Reboot).then_some(REBOOT_COLOR)
}

/// A tile's name in the editor.
pub fn tile_name(t: &GridTile, controls: &[LogicControl]) -> String {
    match t.kind {
        Kind::Heading => tr!("Heading: {heading}", heading = heading_text(t)),
        Kind::Mode => match t.quick() {
            Some(n) => tr!("Quick mode {n}", n = n + 1),
            None => t.mode.clone().unwrap_or_default(),
        },
        Kind::Control => match control_of(t, controls) {
            Some(c) if !c.name.is_empty() => c.name.clone(),
            _ => tr!("Deleted button").into(),
        },
        kind => def_of(kind).label.tr().into(),
    }
}

/// A heading's text: the built-in ones are kept in English.
fn heading_text(t: &GridTile) -> &str {
    match t.text.as_deref() {
        None | Some("Heading") => tr!("a section heading on the Actions tab" => "Heading"),
        Some("Arming") => ARMING.tr(),
        Some("Mission") => MISSION.tr(),
        Some("Flight mode") => MODES.tr(),
        Some("Speed, altitude & loiter radius") => tr!("Speed, altitude & loiter radius"),
        Some(own) => own,
    }
}

/// The user's button or switch in a tile, unless it was deleted.
pub fn control_of<'a>(t: &GridTile, controls: &'a [LogicControl]) -> Option<&'a LogicControl> {
    controls.iter().find(|c| Some(&c.id) == t.control.as_ref())
}

pub const QUICK_SLOTS: usize = 7;

pub fn quick_modes(fw: Firmware) -> &'static [&'static str] {
    match fw {
        Firmware::ArduPlane => &["Auto", "Loiter", "RTL", "FBWA", "Manual", "QLoiter", "QLand"],
        Firmware::ArduCopter => &["Auto", "Loiter", "RTL", "AltHold", "Stabilize", "Land", "Brake"],
        Firmware::ArduRover => &["Auto", "Hold", "RTL", "Manual", "Loiter"],
        Firmware::ArduSub => &["Manual", "Stabilize", "AltHold", "Surface"],
        Firmware::Px4 => &["Auto", "Loiter", "RTL", "Position Control", "Auto: Landing"],
        Firmware::Unknown => &[],
    }
}

/// The mode a mode button stands for on this firmware, if it has it.
fn mode_of(t: &GridTile, fw: Firmware) -> Option<&'static ModeInfo> {
    let name = match t.quick() {
        Some(n) => quick_modes(fw).get(n).copied()?,
        None => t.mode.as_deref()?,
    };
    modes::modes(fw).iter().find(|m| m.name.eq_ignore_ascii_case(name))
}

const Z: f32 = 0.0;
/// MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN; its first parameter 1: restart the autopilot.
const REBOOT: u16 = 246;

/// What Do Action offers: the ready-made commands of buttons and logic functions, but the
/// auxiliary function, which needs a number of its own.
fn do_actions() -> impl Iterator<Item = &'static Common> {
    COMMON.iter().filter(|c| c.command != AUX_FUNCTION)
}

/// Short names for compact lists (src/mission/abbrev.ts), else the catalog's in title case.
fn short_name(command: u16) -> String {
    let short = match command {
        16 => "WP",
        82 => "Spline WP",
        17 => "Loit. Unlim.",
        18 => "Loit. Turns",
        19 => "Loit. Time",
        31 => "Loit. to Alt.",
        20 => "RTL",
        21 => "LAND",
        22 => "TKOFF",
        84 => "VTOL TKOFF",
        85 => "VTOL LAND",
        30 => "Cont. & Chg. Alt.",
        93 => "Delay",
        112 => "Cond. Delay",
        114 => "Cond. Dist.",
        115 => "Cond. Yaw",
        177 => "Do Jump",
        178 => "Chg. Speed",
        179 => "Set Home",
        189 => "Land Start",
        181 => "Set Relay",
        182 => "Rpt. Relay",
        183 => "Set Servo",
        184 => "Rpt. Servo",
        206 => "Cam Trig. Dist.",
        195 => "ROI",
        197 => "ROI None",
        207 => "Fence En.",
        208 => "Parachute",
        211 => "Gripper",
        210 => "Inverted",
        212 => "Autotune",
        3000 => "VTOL Trans.",
        _ => "",
    };
    if !short.is_empty() {
        return short.into();
    }
    let name = catalog::command(command).map_or_else(|| format!("CMD {command}"), |c| c.name.to_string());
    let words = name.split('_').map(|w| {
        let mut c = w.chars();
        c.next()
            .map_or_else(String::new, |f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect())
    });
    words.collect::<Vec<String>>().join(" ")
}

pub const FRAMES: [(u8, Msg, Msg); 3] = [
    (3, msg!("altitude frame" => "Relative"), msg!("Above the home position")),
    (0, msg!("altitude frame: mean sea level" => "MSL"), msg!("Above mean sea level")),
    (
        10,
        msg!("altitude frame: above the ground" => "Terrain"),
        msg!("Above the ground below (needs terrain data on the vehicle)"),
    ),
];

/// A normal button's height: rows never grow past it.
pub const ROW: f32 = 30.0;
pub const GAP: f32 = 4.0;
const FONT: f32 = 13.0;
const LEAST_FONT: f32 = 8.0;
/// The most of its tile that a button beside a list or a field takes to have larger text.
const END_SHARE: f32 = 0.4;
/// The most of what is left that a field's list, its label and its unit take, in that order.
const LIST_SHARE: f32 = 0.35;
const LABEL_SHARE: f32 = 0.4;
const UNIT_SHARE: f32 = 0.2;
/// What a field has room for, whatever is typed: its text keeps one size.
const WIDEST_NUMBER: &str = "-00000.0";

/// The height of a row and of its text: smaller only where not every row has room.
fn row_and_font(height: f32, rows: usize) -> (f32, f32) {
    let room = (height - GAP * (rows.max(1) - 1) as f32) / rows.max(1) as f32;
    let row = ((room * 2.0).floor() / 2.0).clamp(1.0, ROW);
    (row, ((FONT * row / ROW * 2.0).round() / 2.0).max(LEAST_FONT))
}

/// Where a tile is in `area`.
pub fn place(area: Rect, grid: &Grid, row: f32, at: super::grid::Cells) -> Rect {
    let column = column(area, grid);
    let span = |n: usize, one: f32| n as f32 * one + (n as f32 - 1.0) * GAP;
    let min = area.min + vec2(at.x as f32 * (column + GAP), at.y as f32 * (row + GAP));
    Rect::from_min_size(min, vec2(span(at.w, column), span(at.h, row)))
}

pub fn column(area: Rect, grid: &Grid) -> f32 {
    ((area.width() - GAP * (grid.cols as f32 - 1.0)) / grid.cols as f32).max(1.0)
}

/// What the tiles are about, and where their commands go.
pub struct View<'a> {
    pub v: &'a VehicleState,
    /// The mission on it, as last read.
    pub items: &'a [MissionItem],
    pub commands: &'a Commands,
    pub params: Option<&'a Params>,
    pub joystick: Option<&'a Handle>,
    /// The link it is on.
    pub link: u64,
    /// Not live: a picture of the tab, which sends nothing.
    pub live: bool,
}

impl View<'_> {
    /// `what`: in English, for Messages.
    fn run(&self, what: impl Into<String>, send: impl FnOnce(&Hub) -> Result<(), String> + Send + 'static) {
        if self.live {
            self.commands.run(what, send);
        }
    }

    /// For what waits for the vehicle's answer.
    fn run_async<F>(&self, what: impl Into<String>, send: impl FnOnce(Arc<Hub>) -> F + Send + 'static)
    where
        F: Future<Output = Result<(), String>> + 'static,
    {
        if self.live {
            self.commands.run_async(what, send);
        }
    }

    /// For a button that asks: "only while disarmed" is looked at again just before it is sent.
    fn run_asked(&self, key: &str, what: impl Into<String>, send: impl FnOnce(&Hub) -> Result<(), String> + Send + 'static) {
        let (sysid, anyway) = (self.v.sysid, confirm_styles::of(key).allow_armed);
        self.run(what, move |hub| {
            if !anyway && hub.is_armed(sysid) {
                return Err(DISARMED_ONLY.into());
            }
            send(hub)
        });
    }

    /// Restart the autopilot as the VEHICLE pages do: refused while Copter's ESC calibration is set,
    /// because that start could run the motors at full throttle.
    fn reboot_asked(&self, key: &str, what: &str) {
        let Some(params) = self.params.cloned() else { return };
        let (sysid, anyway) = (self.v.sysid, confirm_styles::of(key).allow_armed);
        self.run_async(what, move |hub| async move {
            if !anyway && hub.is_armed(sysid) {
                return Err(DISARMED_ONLY.into());
            }
            params.reboot_async(sysid).await.map(|_| ())
        });
    }

    fn current(&self) -> Option<usize> {
        current_row(self.v, self.items.len())
    }

    fn item(&self, i: usize) -> String {
        match self.items.get(i) {
            Some(item) => format!("{} - {}", i + 1, short_name(item.command)),
            None => (i + 1).to_string(),
        }
    }

    fn current_item(&self) -> String {
        match self.current() {
            Some(i) => self.item(i),
            None if self.items.is_empty() => tr!("no mission read").into(),
            None => "–".into(),
        }
    }

    /// Make this item the current one, if the vehicle has it.
    fn go(&self, i: usize) -> Option<(String, impl FnOnce(&Hub) -> Result<(), String> + Send + 'static)> {
        let (sysid, seq) = (self.v.sysid, u16::try_from(i + first_item(self.v.firmware)).ok()?);
        Some((format!("Set current to {}", self.item(i)), move |hub: &Hub| hub.set_mission_current(sysid, seq)))
    }

    fn is_plane(&self) -> bool {
        matches!(self.v.vehicle_class, VehicleClass::Plane | VehicleClass::Vtol)
    }
}

/// What was picked and typed in one tile.
#[derive(Default)]
struct Inputs {
    action: Option<usize>,
    item: Option<PickedItem>,
    mode: Option<PickedMode>,
    text: Option<String>,
    /// The radius on its way to the vehicle: what was typed stays until it is there.
    sent: Option<f64>,
}

/// A mission item picked in the list. It ends when the vehicle has another item in that place.
#[derive(Clone, Copy, PartialEq)]
struct PickedItem {
    row: usize,
    command: u16,
    /// Bits: NaN is a value too.
    at: [u64; 3],
}

impl PickedItem {
    fn of(items: &[MissionItem], row: usize) -> Option<Self> {
        let m = items.get(row)?;
        Some(Self {
            row,
            command: m.command,
            at: [m.x, m.y, m.z].map(f64::to_bits),
        })
    }
}

/// A mode picked in the list. It ends when the vehicle's mode changes, also to the one picked; until
/// then it stays, sent or not, so Set Mode clicked again never sends the mode being left.
#[derive(Clone, Copy)]
struct PickedMode {
    number: u32,
    /// The vehicle's mode when it was picked.
    over: u32,
}

/// The vehicle's own loiter radius.
const RADIUS_PARAMS: [&str; 2] = ["WP_LOITER_RAD", "LOIT_RADIUS"];

/// What to write for a radius typed in: the direction stays, whole meters where it holds only those.
fn signed_radius(typed: f64, now: f64, whole: bool) -> f64 {
    let r = if whole { typed.round() } else { typed };
    if now < 0.0 { -r } else { r }
}

/// The tiles and what was typed in them, for one vehicle: another one starts afresh.
#[derive(Default)]
pub struct Tiles {
    of: Option<(u64, u8, Firmware)>,
    /// For the next Arm or Disarm only.
    force: bool,
    inputs: HashMap<String, Inputs>,
}

/// One tile being drawn.
struct Cell<'a> {
    rect: Rect,
    font: f32,
    t: Theme,
    tile: &'a GridTile,
}

impl Cell<'_> {
    /// Take a piece off the left or right.
    fn left(&mut self, width: f32) -> Rect {
        let (a, b) = self.rect.split_left_right_at_x((self.rect.left() + width).min(self.rect.right()));
        self.rect = b.with_min_x((b.left() + 0.3 * self.font).min(b.right()));
        a
    }

    fn right(&mut self, width: f32) -> Rect {
        let (a, b) = self.rect.split_left_right_at_x((self.rect.right() - width).max(self.rect.left()));
        self.rect = a.with_max_x((a.right() - 0.3 * self.font).max(a.left()));
        b
    }

    fn width(&self, ui: &Ui, text: &str, font: FontId) -> f32 {
        ui.painter().layout_no_wrap(text.into(), font, Color32::WHITE).size().x.ceil()
    }

    /// What a button's edges take of its width.
    fn edge(&self) -> f32 {
        0.8 * self.font + 2.0
    }

    /// The font in which `text` fills a button of this size.
    fn fitted(&self, ui: &Ui, text: &str, font: fn(f32) -> FontId, r: Rect) -> FontId {
        let room = vec2(r.width() - self.edge(), r.height() - 2.0);
        font(draw::fitted_size(ui, text, font, room, LEAST_FONT))
    }

    /// Its user's color, else `usual`.
    fn look(&self, usual: Look) -> Look {
        let own = def_of(self.tile.kind).color;
        let color = self.tile.color.as_deref().or(default_color(self.tile.kind)).filter(|_| own);
        match color.and_then(button_color::parse) {
            Some(c) => Look::colored(c, usual.fill == Look::active(self.t).fill && !usual.strong),
            None => usual,
        }
    }

    fn button(&self, ui: &mut Ui, r: Rect, text: &str, usual: Look, on: bool, hint: &str) -> bool {
        let look = self.look(usual);
        ui.scope(|ui| {
            enable(ui, on);
            look.apply(ui);
            let b = ui.put(r, Button::new(RichText::new(text).font(self.fitted(ui, text, theme::semibold, r))).truncate());
            look.draw_ring(ui, b.rect);
            let clicked = b.clicked();
            if !hint.is_empty() {
                b.on_hover_text(hint).on_disabled_hover_text(hint);
            }
            clicked
        })
        .inner
    }

    /// A button at the right, as wide as its text: larger than the rest where the tile has room.
    fn end_button(&mut self, ui: &mut Ui, text: &str, usual: Look, on: bool, hint: &str) -> bool {
        let r = self.end(ui, text);
        self.button(ui, r, text, usual, on, hint)
    }

    /// The size of `text` in this share of what is left of the tile, at least the rows' own.
    fn shared(&self, ui: &Ui, text: &str, font: fn(f32) -> FontId, share: f32) -> f32 {
        let most = self.rect.with_max_x(self.rect.left() + share * self.rect.width());
        self.fitted(ui, text, font, most).size.max(self.font)
    }

    fn end(&mut self, ui: &Ui, text: &str) -> Rect {
        let size = self.shared(ui, text, theme::semibold, END_SHARE);
        let w = self.width(ui, text, theme::semibold(size)) + self.edge();
        self.right(w)
    }

    /// What a list's arrow takes of its width.
    fn arrow(&self) -> f32 {
        1.3 * self.font + 2.0
    }

    fn list(&self, ui: &mut Ui, r: Rect, shown: &str, hint: &str, on: bool, list: impl FnOnce(&mut Ui)) {
        ui.scope_builder(UiBuilder::new().max_rect(r).layout(Layout::left_to_right(egui::Align::Center)), |ui| {
            enable(ui, on);
            let v = ui.visuals_mut();
            v.widgets.inactive.weak_bg_fill = self.t.bg_raised;
            // Beside its arrow.
            let beside = r.with_max_x(r.right() - self.arrow());
            let size = self.fitted(ui, shown, FontId::proportional, beside).size.max(self.font);
            // Above or below it, where there is more room, never over it.
            let window = ui.ctx().content_rect();
            let room = (window.bottom() - r.bottom()).max(r.top() - window.top()) - 24.0;
            let combo = egui::ComboBox::from_id_salt("list")
                .selected_text(RichText::new(shown).size(size))
                .width(r.width())
                .truncate()
                .height(room.max(100.0));
            // Open, it has room: its lines are as large as the row lets them be.
            let line = self.fitted(ui, "A", FontId::proportional, r).size.clamp(FONT, 18.0);
            let list = |ui: &mut Ui| {
                for style in [TextStyle::Body, TextStyle::Button] {
                    ui.style_mut().text_styles.insert(style, FontId::proportional(line));
                }
                // Larger lines, closer together: as many in sight.
                let s = ui.spacing_mut();
                (s.button_padding.y, s.item_spacing.y, s.interact_size.y) = (1.0, 2.0, 0.0);
                list(ui);
            };
            combo.show_ui(ui, list).response.on_hover_text(hint);
        });
    }

    fn input(&self, ui: &mut Ui, r: Rect, text: &mut String, hint: String, on: bool) -> bool {
        ui.scope(|ui| {
            enable(ui, on);
            let font = FontId::proportional(self.shared(ui, WIDEST_NUMBER, FontId::proportional, 1.0));
            let pad = ((r.height() - font.size * 1.35) / 2.0).max(0.0);
            let edit = egui::TextEdit::singleline(text)
                .font(font.clone())
                .hint_text(RichText::new(hint).font(font))
                .align(Align2::RIGHT_CENTER)
                .margin(egui::Margin::symmetric(4, pad as i8))
                .desired_width(r.width() - 8.0);
            let r = ui.put(r, edit);
            if r.gained_focus() {
                mcs_ui::units::select_all(ui.ctx(), r.id);
            }
            r.changed()
        })
        .inner
    }

    fn text(&self, ui: &Ui, r: Rect, align: Align2, text: &str, font: FontId, color: Color32) -> Rect {
        ui.painter()
            .with_clip_rect(r.intersect(ui.clip_rect()))
            .text(align.pos_in_rect(&r), align, text, font, color)
    }

    fn label(&mut self, ui: &mut Ui, text: &str, color: Color32, hint: &str) {
        let font = FontId::proportional(self.shared(ui, text, FontId::proportional, LABEL_SHARE));
        let r = self.left(self.width(ui, text, font.clone()));
        self.text(ui, r, Align2::LEFT_CENTER, text, font, color);
        ui.interact(r, ui.scope_id().with("label"), egui::Sense::hover()).on_hover_text(hint);
    }

    /// A tile that can do nothing here.
    fn empty(&self, ui: &mut Ui, text: &str, hint: &str) {
        self.text(
            ui,
            self.rect,
            Align2::CENTER_CENTER,
            text,
            self.fitted(ui, text, FontId::proportional, self.rect),
            self.t.text_muted,
        );
        ui.interact(self.rect, ui.scope_id().with("empty"), egui::Sense::hover()).on_hover_text(hint);
    }

    fn unit(&mut self, ui: &Ui, name: &str) {
        let font = FontId::proportional(self.shared(ui, name, FontId::proportional, UNIT_SHARE));
        let r = self.right(self.width(ui, name, font.clone()));
        self.text(ui, r, Align2::LEFT_CENTER, name, font, self.t.text_muted);
    }

    fn risky<'a>(&self, ui: &Ui, key: &'a str, of: impl egui::AsIdSalt, label: &'a str, usual: Look, r: Rect) -> Risky<'a> {
        Risky::new(key, (of, &self.tile.key), label)
            .look(self.look(usual))
            .font(self.fitted(ui, label, theme::semibold, r))
            .size(r.size())
    }
}

/// Off: grayed out, also in the picture of the tab, where nothing works and only this is gray.
fn enable(ui: &mut Ui, on: bool) {
    if !on {
        ui.visuals_mut().disabled_alpha = 0.55;
        ui.disable();
    }
}

fn at(ui: &mut Ui, r: Rect, add: impl FnOnce(&mut Ui) -> bool) -> bool {
    ui.scope_builder(UiBuilder::new().max_rect(r).layout(Layout::left_to_right(egui::Align::Center)), add)
        .inner
}

impl Tiles {
    /// The grid in `area`, which it never overflows. `frame`: the altitude's, kept.
    pub fn ui(&mut self, ui: &mut Ui, area: Rect, grid: &Grid, view: &View, frame: &mut u8) {
        let of = Some((view.link, view.v.sysid, view.v.firmware));
        if self.of != of {
            *self = Self { of, ..Self::default() };
        }
        let (row, font) = row_and_font(area.height(), grid.rows);
        let t = theme::of(ui.ctx());
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.set_clip_rect(area.expand(1.0).intersect(ui.clip_rect()));
            if !view.live {
                ui.visuals_mut().disabled_alpha = 1.0;
                ui.disable();
            }
            let s = ui.style_mut();
            for size in [TextStyle::Body, TextStyle::Button] {
                s.text_styles.insert(size, FontId::proportional(font));
            }
            s.spacing.button_padding = vec2(0.4 * font, 0.0);
            s.spacing.icon_width = font;
            s.spacing.icon_width_inner = 0.6 * font;
            s.spacing.item_spacing = vec2(0.3 * font, 0.0);
            for tile in grid.tiles.iter().filter(|t| is_here(t.kind)) {
                let rect = place(area, grid, row, tile.cells());
                ui.scope_builder(UiBuilder::new().id_salt(&tile.key).max_rect(rect), |ui| {
                    ui.spacing_mut().interact_size.y = rect.height();
                    self.tile(ui, Cell { rect, font, t, tile }, view, frame);
                });
            }
        });
    }

    fn tile(&mut self, ui: &mut Ui, mut c: Cell, view: &View, frame: &mut u8) {
        let (t, v, sysid) = (c.t, view.v, view.v.sysid);
        let who = (view.link, sysid);
        let (r, plain) = (c.rect, Look::plain(t));
        let u = units::of(ui.ctx());
        let input = self.inputs.entry(c.tile.key.clone()).or_default();
        match c.tile.kind {
            Kind::Heading => heading(ui, &c, view),
            Kind::Arm => {
                // The color is the vehicle's state, not the action: armed is green.
                let (key, label, look) = if v.armed {
                    ("disarm", msg!("button: disarm the vehicle" => "Disarm"), Look::primary(t))
                } else {
                    ("arm", msg!("button: arm the vehicle" => "Arm"), Look::danger(t))
                };
                if at(ui, r, |ui| c.risky(ui, key, who, label.tr(), look, r).armed(v.armed).ui(ui, "")) {
                    let (on, force) = (!v.armed, std::mem::take(&mut self.force));
                    let label = label.english();
                    let what = if force { format!("Force {label}") } else { label.into() };
                    view.run(what, move |hub| hub.arm(sysid, on, force));
                }
            }
            Kind::Force => {
                ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, t.border), StrokeKind::Inside);
                // The box is as large as the text.
                let font = c.fitted(
                    ui,
                    tr!("checkbox: force arm / disarm" => "Force"),
                    FontId::proportional,
                    r.with_max_x(r.right() - r.height()),
                );
                let size = font.size;
                let w = c.width(ui, tr!("checkbox: force arm / disarm" => "Force"), font.clone()) + 1.3 * size;
                let inner = Rect::from_center_size(r.center(), vec2(w.min(r.width()), r.height()));
                let hint = tr!("Bypass pre-arm checks / disarm in flight, for the next Arm / Disarm only (sending it unticks this). Use with care.");
                at(ui, inner, |ui| {
                    let s = ui.spacing_mut();
                    (s.icon_width, s.icon_width_inner, s.icon_spacing) = (size, 0.6 * size, 0.3 * size);
                    ui.checkbox(&mut self.force, RichText::new(tr!("checkbox: force arm / disarm" => "Force")).font(font))
                        .on_hover_text(hint)
                        .changed()
                });
            }
            Kind::ArmedState => {
                let (text, fill, color) = if v.armed {
                    (tr!("ARMED"), Color32::from_rgb(0x20, 0x50, 0x2a), Color32::from_rgb(0xb0, 0xff, 0xb8))
                } else {
                    (tr!("DISARMED"), Color32::from_rgb(0x5a, 0x20, 0x20), Color32::from_rgb(0xff, 0xb0, 0xb0))
                };
                ui.painter().rect_filled(r, 6.0, fill);
                c.text(ui, r, Align2::CENTER_CENTER, text, c.fitted(ui, text, theme::bold, r), color);
            }
            Kind::Reboot => {
                let b = c
                    .risky(ui, "rebootVehicle", who, tr!("Reboot Vehicle"), plain, r)
                    .question(tr!("Reboot now?"))
                    .armed(v.armed);
                let hint = tr!("Restart the autopilot (the link drops for a few seconds). It refuses while armed.");
                if at(ui, r, |ui| b.ui(ui, hint)) {
                    view.reboot_asked("rebootVehicle", "Reboot Vehicle");
                }
            }
            Kind::Safety => safety(ui, &c, view),
            Kind::DoAction => {
                let end = c.end(ui, tr!("Do Action"));
                let picked = input.action.and_then(|i| do_actions().nth(i));
                let shown = picked.map_or(tr!("Choose an action…"), |a| a.label.tr());
                let hint = picked.map_or(tr!("Pick an action to send to the vehicle"), |a| a.hint.tr());
                c.list(ui, c.rect, shown, hint, true, |ui| {
                    for (n, a) in do_actions().enumerate() {
                        ui.selectable_value(&mut input.action, Some(n), a.label.tr()).on_hover_text(a.hint.tr());
                    }
                });
                // Another action is another button: an answer is never for one picked after the
                // question.
                let b = c.risky(ui, "doAction", (who, picked.map(|a| a.label.english())), tr!("Do Action"), plain, end);
                let b = b.question(tr!("Confirm?")).armed(v.armed);
                let sent = at(ui, end, |ui| {
                    enable(ui, picked.is_some());
                    b.ui(ui, "")
                });
                if let Some(a) = picked.filter(|_| sent) {
                    let (command, p) = (a.command, a.params.map(|n| n as f32));
                    if command == REBOOT && a.params[0] == 1.0 {
                        view.reboot_asked("doAction", a.label.english());
                    } else {
                        view.run_asked("doAction", a.label.english(), move |hub| hub.command_by_number(sysid, command, p));
                    }
                }
            }
            Kind::Mode => {
                // Nothing where this vehicle has no such mode.
                let Some(m) = mode_of(c.tile, v.firmware) else { return };
                let look = if v.mode_num == m.number { Look::active(t) } else { plain };
                if m.name == "RTL" {
                    if at(ui, r, |ui| c.risky(ui, "rtl", who, "RTL", look, r).armed(v.armed).ui(ui, "")) {
                        view.run_asked("rtl", "RTL", move |hub| hub.rtl(sysid));
                    }
                } else if c.button(ui, r, m.name, look, true, "") {
                    let number = m.number;
                    view.run(format!("Set mode {}", m.name), move |hub| hub.set_mode(sysid, number));
                }
            }
            Kind::ModeSelect => {
                let all = modes::modes(v.firmware);
                input.mode = input.mode.filter(|p| p.over == v.mode_num);
                let number = input.mode.map_or(v.mode_num, |p| p.number);
                let name = all.iter().find(|m| m.number == number).map(|m| m.name);
                let clicked = c.end_button(ui, tr!("Set Mode"), plain, name.is_some(), "");
                let hint = tr!("Current mode: {modeName}", modeName = v.mode_name);
                c.list(ui, c.rect, name.unwrap_or(&v.mode_name), &hint, !all.is_empty(), |ui| {
                    for m in all {
                        if ui.selectable_label(number == m.number, m.name).clicked() {
                            input.mode = Some(PickedMode {
                                number: m.number,
                                over: v.mode_num,
                            });
                        }
                    }
                });
                if let Some(name) = name.filter(|_| clicked) {
                    view.run(format!("Set mode {name}"), move |hub| hub.set_mode(sysid, number));
                }
            }
            Kind::CurrentMode => {
                let name = if v.mode_name.is_empty() { "–" } else { &v.mode_name };
                let size = c.fitted(ui, &format!("{}  {name}", tr!("flight mode" => "Mode")), theme::bold, r).size;
                let (small, bold) = (FontId::proportional(size), theme::bold(size));
                let (a, b) = (c.width(ui, tr!("flight mode" => "Mode"), small.clone()), c.width(ui, name, bold.clone()));
                let gap = 0.5 * size;
                let line = Rect::from_center_size(r.center(), vec2((a + gap + b).min(r.width()), r.height()));
                c.text(ui, line, Align2::LEFT_CENTER, tr!("flight mode" => "Mode"), small, t.text_muted);
                c.text(ui, line.with_min_x(line.left() + a + gap), Align2::LEFT_CENTER, name, bold, t.text);
                ui.interact(r, ui.scope_id().with("mode"), egui::Sense::hover())
                    .on_hover_text(tr!("Current flight mode"));
            }
            Kind::WpPick => {
                let (some, current) = (!view.items.is_empty(), view.current());
                input.item = input.item.filter(|p| PickedItem::of(view.items, p.row) == Some(*p));
                let shown = input.item.map(|p| p.row).or(current).unwrap_or(0);
                let hint = tr!("Make the selected item the current one (the vehicle goes to it in AUTO)");
                let clicked = c.end_button(ui, tr!("Execute"), Look::primary(t), some, hint);
                let text = if some { view.item(shown) } else { tr!("No mission on the vehicle").into() };
                c.list(ui, c.rect, &text, &tr!("Current: {current}", current = view.current_item()), some, |ui| {
                    for i in 0..view.items.len() {
                        let mut item = view.item(i);
                        if current == Some(i) {
                            item += &format!("  {}", tr!("(current)"));
                        }
                        if ui.selectable_label(i == shown, item).clicked() {
                            input.item = PickedItem::of(view.items, i);
                        }
                    }
                });
                if some && clicked {
                    input.item = None;
                    if let Some((what, send)) = view.go(shown) {
                        view.run(what, send);
                    }
                }
            }
            Kind::WpPrev | Kind::WpNext => {
                let back = c.tile.kind == Kind::WpPrev;
                let current = view.current();
                let to = if back {
                    current.and_then(|i| i.checked_sub(1))
                } else {
                    Some(current.map_or(0, |i| i + 1))
                };
                let to = to.filter(|i| *i < view.items.len());
                let hint = match to {
                    Some(i) => tr!("Go to {target}", target = view.item(i)),
                    None if back => tr!("Already at the first item").into(),
                    None => tr!("Already at the last item").into(),
                };
                let text = if back { tr!("◀ Execute Previous WP") } else { tr!("Execute Next WP ▶") };
                let clicked = c.button(ui, r, text, plain, to.is_some(), &hint);
                if let Some((what, send)) = to.filter(|_| clicked).and_then(|i| view.go(i)) {
                    view.run(what, send);
                }
            }
            Kind::RestartMission => {
                let some = !view.items.is_empty();
                let hint = if some {
                    tr!("Make {firstItem} the current item (the vehicle goes there in AUTO)", firstItem = view.item(0))
                } else {
                    tr!("No mission read from the vehicle").into()
                };
                let b = c
                    .risky(ui, "restartMission", who, tr!("Restart Mission"), plain, r)
                    .question(tr!("Restart from 1?"))
                    .armed(v.armed);
                let sent = at(ui, r, |ui| {
                    enable(ui, some);
                    b.ui(ui, &hint)
                });
                if sent && some {
                    let sysid = view.v.sysid;
                    view.run_asked("restartMission", "Restart Mission".to_string(), move |hub: &Hub| hub.restart_mission(sysid));
                }
            }
            Kind::Speed => {
                let plane = view.is_plane();
                let refused = plane && v.firmware == Firmware::ArduPlane && !["auto", "guided"].contains(&v.mode_name.to_lowercase().as_str());
                let text = input.text.get_or_insert_default();
                let speed = u.parse(Quantity::Speed, text).filter(|s| *s > 0.0);
                let clicked = c.end_button(ui, tr!("Change Speed"), plain, speed.is_some(), "");
                let label = if plane { tr!("Airspeed") } else { tr!("Speed") };
                if refused {
                    let hint = tr!("ArduPlane only changes speed in Auto or Guided; in other modes it refuses");
                    c.label(ui, &format!("{label} ⚠"), t.warn, hint);
                } else {
                    c.label(ui, label, t.text_muted, if plane { tr!("Target airspeed") } else { tr!("Target ground speed") });
                }
                c.unit(ui, u.label(Quantity::Speed));
                let now = if plane { v.airspeed } else { v.groundspeed };
                c.input(ui, c.rect, text, u.number(Quantity::Speed, now, 1), true);
                if let Some(s) = speed.filter(|_| clicked) {
                    let (kind, name) = if plane { (0.0, "airspeed") } else { (1.0, "ground speed") };
                    view.run(format!("Change {name} to {}", u.format(Quantity::Speed, s, 1)), move |hub| {
                        hub.command_by_number(sysid, 178, [kind, s as f32, -1.0, Z, Z, Z, Z])
                    });
                }
            }
            Kind::Altitude => {
                let taken = mcs_vehicle::mission::takes_altitude_change(v.firmware);
                let text = input.text.get_or_insert_default();
                let alt = u.parse(Quantity::Alt, text).filter(|_| taken);
                let clicked = c.end_button(ui, tr!("Change Altitude"), plain, alt.is_some(), "");
                let (number, frame_name, hint) = FRAMES.into_iter().find(|f| f.0 == *frame).unwrap_or(FRAMES[0]);
                let size = c.shared(ui, FRAMES[0].1.tr(), FontId::proportional, LIST_SHARE);
                let width = c.width(ui, FRAMES[0].1.tr(), FontId::proportional(size)) + c.edge() + c.arrow();
                let list = c.right(width.min(0.4 * c.rect.width()));
                c.list(ui, list, frame_name.tr(), hint.tr(), true, |ui| {
                    for (n, name, hint) in FRAMES {
                        if ui.selectable_label(n == number, name.tr()).on_hover_text(hint.tr()).clicked() {
                            *frame = n;
                        }
                    }
                });
                if taken {
                    let hint = tr!("New target altitude; where the vehicle is going stays the same");
                    c.label(ui, tr!("Altitude"), t.text_muted, hint);
                } else {
                    let hint = tr!(
                        "Only ArduPlane takes a new altitude this way: this vehicle would not climb or descend. ArduCopter: right-click the map, Fly To Here Alt…"
                    );
                    c.label(ui, &format!("{} ⚠", tr!("Altitude")), t.warn, hint);
                }
                c.unit(ui, u.label(Quantity::Alt));
                c.input(ui, c.rect, text, u.number(Quantity::Alt, v.alt_rel, 0), taken);
                if let Some(alt) = alt.filter(|_| clicked) {
                    let transfer = view.commands.transfer.clone();
                    view.run_async(
                        format!("Change altitude to {} ({})", u.format(Quantity::Alt, alt, 1), frame_name.english()),
                        move |hub| async move {
                            // Now or not at all: an altitude sent minutes later would be a surprise.
                            let _one = transfer.try_lock().map_err(|_| "a mission is being read or written")?;
                            mcs_vehicle::mission::change_altitude_async(&hub, sysid, alt as f32, number).await
                        },
                    );
                }
            }
            Kind::Loiter => {
                // From the parameters read: the tile reads none itself.
                let known = view.params.map(Params::view).and_then(|p| p.first(&RADIUS_PARAMS).cloned());
                if input
                    .sent
                    .is_some_and(|s| known.as_ref().is_some_and(|p| (p.value - s).abs() <= 1e-4 * s.abs()))
                {
                    (input.text, input.sent) = (None, None);
                }
                let typed = input.text.as_deref().and_then(|s| u.parse(Quantity::Short, s)).filter(|r| *r > 0.0);
                let clicked = c.end_button(ui, tr!("Set Loiter Radius"), plain, known.is_some() && typed.is_some(), "");
                let hint = match &known {
                    Some(p) => {
                        let name = &p.name;
                        match (is_integer(p), p.value < 0.0) {
                            (false, false) => tr!("Sets {name}", name),
                            (true, false) => tr!("Sets {name} (whole meters)", name),
                            (false, true) => tr!("Sets {name}; anticlockwise kept", name),
                            (true, true) => tr!("Sets {name} (whole meters); anticlockwise kept", name),
                        }
                    }
                    None => tr!("Needs the vehicle's parameters (WP_LOITER_RAD on planes)").into(),
                };
                c.label(ui, tr!("Loiter radius"), t.text_muted, &hint);
                c.unit(ui, u.label(Quantity::Short));
                let now = || known.as_ref().map_or_else(String::new, |p| u.number(Quantity::Short, p.value.abs(), 0));
                let mut text = input.text.clone().unwrap_or_else(now);
                if c.input(ui, c.rect, &mut text, String::new(), known.is_some()) {
                    (input.text, input.sent) = (Some(text), None);
                }
                if let (true, Some(p), Some(typed), Some(params)) = (clicked, known, typed, view.params) {
                    let value = signed_radius(typed, p.value, is_integer(&p));
                    input.sent = Some(value);
                    let params = params.clone();
                    view.run_async(format!("Set {} to {} m", p.name, trimmed(value, 2)), move |_| async move {
                        params.write_async(&p.name, value).await.map(drop)
                    });
                }
            }
            Kind::Joystick => match view.joystick {
                Some(js) => {
                    let font = c.fitted(ui, tr!("Joystick Off"), theme::bold, r);
                    at(ui, r, |ui| {
                        ui.style_mut().text_styles.insert(TextStyle::Button, font);
                        js.tile(ui, v, r.size());
                        false
                    });
                }
                None => {
                    c.button(ui, r, tr!("Joystick On"), plain, false, "");
                }
            },
            Kind::Control => {
                let link = logic::of(ui.ctx());
                let controls = link.as_ref().map(logic::Link::controls).unwrap_or_default();
                match (link, control_of(c.tile, &controls)) {
                    (Some(link), Some(control)) => {
                        at(ui, r, |ui| {
                            logic::button::tile(ui, &link, control, r.size(), v);
                            false
                        });
                    }
                    _ => c.empty(
                        ui,
                        tr!("Deleted button"),
                        tr!("Its button / switch was deleted (SETTINGS > Buttons & Switches)"),
                    ),
                }
            }
        }
    }
}

fn heading(ui: &Ui, c: &Cell, view: &View) {
    // At the bottom of its row, in capitals.
    let r = c.rect.with_max_y(c.rect.bottom() - 0.15 * c.font);
    let text = heading_text(c.tile).to_uppercase();
    let now = match c.tile.info {
        Some(Info::Mission) => view.current_item(),
        Some(Info::Mode) if view.v.mode_name.is_empty() => "–".into(),
        Some(Info::Mode) => view.v.mode_name.clone(),
        None => String::new(),
    };
    let now = if now.is_empty() {
        now
    } else {
        tr!("— current: {info}", info = now).to_uppercase()
    };
    // Both in one line; a little smaller than the buttons under it.
    let size = c.fitted(ui, &format!("{text}  {now}"), theme::semibold, r.with_min_y(r.top() + 0.15 * r.height()));
    let size = size.size.max(0.92 * c.font);
    let head = c.text(ui, r, Align2::LEFT_BOTTOM, &text, theme::semibold(size), c.t.text_muted);
    let rest = r.with_min_x((head.right() + 0.4 * size).min(r.right()));
    c.text(ui, rest, Align2::LEFT_BOTTOM, &now, FontId::proportional(size), c.t.text_muted);
}

/// The hardware safety switch: DO_SET_MODE with base mode 128, custom mode 1 = safed, 0 = live.
fn safety(ui: &mut Ui, c: &Cell, view: &View) {
    let (r, sysid) = (c.rect, view.v.sysid);
    let Some(live) = view.v.outputs_active else {
        return c.empty(ui, tr!("No safety switch"), tr!("The vehicle doesn't report a safety switch"));
    };
    let (key, label, question, hint, what) = if live {
        (
            "servosSafe",
            tr!("Servos Active"),
            tr!("Safe the servos?"),
            tr!("Servos and motors are live (safety switch off). Click, then confirm, to safe them (safety on)."),
            "Servos safed (safety on)",
        )
    } else {
        (
            "servosLive",
            tr!("Servos Safed"),
            tr!("Make servos live?"),
            tr!("Servos and motors are safed (safety switch on). Confirm to make them live (safety off)."),
            "Servos active (safety off)",
        )
    };
    let font = c.fitted(ui, label, theme::bold, r);
    let b = c
        .risky(ui, key, (view.link, sysid), label, Look::servos(c.t, live), r)
        .question(question)
        .armed(view.v.armed);
    if at(ui, r, |ui| b.font(font).ui(ui, hint)) {
        let safe = if live { 1.0 } else { 0.0 };
        view.run_asked(key, what, move |hub| hub.command_by_number(sysid, 176, [128.0, safe, Z, Z, Z, Z, Z]));
    }
}

/// A made-up vehicle for the picture of a preset that isn't the connected one's.
pub fn sample(class: VehicleClass) -> VehicleState {
    let mut v = VehicleState::new(0, 1);
    v.vehicle_class = class;
    v.firmware = match class {
        VehicleClass::Copter | VehicleClass::Heli => Firmware::ArduCopter,
        VehicleClass::Rover | VehicleClass::Boat => Firmware::ArduRover,
        VehicleClass::Sub => Firmware::ArduSub,
        _ => Firmware::ArduPlane,
    };
    (v.mode_num, v.mode_name) = (10, "AUTO".into());
    (v.airspeed, v.groundspeed, v.alt_rel) = (22.8, 21.4, 120.0);
    (v.current_wp, v.outputs_active, v.connected) = (3, Some(false), true);
    v
}

/// The cell under a point, or the nearest one.
pub fn cell_at(area: Rect, grid: &Grid, p: egui::Pos2) -> (usize, usize) {
    let step = pos2(column(area, grid) + GAP, ROW + GAP);
    let count = |along: f32, step: f32, n: usize| (((along + GAP / 2.0) / step).max(0.0) as usize).min(n - 1);
    (count(p.x - area.left(), step.x, grid.cols), count(p.y - area.top(), step.y, grid.rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_quick_mode_exists() {
        for fw in [Firmware::ArduPlane, Firmware::ArduCopter, Firmware::ArduRover, Firmware::ArduSub, Firmware::Px4] {
            for name in quick_modes(fw) {
                assert!(modes::modes(fw).iter().any(|m| m.name.eq_ignore_ascii_case(name)), "{fw:?} {name}");
            }
        }
    }

    #[test]
    fn short_names() {
        let names = [16, 31, 206, 3000, 5100, 9].map(short_name);
        assert_eq!(names, ["WP", "Loit. to Alt.", "Cam Trig. Dist.", "VTOL Trans.", "Rally Point", "Cmd 9"]);
    }

    #[test]
    fn rows_shrink_only_when_they_must() {
        assert_eq!(row_and_font(2000.0, 14), (30.0, 13.0));
        let (row, font) = row_and_font(300.0, 14);
        assert!((17.0..18.0).contains(&row) && (row * 14.0 + GAP * 13.0) <= 300.0 && font < 13.0, "{row} {font}");
        assert_eq!(row_and_font(10.0, 24), (1.0, 8.0));
    }

    #[test]
    fn a_radius_keeps_its_direction() {
        assert_eq!(signed_radius(80.4, -60.0, true), -80.0);
        assert_eq!(signed_radius(80.4, 60.0, false), 80.4);
        assert_eq!(signed_radius(80.4, 0.0, true), 80.0);
    }

    #[test]
    fn a_mode_button_is_a_mode_of_the_vehicle() {
        let tile = |mode: &str| GridTile {
            mode: Some(mode.into()),
            ..Grid::default().tiles[0].clone()
        };
        assert_eq!(mode_of(&tile("quick:3"), Firmware::ArduPlane).unwrap().name, "FBWA");
        assert_eq!(mode_of(&tile("quick:3"), Firmware::ArduCopter).unwrap().name, "AltHold");
        assert_eq!(mode_of(&tile("loiter"), Firmware::ArduPlane).unwrap().name, "Loiter");
        for (mode, fw) in [
            ("quick:6", Firmware::ArduRover),
            ("quick:x", Firmware::ArduPlane),
            ("QLand", Firmware::ArduCopter),
        ] {
            assert!(mode_of(&tile(mode), fw).is_none(), "{mode}");
        }
    }

    /// A pick is for the mode it was made in: the list then follows the vehicle again.
    #[test]
    fn a_picked_mode_ends_when_the_vehicle_changes_mode() {
        let commands = Commands {
            hub: std::sync::Arc::new(Hub::new(|_| {})),
            inbox: Default::default(),
            transfer: Default::default(),
        };
        let mut grid = Grid::default();
        grid.tiles.retain(|t| t.kind == Kind::ModeSelect);
        let (mut tiles, mode) = (Tiles::default(), std::cell::Cell::new(10));
        let mut panel = |ui: &mut Ui| {
            let mut v = sample(VehicleClass::Plane);
            v.mode_num = mode.get();
            let view = View {
                v: &v,
                items: &[],
                commands: &commands,
                params: None,
                joystick: None,
                link: 1,
                live: true,
            };
            tiles.ui(ui, Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 500.0)), &grid, &view, &mut 3);
        };
        let mut hand = mcs_ui::draw::testing::Hand::new(600.0, 700.0);
        let click = egui::PointerButton::Primary;
        hand.frame(Vec::new(), &mut panel);
        assert!(hand.shows("Auto"));
        hand.click("Auto", click, &mut panel);
        hand.click("Takeoff", click, &mut panel);
        assert!(hand.shows("Takeoff") && !hand.shows("Auto"));
        hand.click("Set Mode", click, &mut panel);
        assert!(hand.shows("Takeoff"), "sent, not taken yet: a second click sends the same");

        let number = |name: &str| modes::modes(Firmware::ArduPlane).iter().find(|m| m.name == name).unwrap().number;
        for name in ["Takeoff", "Auto", "RTL"] {
            mode.set(number(name));
            hand.frame(Vec::new(), &mut panel);
            assert!(hand.shows(name), "the vehicle's mode: {name}");
        }
        hand.click("RTL", click, &mut panel);
        hand.click("Takeoff", click, &mut panel);
        mode.set(number("Auto"));
        hand.frame(Vec::new(), &mut panel);
        assert!(hand.shows("Auto"), "picked, never sent");
    }

    /// Reboot Vehicle, and Do Action's reboot, with Copter's ESC calibration set and the parameters
    /// not read: refused, because that start could run the motors at full throttle.
    #[test]
    fn no_reboot_into_an_esc_calibration() {
        use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
        use mcs_vehicle::mavlink::{MavConnection, MavHeader};
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        let hub = Arc::new(Hub::new(|_| {}));
        // Another test may take the free port found before the hub does: then another one.
        let port = (0..20).find_map(|_| {
            let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            let link = mcs_vehicle::link::LinkConfig::UdpIn { port, local_only: true };
            hub.connect(link).ok().map(|_| port)
        });
        let to = format!("udpout:127.0.0.1:{}", port.expect("a free port"));
        let copter = Arc::new(mcs_vehicle::mavlink::connect::<MavMessage>(&to).unwrap());
        let header = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let beats = copter.clone();
        std::thread::spawn(move || {
            let beat = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                base_mode: apm::MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED,
                mavlink_version: 3,
                ..Default::default()
            });
            while beats.send(&header, &beat).is_ok() {
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        // It has only this parameter, and takes every command.
        let calibration = Arc::new(AtomicU32::new(3));
        let (seen, restarts) = mpsc::channel();
        let value = calibration.clone();
        std::thread::spawn(move || {
            while let Ok((_, m)) = copter.recv() {
                let answer = match m {
                    MavMessage::PARAM_REQUEST_READ(r) if r.param_id.to_str() == Ok("ESC_CALIBRATION") => MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
                        param_id: "ESC_CALIBRATION".into(),
                        param_value: value.load(Ordering::SeqCst) as f32,
                        param_type: apm::MavParamType::MAV_PARAM_TYPE_INT8,
                        param_count: 1,
                        param_index: 0,
                    }),
                    MavMessage::COMMAND_LONG(c) => {
                        if c.command == apm::MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN {
                            let _ = seen.send(c.param1);
                        }
                        MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                            command: c.command,
                            result: apm::MavResult::MAV_RESULT_ACCEPTED,
                            ..Default::default()
                        })
                    }
                    _ => continue,
                };
                let _ = copter.send(&header, &answer);
            }
        });
        let start = Instant::now();
        while hub.firmware_of(1) != Firmware::ArduCopter {
            assert!(start.elapsed() < Duration::from_secs(10), "no heartbeat");
            std::thread::sleep(Duration::from_millis(10));
        }

        let commands = Commands {
            hub: hub.clone(),
            inbox: Default::default(),
            transfer: Default::default(),
        };
        let params = Params::new(hub, commands.inbox.clone(), &egui::Context::default());
        assert!(!params.view().editable(), "its parameters weren't read");
        let mut v = sample(VehicleClass::Copter);
        (v.sysid, v.firmware) = (1, Firmware::ArduCopter);
        let view = View {
            v: &v,
            items: &[],
            commands: &commands,
            params: Some(&params),
            joystick: None,
            link: 1,
            live: true,
        };
        let press = |kind: Kind| {
            let mut grid = Grid::default();
            grid.tiles.retain(|t| t.kind == kind);
            let mut tiles = Tiles::default();
            let mut panel = |ui: &mut Ui| tiles.ui(ui, Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 500.0)), &grid, &view, &mut 3);
            let mut hand = mcs_ui::draw::testing::Hand::new(600.0, 700.0);
            let click = egui::PointerButton::Primary;
            hand.frame(Vec::new(), &mut panel);
            if kind == Kind::DoAction {
                hand.click("Choose an action…", click, &mut panel);
                hand.click("Reboot autopilot", click, &mut panel);
                hand.click("Do Action", click, &mut panel);
                hand.click("Confirm?", click, &mut panel);
            } else {
                hand.click("Reboot Vehicle", click, &mut panel);
                // Its window takes no answer at once.
                std::thread::sleep(Duration::from_millis(450));
                hand.frame(Vec::new(), &mut panel);
                hand.click("Confirm", click, &mut panel);
            }
        };
        let mut messages = mcs_pages::messages::Messages::new(commands.inbox.clone(), &egui::Context::default());
        let mut said = |text: &str| {
            let start = Instant::now();
            loop {
                messages.poll();
                if messages.texts().iter().any(|m| m.contains(text)) {
                    return;
                }
                assert!(start.elapsed() < Duration::from_secs(5), "no {text:?} in {:?}", messages.texts());
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        for (kind, name) in [(Kind::Reboot, "Reboot Vehicle"), (Kind::DoAction, "Reboot autopilot")] {
            calibration.store(3, Ordering::SeqCst);
            press(kind);
            said(&format!("{name} failed: ESC calibration is set"));
            assert!(restarts.try_recv().is_err(), "{name}: restarted into it");
            calibration.store(0, Ordering::SeqCst);
            press(kind);
            said(&format!("Sent: {name}"));
            assert_eq!(restarts.try_recv(), Ok(1.0), "{name}: with nothing set");
        }
    }

    /// A pick is for the item it was made of, not for its number.
    #[test]
    fn a_picked_item_ends_when_another_is_in_its_place() {
        let item = |command, x| MissionItem {
            command,
            ..MissionItem::home(x, -87.0, f64::NAN)
        };
        let mut items = vec![item(16, 41.0), item(16, 41.1), item(21, 41.2)];
        let land = PickedItem::of(&items, 2);
        assert!(land.is_some() && PickedItem::of(&items, 3).is_none());
        assert!(PickedItem::of(&items.clone(), 2) == land, "read again, the same");
        items.insert(1, item(16, 41.05));
        assert!(PickedItem::of(&items, 2) != land);
    }

    /// Arm asks, about this vehicle; Force is for that one command; the picture does nothing.
    #[test]
    fn force_is_for_one_command() {
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx);
        let commands = Commands {
            hub: std::sync::Arc::new(Hub::new(|_| {})),
            inbox: Default::default(),
            transfer: Default::default(),
        };
        let (mut tiles, grid) = (Tiles::default(), Grid::default());
        let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 500.0));
        let arm = place(area, &grid, ROW, grid.tiles[2].cells()).center();
        let mut time = 0.0;
        let mut click = |tiles: &mut Tiles, sysid: u8, live: bool| {
            for down in [None, Some(true), Some(false)] {
                let mut events = vec![egui::Event::PointerMoved(arm)];
                events.extend(down.map(|pressed| egui::Event::PointerButton {
                    pos: arm,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }));
                time += 0.05;
                let input = egui::RawInput {
                    events,
                    time: Some(time),
                    ..Default::default()
                };
                let mut v = sample(VehicleClass::Plane);
                v.sysid = sysid;
                let view = View {
                    v: &v,
                    items: &[],
                    commands: &commands,
                    params: None,
                    joystick: None,
                    link: 1,
                    live,
                };
                let mut out = ctx.run_ui(input, |ui| tiles.ui(ui, area, &grid, &view, &mut 3));
                out.textures_delta.clear();
            }
        };
        click(&mut tiles, 1, false);
        tiles.force = true;
        click(&mut tiles, 1, false);
        click(&mut tiles, 1, false);
        assert!(tiles.force, "a picture");
        click(&mut tiles, 1, true);
        assert!(tiles.force, "asked");
        click(&mut tiles, 1, true);
        assert!(!tiles.force, "armed");

        click(&mut tiles, 1, true);
        tiles.force = true;
        click(&mut tiles, 2, true);
        assert!(!tiles.force, "not for another vehicle");
        tiles.force = true;
        click(&mut tiles, 1, true);
        tiles.force = true;
        click(&mut tiles, 1, true);
        assert!(!tiles.force, "asked anew when it came back, then armed");
    }
}
