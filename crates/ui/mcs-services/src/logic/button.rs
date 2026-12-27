//! A user's button or switch as it is pressed, wherever it is (src/logic/ControlButton.tsx). It
//! asks first, in the style chosen for it, only when what it is about to do sends something to the
//! vehicle; the vehicle's answer shows on it for a few seconds. It never changes size.

use mcs_ui::tr;
use std::sync::Arc;
use std::time::Duration;

use egui::{self, Align2, Color32, FontId, Galley, Id, Rect, Stroke, TextStyle, Ui, Vec2, pos2, vec2};
use mcs_logic::catalog;
use mcs_logic::model::{ControlType, LogicControl, PressConfirm};
use mcs_vehicle::vehicle::VehicleState;

use super::link::Link;
use super::model::named;
use mcs_ui::confirm::{Confirm, How};
use mcs_ui::theme;

const ON: Color32 = Color32::from_rgb(0x30, 0xd1, 0x58);

/// Black or white, whichever has more contrast on `c` (WCAG relative luminance).
pub fn text_on(c: Color32) -> Color32 {
    let linear = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let light = 0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b());
    if (light + 0.05) / 0.05 > 1.05 / (light + 0.05) {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

fn how(c: &LogicControl) -> Option<How> {
    match c.confirm {
        PressConfirm::Double => Some(How::Twice),
        PressConfirm::Hold => Some(How::Hold(Duration::from_millis(c.hold_ms.into()))),
        PressConfirm::Dialog => Some(How::Dialog),
        PressConfirm::None => None,
    }
}

/// `name` in the largest type that fits `room` in two lines, broken only between words.
fn fitted(ui: &Ui, name: &str, room: f32, color: Color32) -> Arc<Galley> {
    let mut size = 16.0;
    loop {
        let font = || theme::semibold(size);
        let whole = |w: &str| ui.painter().layout_no_wrap(w.into(), font(), color).size().x <= room;
        let g = ui.painter().layout(name.into(), font(), color, room);
        if size <= 10.0 || (g.rows.len() <= 2 && name.split_whitespace().all(whole)) {
            return g;
        }
        size -= 0.5;
    }
}

pub fn ui(ui: &mut Ui, link: &Link, c: &LogicControl, size: Vec2, v: Option<&VehicleState>) {
    draw(ui, link, c, size, v, None);
}

/// The size at which `text` fills a tile in one line.
fn one_line(ui: &Ui, text: &str, font: fn(f32) -> FontId, tile: Vec2) -> f32 {
    mcs_ui::draw::fitted_size(ui, text, font, tile - vec2(8.0, 2.0), 8.0)
}

/// As a tile of the Actions tab: its name in one line, as large as fits, like the tiles round it.
pub fn tile(ui: &mut Ui, link: &Link, c: &LogicControl, size: Vec2, v: &VehicleState) {
    let font = one_line(ui, named(&c.name), theme::semibold, size);
    // Its question starts from the same size.
    ui.style_mut().text_styles.insert(TextStyle::Button, theme::bold(font));
    draw(ui, link, c, size, Some(v), Some(font));
}

fn draw(ui: &mut Ui, link: &Link, c: &LogicControl, size: Vec2, v: Option<&VehicleState>, line: Option<f32>) {
    let t = theme::of(ui.ctx());
    let (is_switch, on) = (c.kind == ControlType::Switch, link.is_on(&c.id));
    let own = c.color.as_deref().and_then(theme::from_hex);
    let (mut fill, mut border) = (own.unwrap_or(t.bg_raised), t.border);
    let mut text = own.map_or(t.text, text_on);
    if is_switch && on && line.is_some() {
        (fill, border) = (own.unwrap_or(t.accent_dim), t.accent);
    } else if is_switch && on {
        border = ON;
        if own.is_none() {
            (fill, text) = (Color32::from_rgb(0x1f, 0x4a, 0x2a), Color32::from_rgb(0xe4, 0xe6, 0xe8));
        }
    } else if !is_switch && link.is_pressed(&c.id) {
        (fill, text) = (t.accent, Color32::BLACK);
    }
    let outcome = link.outcome(&c.id, ui.ctx());
    // What this press would run.
    let next = if is_switch && on { &c.off_actions } else { &c.actions };
    let how = how(c).filter(|_| next.iter().any(|a| catalog::action(a.kind).vehicle));
    let locked = !c.allow_armed && v.is_some_and(|v| v.connected && v.armed);
    let busy = outcome.as_ref().is_some_and(super::link::Outcome::is_busy);
    let hint = match (&outcome, is_switch) {
        _ if locked => tr!("Works only while the vehicle is disarmed (SETTINGS › Buttons & Switches)").into(),
        (Some(o), _) if !o.all.is_empty() => o.all.clone(),
        (_, false) => named(&c.name).to_string(),
        _ if on => tr!("{name}: ON, click to turn off", name = named(&c.name)),
        _ => tr!("{name}: OFF, click to turn on", name = named(&c.name)),
    };
    let question = match (is_switch, on) {
        (false, _) => tr!("{name}?", name = named(&c.name)),
        (_, true) => tr!("Turn off?").into(),
        _ => tr!("Turn on?").into(),
    };
    let place = ui.scope_id().with(("control", &c.id));
    // Another vehicle, or a switch turned meanwhile, is another question.
    let id = Id::unique((place, on, v.map(|v| v.sysid)));
    let start = ui.next_widget_position();
    let r = ui.allocate_ui(size, |ui| {
        ui.add_enabled_ui(!locked && !busy, |ui| match how {
            Some(how) => {
                let label = match (is_switch, on) {
                    (false, _) => named(&c.name),
                    (_, true) => tr!("Turn off"),
                    _ => tr!("Turn on"),
                };
                let confirm = Confirm {
                    id,
                    label,
                    question: &question,
                    how,
                    fill,
                    border,
                    size,
                };
                confirm.ui(ui, &hint)
            }
            None => {
                let b = egui::Button::new("").fill(fill).stroke(Stroke::new(1.0, border));
                ui.add_sized(size, b).on_hover_text(&hint).on_disabled_hover_text(&hint).clicked()
            }
        })
        .inner
    });
    if r.inner {
        link.operate(c);
    }
    if how.is_some() && Confirm::is_asking(ui.ctx(), id) {
        return;
    }
    let rect = if r.response.rect.size().x > 0.0 {
        r.response.rect
    } else {
        Rect::from_min_size(start, size)
    };
    let hovered = ui.rect_contains_pointer(rect) && !locked && !busy;
    face(ui, rect, c, outcome.as_ref(), on, fill, text, locked, hovered, line);
}

#[expect(clippy::too_many_arguments, reason = "one drawing, split off for its length")]
fn face(
    ui: &Ui,
    rect: Rect,
    c: &LogicControl,
    o: Option<&super::link::Outcome>,
    on: bool,
    fill: Color32,
    text: Color32,
    locked: bool,
    hovered: bool,
    line: Option<f32>,
) {
    let t = theme::of(ui.ctx());
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    // Over the button's own label.
    let inside = rect.shrink(1.5);
    p.rect_filled(inside, 3.0, if o.is_some() { t.bg_raised } else { fill });
    if let Some(o) = o {
        let color = if o.ok { t.accent } else { t.danger };
        let size = line.map_or(11.0, |_| one_line(ui, &o.short, theme::bold, rect.size()));
        let mut job = egui::text::LayoutJob::simple_singleline(o.short.clone(), theme::bold(size), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 8.0);
        let g = p.layout_job(job);
        p.galley(rect.center() - g.size() / 2.0, g, color);
        return;
    }
    if hovered {
        p.rect_filled(inside, 3.0, t.hover());
    }
    let text = if locked { text.gamma_multiply(0.5) } else { text };
    if let Some(size) = line {
        let mut job = egui::text::LayoutJob::simple_singleline(named(&c.name).into(), theme::semibold(size), text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 8.0);
        let g = p.layout_job(job);
        p.galley(rect.center() - g.size() / 2.0, g, text);
        return;
    }
    let g = fitted(ui, named(&c.name), rect.width() - 14.0, text);
    if c.kind == ControlType::Button {
        // Centered line by line.
        let top = rect.center().y - g.size().y / 2.0;
        for row in &g.rows {
            let line = p.layout_no_wrap(row.text().trim().into(), row_font(&g), text);
            p.galley(pos2(rect.center().x - line.size().x / 2.0, top + row.pos.y), line, text);
        }
        return;
    }
    let height = g.size().y + 14.0;
    let at = pos2(rect.left() + 7.0, rect.center().y - height / 2.0);
    let below = at.y + g.size().y + 8.0;
    p.galley(at, g, text);
    let led = pos2(at.x + 4.0, below);
    if on {
        p.circle_filled(led, 6.0, ON.gamma_multiply(0.35));
    }
    p.circle_filled(led, 4.0, if on { ON } else { t.led_off });
    let state = match (on, c.color.is_some()) {
        (_, true) => text,
        (true, _) => Color32::from_rgb(0xb8, 0xf5, 0xc4),
        _ => t.text_muted,
    };
    p.text(
        led + vec2(9.0, 0.0),
        Align2::LEFT_CENTER,
        if on {
            tr!("a logic switch's state" => "ON")
        } else {
            tr!("a logic switch's state" => "OFF")
        },
        theme::semibold(10.0),
        state,
    );
}

fn row_font(g: &Galley) -> FontId {
    g.job.sections.first().map_or_else(|| theme::semibold(10.0), |s| s.format.font_id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_reads_on_every_color() {
        let on = |c| text_on(theme::from_hex(c).unwrap());
        assert_eq!(
            [on("#ffe14d"), on("#c084fc"), on("#6a2020"), on("#30343a")],
            [Color32::BLACK, Color32::BLACK, Color32::WHITE, Color32::WHITE]
        );
    }
}
