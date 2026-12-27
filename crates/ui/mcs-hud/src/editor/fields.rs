//! What the tapes, the angle of attack gauge and the horizon show and how (src/layout/
//! TapesEditor.tsx, AoaZonesEditor.tsx, HorizonEditor.tsx). Saved as they change.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::{Arc, Mutex, PoisonError};

use egui::color_picker::{Alpha, color_edit_button_srgba};
use egui::{self, Color32, ComboBox, Key as K, RichText, Sense, Slider, Stroke, Ui, vec2};

use super::super::style::{HORIZON, Picture, ZONES, Zones};
use super::super::tapes::{
    self, ALT_SOURCE, AltSource, BANDS, From, LimitSource, MARKERS, SPEED_SOURCE, Shape, SpeedBands, SpeedSource, TARGETS, Target, Targets, WIDTHS,
};
use super::{COLUMN, muted};
use mcs_pages::params::View;
use mcs_platform::FileDialog;
use mcs_ui::theme;
use mcs_ui::units::{self, Quantity, trimmed};

/// A titled part of a section.
fn part(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    let t = theme::of(ui.ctx());
    ui.label(RichText::new(title.to_uppercase()).font(theme::semibold(12.0)).color(t.text_muted));
    ui.push_id(title, body);
    ui.add_space(6.0);
}

/// A field's name, before it.
pub fn named(ui: &mut Ui, width: f32, name: &str) -> egui::Response {
    let left = egui::Layout::left_to_right(egui::Align::Center);
    let row = |ui: &mut Ui| {
        ui.set_min_width(width);
        ui.label(name)
    };
    ui.allocate_ui_with_layout(egui::vec2(width, 22.0), left, row).inner
}

/// A button as wide as the column.
fn wide(ui: &Ui, text: impl Into<egui::WidgetText>) -> egui::Button<'static> {
    egui::Button::new(text.into()).min_size(egui::vec2(ui.available_width(), 0.0))
}

fn px(ui: &mut Ui, name: &str, on: bool, value: &mut f64, (least, most): (f64, f64)) {
    ui.add_enabled_ui(on, |ui| {
        ui.horizontal(|ui| {
            named(ui, 70.0, name);
            ui.spacing_mut().slider_width = 110.0;
            let r = ui.add(Slider::new(value, least..=most).step_by(1.0).show_value(false));
            r.on_hover_text(tr!("In px at the default HUD size; it grows and shrinks with the tape"));
            ui.label(format!("{value:.0} px"));
        });
    });
}

/// One of several, each with what it means, in a box of its own.
fn choices<T: Copy + PartialEq>(ui: &mut Ui, now: T, usual: T, all: &[(T, Msg, Msg)]) -> Option<T> {
    let t = theme::of(ui.ctx());
    let mut chosen = None;
    for (value, name, about) in all {
        let on = *value == now;
        let (line, fill) = if on {
            (t.accent, t.accent.gamma_multiply(0.1))
        } else {
            (t.border, Color32::TRANSPARENT)
        };
        let boxed = egui::Frame::new().stroke(Stroke::new(1.0, line)).fill(fill).corner_radius(4.0);
        let r = boxed.inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.radio(on, "").clicked() | {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let name = if *value == usual {
                            tr!("{name} (default)", name = name.tr())
                        } else {
                            name.tr().into()
                        };
                        ui.add(
                            egui::Label::new(RichText::new(name).font(theme::semibold(t.font_size)))
                                .selectable(false)
                                .wrap(),
                        );
                        ui.add(egui::Label::new(muted(ui, about.tr())).selectable(false).wrap());
                    });
                    false
                }
            })
            .inner
        });
        if (r.inner | r.response.interact(Sense::click()).clicked()) && !on {
            chosen = Some(*value);
        }
    }
    chosen
}

const SPEEDS: [(SpeedSource, Msg, Msg); 3] = [
    (
        SpeedSource::Autopilot,
        msg!("Autopilot's airspeed"),
        msg!(
            "Switches by itself to the airspeed the autopilot flies on: the sensor (AIR), the synthetic estimate (SYN; worked out by MCS while an unused \
         sensor still reports), or the reported airspeed dimmed when it flies on none (NO SRC). PX4 and others: the reported airspeed."
        ),
    ),
    (
        SpeedSource::Reported,
        msg!("Reported airspeed"),
        msg!(
            "The airspeed the autopilot sends (VFR_HUD): the sensor's reading whenever a sensor works, even one the autopilot no longer uses. Dimmed when \
         the autopilot isn't flying on it."
        ),
    ),
    (
        SpeedSource::Synthetic,
        msg!("Synthetic estimate"),
        msg!(
            "Ground speed minus the autopilot's wind estimate, worked out by MCS the way ArduPilot works out its synthetic airspeed (close to it, not \
         identical). \"---\" until there is a wind estimate; dimmed when the autopilot isn't flying on it."
        ),
    ),
];

const ALTITUDES: [(AltSource, Msg, Msg); 3] = [
    (
        AltSource::Relative,
        msg!("Relative (above home)"),
        msg!("Height above the home position, as the autopilot reports it. Shown with its unit alone."),
    ),
    (
        AltSource::Msl,
        msg!("Absolute (MSL)"),
        msg!("Height above mean sea level, as the autopilot reports it. \"MSL\" shows after the unit."),
    ),
    (
        AltSource::Terrain,
        msg!("Above terrain (AGL)"),
        msg!(
            "Height above the ground under the vehicle, from the vehicle's own terrain database (ArduPilot TERRAIN_ENABLE). \"AGL\" shows after the unit; \
         \"---\" while the vehicle reports no terrain height there; yellow when its terrain reports have paused for over 3 s (the last height it sent). \
         The target bar keeps the climb or descent still to go."
        ),
    ),
];

pub fn speed_tape(ui: &mut Ui, p: &View) {
    part(ui, tr!("Airspeed shown"), |ui| {
        if let Some(s) = choices(ui, SPEED_SOURCE.get(), SPEED_SOURCE.default(), &SPEEDS) {
            SPEED_SOURCE.set(&s);
        }
    });
    part(ui, tr!("Airspeed colors"), |ui| bands(ui, p));
    part(ui, tr!("Target marker"), |ui| {
        target(ui, tr!("Default airspeed target marker"), |t| &mut t.speed)
    });
}

pub fn altitude_tape(ui: &mut Ui) {
    part(ui, tr!("Altitude shown"), |ui| {
        if let Some(s) = choices(ui, ALT_SOURCE.get(), ALT_SOURCE.default(), &ALTITUDES) {
            ALT_SOURCE.set(&s);
        }
    });
    part(ui, tr!("Target marker"), |ui| target(ui, tr!("Default altitude target marker"), |t| &mut t.alt));
}

/// The names a limit can have: the airspeeds, then the other speeds in m/s.
fn speed_names(now: &str, p: &View) -> (Vec<String>, Vec<String>) {
    let usual = SpeedBands::default().limits;
    let is_airspeed = |n: &str| ["AIRSPEED", "AIRSPD", "ARSPD"].iter().any(|a| n.contains(a));
    let names = p.list.params.iter().map(|p| p.name.as_str());
    let here = names.filter(|n| tapes::is_known_airspeed(n) || p.meta(n).is_some_and(|m| m.units == "m/s"));
    let (air, other): (Vec<_>, Vec<_>) = here.map(tapes::current_name).partition(|n| is_airspeed(n));
    let mut all: Vec<String> = Vec::new();
    let usual = [&usual.max.param, &usual.min.param, &usual.stall.param].map(String::as_str);
    let own = Some(now).filter(|n| !other.contains(n));
    for n in usual.into_iter().chain(air).chain(own) {
        if !all.iter().any(|a| a == n) {
            all.push(n.into());
        }
    }
    (all, other.into_iter().map(Into::into).collect())
}

fn bands(ui: &mut Ui, p: &View) {
    let saved = BANDS.get();
    let mut b = saved.clone();
    ui.label(muted(
        ui,
        tr!("Color bands on the inside edge (planes and VTOLs). Each limit is a vehicle parameter, or a speed you enter."),
    ));
    let now = tapes::limit_speeds(&b, p, false);
    let not_set = tr!("(not set)");
    let rows = [
        (
            tr!("airspeed limit" => "Maximum"),
            tr!("Yellow above this speed"),
            not_set,
            now.max,
            &mut b.limits.max,
        ),
        (
            tr!("airspeed limit" => "Minimum"),
            tr!("Green from this speed up to the maximum"),
            not_set,
            now.min,
            &mut b.limits.min,
        ),
        (
            tr!("airspeed limit" => "Stall"),
            tr!(
                "Red below this speed, yellow from it up to the minimum. 0 or missing: red below the minimum, as ArduPilot then uses the minimum as the stall speed"
            ),
            tr!("(the minimum is used)"),
            now.stall,
            &mut b.limits.stall,
        ),
    ];
    for (name, hint, none, speed, l) in rows {
        limit(ui, p, (name, hint, none), speed, l);
    }
    let goes_down = |a: Option<f64>, b: Option<f64>, same: bool| a.zip(b).is_some_and(|(a, b)| a > b || (same && a == b));
    if goes_down(now.stall, now.min, false) || goes_down(now.min, now.max, true) || goes_down(now.stall, now.max, true) {
        wrong(ui, tr!("These speeds don't go up from stall to minimum to maximum, so some bands are missing."));
    }
    let show = &mut b.show;
    for (on, color, name) in [
        (&mut show.high, tapes::YELLOW, tr!("Yellow above maximum")),
        (&mut show.normal, tapes::GREEN, tr!("Green, minimum to maximum")),
        (&mut show.caution, tapes::YELLOW, tr!("Yellow, stall to minimum")),
        (&mut show.low, tapes::RED, tr!("Red below stall")),
    ] {
        ui.horizontal(|ui| {
            ui.checkbox(on, "");
            swatch(ui, color);
            if ui.add(egui::Label::new(name).selectable(false).sense(Sense::click())).clicked() {
                *on = !*on;
            }
        });
    }
    px(ui, tr!("Width"), true, &mut b.width, WIDTHS);
    let usual = SpeedBands::default();
    let hint = tr!("AIRSPEED_STALL, AIRSPEED_MIN and AIRSPEED_MAX, every band shown, the default width");
    if ui
        .add_enabled(b != usual, wide(ui, tr!("Default airspeed colors")))
        .on_hover_text(hint)
        .clicked()
    {
        b = usual;
    }
    if b != saved {
        BANDS.set(&b);
    }
}

/// `none`: what is said of a parameter that is 0.
fn limit(ui: &mut Ui, p: &View, (name, hint, none): (&str, &str, &str), speed: Option<f64>, l: &mut LimitSource) {
    const NAME: f32 = 64.0;
    let name_here = |n: &str| tapes::speed_param(n, p).map_or_else(|| n.to_string(), |s| s.0.to_string());
    let own = l.from == From::Value;
    ui.horizontal(|ui| {
        let r = named(ui, NAME, name);
        r.on_hover_text(hint);
        let text = if own { tr!("Enter a speed").into() } else { name_here(&l.param) };
        let list = ComboBox::from_id_salt(name).selected_text(text).width(COLUMN - NAME - 40.0).truncate();
        list.show_ui(ui, |ui| {
            if ui.selectable_label(own, tr!("Enter a speed")).clicked() {
                // From the speed used until now.
                (l.from, l.value) = (From::Value, speed.unwrap_or(l.value));
            }
            let (air, other) = speed_names(&l.param, p);
            for (title, names) in [(tr!("Airspeed parameters"), air), (tr!("Other speeds (m/s)"), other)] {
                if !names.is_empty() {
                    ui.label(muted(ui, title));
                }
                for n in names {
                    if ui.selectable_label(!own && l.param == n, name_here(&n)).clicked() {
                        (l.from, l.param) = (From::Param, n);
                    }
                }
            }
        });
    });
    ui.horizontal(|ui| {
        ui.add_space(NAME + ui.spacing().item_spacing.x);
        if l.from == From::Value {
            let unit = units::of(ui.ctx()).label(Quantity::Speed);
            let mut v = l.value;
            let input = units::Input::new(Quantity::Speed).width(56.0);
            if input.ui(ui, name, &mut v).changed() && v > 0.0 {
                l.value = v;
            }
            ui.label(unit);
            return;
        }
        let text = match tapes::speed_param(&l.param, p) {
            None => tr!("Not read from a vehicle").into(),
            Some((_, v)) => {
                let speed = format!("{} m/s", trimmed(v, 2));
                if v <= 0.0 { format!("{speed} {none}") } else { speed }
            }
        };
        ui.label(muted(ui, &text));
    });
}

fn target(ui: &mut Ui, reset: &str, pick: fn(&mut Targets) -> &mut Target) {
    let saved = TARGETS.get();
    let mut all = saved;
    let t = pick(&mut all);
    ui.label(muted(
        ui,
        tr!("What the autopilot is flying to: a green bar from the current value, and a marker at the target."),
    ));
    ui.horizontal(|ui| {
        named(ui, 70.0, tr!("target marker" => "Marker"));
        ui.add_enabled_ui(t.show_marker, |ui| {
            let name = |s| {
                if s == Shape::Tick {
                    tr!("target marker shape" => "Tick")
                } else {
                    tr!("target marker shape" => "Chevron")
                }
            };
            ComboBox::from_id_salt("shape").selected_text(name(t.shape)).width(100.0).show_ui(ui, |ui| {
                for s in [Shape::Tick, Shape::Chevron] {
                    ui.selectable_value(&mut t.shape, s, name(s));
                }
            });
        });
    });
    ui.checkbox(&mut t.show_marker, tr!("Show marker"));
    px(ui, tr!("Marker size"), t.show_marker, &mut t.size, MARKERS);
    ui.checkbox(&mut t.show_bar, tr!("Show bar"));
    px(ui, tr!("Bar width"), t.show_bar, &mut t.width, WIDTHS);
    let usual = *pick(&mut Targets::default());
    if ui.add_enabled(*t != usual, wide(ui, reset)).clicked() {
        *t = usual;
    }
    if all != saved {
        TARGETS.set(&all);
    }
}

fn swatch(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    ui.painter().rect(r, 0.0, color, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Inside);
}

fn wrong(ui: &mut Ui, text: &str) {
    let color = theme::of(ui.ctx()).danger;
    ui.label(RichText::new(text).size(12.0).color(color));
}

/// The angles as typed, until all three can be used.
#[derive(Default)]
pub struct Angles {
    /// Red, yellow, green.
    typed: [Option<String>; 3],
    error: Option<String>,
}

impl Angles {
    const NAMES: [Msg; 3] = [msg!("Red"), msg!("Yellow"), msg!("Green")];

    /// What the boxes say together: red 13 while yellow is still 15.6 waits for a lower yellow.
    fn read(&self, saved: &Zones) -> Result<Zones, String> {
        let now = [saved.red, saved.yellow, saved.green];
        let mut n = now;
        for ((n, typed), name) in n.iter_mut().zip(&self.typed).zip(Self::NAMES) {
            if let Some(s) = typed {
                *n = units::parse_number(s).ok_or_else(|| tr!("{name}: enter a number of degrees.", name = name.tr()))?;
            }
        }
        let [red, yellow, green] = n;
        let z = Zones { green, yellow, red };
        if z.go_up() {
            Ok(z)
        } else if yellow <= green {
            Err(tr!("Yellow ({yellow}°) must be above green ({green}°).", yellow, green))
        } else {
            Err(tr!("Red ({red}°) must be above yellow ({yellow}°).", red, yellow))
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let saved = ZONES.get();
        ui.label(muted(
            ui,
            tr!("Where each color starts on the AOA gauge. Defaults are Mission Planner's (green 0°, yellow 15.6°, red 25°)."),
        ));
        let rows = [
            (
                tr!("Red from"),
                0xff0000,
                saved.red,
                tr!("The critical angle of attack: red at and above it (the gauge's caption turns red too)"),
            ),
            (tr!("Yellow from"), 0xffff00, saved.yellow, tr!("Yellow from this angle up to red")),
            (
                tr!("Green from"),
                0x008000,
                saved.green,
                tr!("Green from this angle up to yellow; blue below it"),
            ),
        ];
        let mut done = false;
        for ((name, color, uses, hint), typed) in rows.into_iter().zip(&mut self.typed) {
            ui.horizontal(|ui| {
                swatch(ui, super::super::pen::hex(color));
                named(ui, 82.0, name).on_hover_text(hint);
                let mut text = typed.clone().unwrap_or_else(|| uses.to_string());
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(48.0)).on_hover_text(hint);
                if r.changed() {
                    *typed = Some(text);
                }
                if r.lost_focus() {
                    if ui.input(|i| i.key_pressed(K::Escape)) {
                        *typed = None;
                    }
                    done = true;
                }
                ui.label("°");
                if self.error.is_some() && typed.is_some() {
                    wrong(ui, &tr!("uses {uses}°", uses));
                }
            });
        }
        ui.horizontal(|ui| {
            swatch(ui, super::super::pen::hex(0x0000ff));
            named(ui, 82.0, tr!("Blue below"));
            ui.label(format!("{}°", saved.green));
        });
        if done {
            match self.read(&saved) {
                Ok(z) => {
                    if z != saved {
                        ZONES.set(&z);
                    }
                    *self = Self::default();
                }
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(e) = &self.error {
            wrong(ui, e);
        }
        let hint = tr!("Back to Mission Planner's angles (0°, 15.6°, 25°)");
        let r = ui.add_enabled(saved != Zones::default(), wide(ui, tr!("Default angles")));
        if r.on_hover_text(hint).clicked() {
            ZONES.reset();
            *self = Self::default();
        }
    }
}

/// The horizon's colors, or a picture for it.
#[derive(Default)]
pub struct Horizons {
    /// The picture chosen, once it is read.
    read: Arc<Mutex<Option<Result<Picture, String>>>>,
    error: Option<String>,
}

impl Horizons {
    pub fn ui(&mut self, ui: &mut Ui) {
        let saved = HORIZON.get();
        let mut h = saved.clone();
        let read = self.read.lock().unwrap_or_else(PoisonError::into_inner).take();
        match read {
            Some(Ok(p)) => h.image = Some(p),
            Some(Err(e)) => self.error = Some(e),
            None => {}
        }
        for (name, c) in [
            (tr!("Sky (top)"), &mut h.sky_top),
            (tr!("Sky (horizon)"), &mut h.sky_bottom),
            (tr!("Ground (horizon)"), &mut h.ground_top),
            (tr!("Ground (bottom)"), &mut h.ground_bottom),
        ] {
            ui.horizontal(|ui| {
                color_edit_button_srgba(ui, c, Alpha::Opaque);
                ui.label(name);
            });
        }
        ui.horizontal(|ui| {
            ui.add_enabled_ui(h.show_horizon_line, |ui| color_edit_button_srgba(ui, &mut h.horizon_line, Alpha::Opaque));
            ui.checkbox(&mut h.show_horizon_line, tr!("Horizon line"));
        });
        let plain = h.plain();
        let default = ui.add_enabled(h != plain, wide(ui, tr!("Default colors")));
        if default.on_hover_text(tr!("Back to the default colors")).clicked() {
            h = plain;
        }
        ui.add_space(4.0);
        ui.label(RichText::new(tr!("Background image")).font(theme::semibold(13.0)));
        ui.label(muted(
            ui,
            tr!("A .png or .jpg used instead of the colors: its middle is the horizon (sky above, ground below). It rolls and pitches with the vehicle; the pitch ladder and all HUD elements are drawn on top."),
        ));
        if let Some(t) = h.image.as_ref().and_then(|p| p.texture(ui.ctx())) {
            let most = vec2(ui.available_width(), 110.0);
            ui.add(egui::Image::new(&t).max_size(most).maintain_aspect_ratio(true));
        }
        ui.horizontal(|ui| {
            if ui.button(if h.image.is_some() { tr!("Change image…") } else { tr!("Upload image…") }).clicked() {
                self.error = None;
                self.choose(ui.ctx());
            }
            if h.image.is_some() && ui.button(tr!("Remove image")).clicked() {
                h.image = None;
            }
        });
        if let Some(e) = &self.error {
            wrong(ui, e);
        }
        if h != saved {
            HORIZON.set(&h);
        }
    }

    fn choose(&mut self, ctx: &egui::Context) {
        let (to, ctx) = (self.read.clone(), ctx.clone());
        let ask = FileDialog::new()
            .add_filter(mcs_ui::bidi::unmarked(tr!("Images")), &["png", "jpg", "jpeg"])
            .open();
        let started = ask.then("horizon image", move |path| {
            let Some(path) = path else { return };
            let read = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| Picture::from_file(&b));
            *to.lock().unwrap_or_else(PoisonError::into_inner) = Some(read);
            ctx.request_repaint();
        });
        if let Err(e) = started {
            self.error = Some(e.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_wait_until_they_go_up() {
        let saved = Zones::default();
        let mut a = Angles::default();
        a.typed[0] = Some("13".into());
        assert_eq!(a.read(&saved), Err("Red (13°) must be above yellow (15.6°).".into()));
        a.typed[1] = Some("9,5".into());
        assert_eq!(a.read(&saved).map(|z| (z.red, z.yellow, z.green)), Ok((13.0, 9.5, 0.0)));
        a.typed[2] = Some("x".into());
        assert_eq!(a.read(&saved), Err("Green: enter a number of degrees.".into()));
    }
}
