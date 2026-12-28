//! The setup screens' frame (src/shell/SetupScreen.tsx), for SETTINGS (this program) and VEHICLE
//! (the aircraft): pages in named groups on the left, the chosen one on the right, Find over them.
//!
//! To add a page to SETTINGS: write its body (a struct with what it keeps while the program runs,
//! or a closure), implementing [`Body`], and add one `page(..)` line to its group in
//! `settings_ui::groups`. Saved things belong in `settings::Key`s.
//!
//! ```ignore
//! page("adsb", msg!("ADS-B traffic"), msg!("Aircraft on the Flight Map: …"), AdsbPage::default()).find("words"),
//! ```
//!
//! Another screen makes its own [`SetupScreen`] with its groups. For the look of what is on a
//! page: [`section`], [`note`], [`check`], [`choice`], [`status`].

use mcs_ui::i18n::Msg;
use mcs_ui::tr;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

use egui::{self, Align, Color32, CornerRadius, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use mcs_vehicle::hub::Snapshot;
use mcs_vehicle::vehicle::VehicleState;

use crate::Commands;
use crate::messages::Messages;
use crate::params::{Params, View};
use mcs_platform::settings::Key;
use mcs_ui::theme;
use mcs_ui::toast;
use mcs_ui::tries::{Tries, in_its_place, restarted};

/// What a program lends its pages beyond what all have, by its own types: MCS lends SETTINGS its
/// services and its dock. VEHICLE's pages get `()`: nothing.
pub trait Lends: 'static {
    type Services;
    type Dock;
}

impl Lends for () {
    type Services = ();
    type Dock = ();
}

/// What a page may use. Add to it what your pages need (the app's lib.rs fills it in).
pub struct Cx<'a, L: Lends = ()> {
    pub commands: &'a Commands,
    pub snapshot: Option<&'a Snapshot>,
    /// The selected vehicle.
    pub vehicle: Option<&'a VehicleState>,
    /// None where nothing is lent.
    pub services: Option<&'a mut L::Services>,
    /// The screens and panels, to read.
    pub dock: Option<&'a L::Dock>,
    pub messages: &'a Messages,
    pub params: &'a Params,
    /// The parameters as they are now.
    pub p: &'a View,
    /// The ids of VEHICLE's pages: a link to one that isn't there is not shown.
    pub pages: &'a [&'static str],
    /// Set it to an id to go to that VEHICLE page.
    pub open: Option<&'static str>,
}

impl<L: Lends> Cx<'_, L> {
    /// What every page gets, without what is lent.
    pub fn plain(&self) -> Cx<'_> {
        Cx {
            commands: self.commands,
            snapshot: self.snapshot,
            vehicle: self.vehicle,
            services: None,
            dock: None,
            messages: self.messages,
            params: self.params,
            p: self.p,
            pages: self.pages,
            open: None,
        }
    }
}

impl<'a> Cx<'a> {
    /// The same, and what the program lends.
    pub fn lend<L: Lends>(self, services: &'a mut L::Services, dock: &'a L::Dock) -> Cx<'a, L> {
        Cx {
            commands: self.commands,
            snapshot: self.snapshot,
            vehicle: self.vehicle,
            services: Some(services),
            dock: Some(dock),
            messages: self.messages,
            params: self.params,
            p: self.p,
            pages: self.pages,
            open: self.open,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Level {
    Ok,
    Warn,
    Off,
}

pub trait Body<L: Lends = ()> {
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_, L>);

    /// A mark beside the page's name, and what it says (VEHICLE: set up or not).
    fn status(&self, _cx: &Cx<'_, L>) -> Option<(Level, String)> {
        None
    }

    /// The page scrolls (else it lays itself out in the room there is).
    fn scrolls(&self) -> bool {
        true
    }
}

impl<L: Lends, F: FnMut(&mut Ui, &mut Cx<'_, L>)> Body<L> for F {
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_, L>) {
        self(ui, cx);
    }
}

pub struct Page<L: Lends = ()> {
    pub id: &'static str,
    label: Msg,
    description: Msg,
    keywords: &'static str,
    body: Box<dyn Body<L>>,
}

/// `id`: what is saved, and what others open the page by.
pub fn page<L: Lends>(id: &'static str, label: Msg, description: Msg, body: impl Body<L> + 'static) -> Page<L> {
    Page {
        id,
        label,
        description,
        keywords: "",
        body: Box::new(body),
    }
}

impl<L: Lends> Page<L> {
    /// More words Find looks for.
    #[must_use]
    pub fn find(mut self, words: &'static str) -> Self {
        self.keywords = words;
        self
    }
}

pub struct Group<L: Lends = ()> {
    pub label: Msg,
    pub pages: Vec<Page<L>>,
}

pub struct SetupScreen<L: Lends = ()> {
    title: Msg,
    /// What the screen changes, always the same.
    subject: Msg,
    /// Or as it is now.
    pub subject_now: String,
    /// Its color, so the two screens aren't mistaken for each other.
    color: fn(&theme::Theme) -> Color32,
    /// The chosen page's id.
    current: Key<String>,
    pub groups: Vec<Group<L>>,
    find: String,
    /// Pages that broke: tried again by themselves, or when opened again.
    failed: Tries<&'static str>,
}

/// 0 best; None: not found. Every word is somewhere, the name before the rest.
fn rank<L: Lends>(p: &Page<L>, group: &str, find: &str) -> Option<usize> {
    let (label, find) = (p.label.tr().to_lowercase(), find.trim().to_lowercase());
    let rest = format!("{group} {} {} {}", p.description.tr(), p.keywords, p.label.english()).to_lowercase();
    if label.starts_with(&find) {
        return Some(0);
    }
    let words: Vec<&str> = find.split_whitespace().collect();
    if words.iter().all(|w| label.contains(w)) {
        return Some(1);
    }
    words.iter().all(|w| label.contains(w) || rest.contains(w)).then_some(2)
}

impl<L: Lends> SetupScreen<L> {
    pub fn new(title: Msg, subject: Msg, color: fn(&theme::Theme) -> Color32, current: Key<String>, groups: Vec<Group<L>>) -> Self {
        Self {
            title,
            subject,
            subject_now: String::new(),
            color,
            current,
            groups: groups.into_iter().filter(|g| !g.pages.is_empty()).collect(),
            find: String::new(),
            failed: Tries::default(),
        }
    }

    pub fn ids(&self) -> Vec<&'static str> {
        self.groups.iter().flat_map(|g| &g.pages).map(|p| p.id).collect()
    }

    /// Nothing happens for a page that this MCS doesn't have (a browser).
    pub fn open(&mut self, id: &str) {
        if !self.ids().contains(&id) {
            return;
        }
        self.current.set(&id.into());
        self.failed.retain(|f| *f != id);
        self.find.clear();
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_, L>) {
        const NAV: f32 = 210.0;
        let t = theme::of(ui.ctx());
        let color = (self.color)(&t);
        let all = ui.available_rect_before_wrap();
        ui.painter().rect_filled(all, 0.0, t.bg);
        let (nav, main) = all.split_left_right_at_x(all.left() + NAV);
        ui.painter().rect_filled(nav, 0.0, t.bg_panel);
        ui.painter().rect_filled(nav.with_max_y(nav.top() + 3.0), 0.0, color);
        ui.painter().vline(nav.right() - 0.5, nav.y_range(), Stroke::new(1.0, t.border));
        let current = self.current.get();
        let ids = || self.groups.iter().flat_map(|g| &g.pages).map(|p| p.id);
        let Some(current) = ids().find(|id| *id == current).or_else(|| ids().next()) else {
            return;
        };
        let nav = nav.with_min_y(nav.top() + 3.0).with_max_x(nav.right() - 1.0);
        let chosen = ui.scope_builder(UiBuilder::new().max_rect(nav), |ui| self.nav(ui, cx, current, color)).inner;
        if let Some(id) = chosen {
            self.open(id);
        }
        let main = UiBuilder::new().max_rect(main).id_salt(current);
        ui.scope_builder(main, |ui| self.page(ui, cx, current));
    }

    fn nav(&mut self, ui: &mut Ui, cx: &Cx<'_, L>, current: &'static str, color: Color32) -> Option<&'static str> {
        let t = theme::of(ui.ctx());
        let mut chosen = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut enter = false;
        egui::Frame::new().inner_margin(Margin::symmetric(8, 8)).show(ui, |ui| {
            ui.label(RichText::new(self.title.tr().to_uppercase()).font(theme::bold(11.0)).color(color));
            let subject = if self.subject_now.is_empty() { self.subject.tr() } else { &self.subject_now };
            ui.label(RichText::new(subject).size(11.0).color(t.text_muted));
            ui.add_space(6.0);
            let field = egui::TextEdit::singleline(&mut self.find).hint_text(tr!("Find a page…"));
            let r = ui.add_sized([ui.available_width(), 24.0], field);
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.find.clear();
            }
        });
        let line = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), line - 0.5, Stroke::new(1.0, t.border));
        egui::ScrollArea::vertical().id_salt("pages").auto_shrink(false).show(ui, |ui| {
            if self.find.trim().is_empty() {
                for g in &self.groups {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                    ui.painter().rect_filled(r, 0.0, t.bg_bar);
                    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, t.border));
                    let at = pos2(r.left() + 14.0, r.center().y);
                    ui.painter()
                        .text(at, egui::Align2::LEFT_CENTER, g.label.tr().to_uppercase(), theme::bold(11.0), t.text);
                    ui.add_space(3.0);
                    for p in &g.pages {
                        if row(ui, p, cx, p.id == current, color) {
                            chosen = Some(p.id);
                        }
                    }
                    ui.add_space(5.0);
                }
                return;
            }
            let pages = self.groups.iter().flat_map(|g| g.pages.iter().map(move |p| (p, g.label.tr())));
            let mut hits: Vec<_> = pages.filter_map(|(p, g)| Some((rank(p, g, &self.find)?, p))).collect();
            hits.sort_by_key(|h| h.0);
            ui.add_space(4.0);
            for (_, p) in &hits {
                if row(ui, p, cx, p.id == current, color) {
                    chosen = Some(p.id);
                }
            }
            match hits.first() {
                Some((_, best)) if enter => chosen = Some(best.id),
                None => {
                    ui.weak(format!("  {}", tr!("No page matches.")));
                }
                _ => {}
            }
        });
        chosen
    }

    fn page(&mut self, ui: &mut Ui, cx: &mut Cx<'_, L>, current: &'static str) {
        let t = theme::of(ui.ctx());
        let Some(p) = self.groups.iter_mut().flat_map(|g| &mut g.pages).find(|p| p.id == current) else {
            return;
        };
        egui::Frame::new().inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.label(RichText::new(p.label.tr()).font(theme::bold(15.0)));
                ui.label(RichText::new(p.description.tr()).size(12.0).color(t.text_muted));
                if let Some((level, text)) = p.body.status(cx) {
                    status(ui, level, &text);
                }
            });
        });
        let line = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), line - 0.5, Stroke::new(1.0, t.border));
        let (name, frame) = (tr!("The {name} page", name = p.label.tr()), ui.ctx().cumulative_frame_nr());
        if !self.failed.may_run(&current, Instant::now(), frame) {
            if in_its_place(ui, &name, self.failed.is_off(&current)) {
                self.failed.forget(&current);
                ui.ctx().request_repaint();
            }
            return;
        }
        let scrolls = p.body.scrolls();
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            let frame = egui::Frame::new().inner_margin(if scrolls { Margin::symmetric(20, 14) } else { Margin::ZERO });
            if !scrolls {
                frame.show(ui, |ui| p.body.ui(ui, cx));
                return;
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                frame.show(ui, |ui| {
                    ui.set_max_width(860.0);
                    p.body.ui(ui, cx);
                });
            });
        }));
        if drawn.is_err() {
            log::error!("the {current} page panicked");
            egui::Popup::close_all(ui.ctx());
            if let Some(wait) = self.failed.failed(current, Instant::now(), frame) {
                toast::bad(ui.ctx(), restarted(&name, false, wait));
                ui.ctx().request_repaint_after(wait);
            } else {
                ui.ctx().request_repaint();
            }
        }
    }
}

fn mark(t: &theme::Theme, level: Level) -> (&'static str, Color32) {
    match level {
        Level::Ok => ("✓", t.accent),
        Level::Warn => ("⚠", t.warn),
        Level::Off => ("–", t.text_muted),
    }
}

fn row<L: Lends>(ui: &mut Ui, p: &Page<L>, cx: &Cx<'_, L>, on: bool, color: Color32) -> bool {
    let t = theme::of(ui.ctx());
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::click());
    let status = p.body.status(cx);
    let inner = Rect::from_min_max(rect.min + vec2(8.0, 0.0), rect.max - vec2(8.0, 0.0));
    if on {
        let line = Stroke::new(1.0, color);
        ui.painter()
            .rect(inner, CornerRadius::same(4), color.gamma_multiply(0.14), line, egui::StrokeKind::Inside);
    } else if r.hovered() {
        ui.painter().rect_filled(inner, 4.0, t.hover());
    }
    let middle = inner.center().y;
    let left = egui::Align2::LEFT_CENTER;
    ui.painter()
        .text(pos2(inner.left() + 8.0, middle), left, p.label.tr(), theme::semibold(t.font_size), t.text);
    if let Some((level, _)) = &status {
        let (mark, color) = mark(&t, *level);
        let at = pos2(inner.right() - 8.0, middle);
        ui.painter().text(at, egui::Align2::RIGHT_CENTER, mark, theme::semibold(11.0), color);
    }
    let r = r.on_hover_ui(|ui| {
        ui.set_max_width(320.0);
        ui.label(p.description.tr());
        if let Some((_, text)) = &status {
            ui.label(text);
        }
    });
    r.clicked()
}

/// A part of a page under its heading.
pub fn section<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    section_with(ui, title, |_| {}, body)
}

/// With buttons beside the heading.
pub fn section_with<R>(ui: &mut Ui, title: &str, beside: impl FnOnce(&mut Ui), body: impl FnOnce(&mut Ui) -> R) -> R {
    let r = ui
        .push_id(title, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.label(RichText::new(title).font(theme::bold(14.0)));
                beside(ui);
            });
            ui.add_space(4.0);
            body(ui)
        })
        .inner;
    ui.add_space(24.0);
    r
}

/// A muted explanation.
pub fn note(ui: &mut Ui, text: &str) {
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(640.0));
        let color = theme::of(ui.ctx()).text_muted;
        ui.label(RichText::new(text).size(12.0).color(color));
    });
}

/// A line across the page.
pub fn rule(ui: &mut Ui) {
    let r = ui.available_rect_before_wrap();
    let line = Stroke::new(1.0, theme::of(ui.ctx()).border);
    ui.painter().hline(r.x_range(), r.top() + 0.5, line);
    ui.add_space(6.0);
}

/// A checkbox with a bold name and what it means. True when it was changed.
pub fn check(ui: &mut Ui, on: &mut bool, title: &str, about: &str) -> bool {
    let mut shown = *on;
    let clicked = described(ui, egui::Checkbox::without_text(&mut shown), title, about);
    if clicked {
        *on = !*on;
    }
    clicked
}

/// One of several, as [`check`]. True when it was chosen just now.
pub fn choice(ui: &mut Ui, on: bool, title: &str, about: &str) -> bool {
    described(ui, egui::RadioButton::new(on, ""), title, about) && !on
}

fn described(ui: &mut Ui, mark: impl egui::Widget, title: &str, about: &str) -> bool {
    let muted = theme::of(ui.ctx()).text_muted;
    let clicked = ui
        .with_layout(Layout::left_to_right(Align::Min), |ui| {
            ui.set_max_width(ui.available_width().min(640.0));
            let r = ui.add(mark);
            let text = ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(3.0);
                let size = ui
                    .style()
                    .text_styles
                    .get(&egui::TextStyle::Body)
                    .map_or(theme::of(ui.ctx()).font_size, |f| f.size);
                let name = egui::Label::new(RichText::new(title).font(theme::bold(size))).selectable(false);
                ui.add(name);
                if !about.is_empty() {
                    ui.add(egui::Label::new(RichText::new(about).size(12.0).color(muted)).selectable(false));
                }
            });
            r.clicked() || text.response.interact(Sense::click()).clicked()
        })
        .inner;
    ui.add_space(4.0);
    clicked && ui.is_enabled()
}

/// "✓ …", "⚠ …" in its color.
pub fn status(ui: &mut Ui, level: Level, text: &str) {
    let (mark, color) = mark(&theme::of(ui.ctx()), level);
    ui.label(RichText::new(format!("{mark} {text}")).size(12.0).color(color));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_puts_names_first() {
        let p = |label, about| page("x", Msg::as_is(label), Msg::as_is(about), |_: &mut Ui, _: &mut Cx<'_>| {});
        let (units, other) = (p("Units", "Meters or feet"), p("General", "Units, maps and more").find("coordinates"));
        assert_eq!([rank(&units, "Program", "uni"), rank(&other, "Program", "uni")], [Some(0), Some(2)]);
        assert_eq!(rank(&other, "Program", "coord more"), Some(2));
        assert_eq!(rank(&units, "Program", "coord"), None);
    }
}
