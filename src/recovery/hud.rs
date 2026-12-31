//! The recovery page's HUD: the default one's look and places, in plain lines and text. Not the real
//! one (`mcs-hud`): what the user put on that may be what failed.

use eframe::egui::{Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use mcs_hud::readouts;
use mcs_ui::{theme, tr, units};
use mcs_vehicle::vehicle::VehicleState;

/// Drawn in 200 × 150 units that fill the panel. Units for a degree of pitch.
const PPD: f32 = 2.6;
const BANK: [f32; 11] = [-60.0, -45.0, -30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0, 45.0, 60.0];
const RED: Color32 = Color32::from_rgb(0xff, 0x20, 0x20);

pub fn ui(ui: &mut Ui, v: Option<&VehicleState>) {
    let rect = ui.available_rect_before_wrap();
    let p = ui.painter_at(rect);
    let k = (rect.width() / 200.0).max(rect.height() / 150.0);
    // Right wing down and nose up are positive.
    match v.map(|v| (v.roll, v.pitch)).filter(|(r, p)| r.is_finite() && p.is_finite()) {
        Some((roll, pitch)) => attitude(&p, rect, k, roll, pitch),
        // Not level: that would look like a value.
        None => {
            p.rect_filled(rect, 0.0, Color32::from_gray(0x30));
            let at = rect.center() - vec2(0.0, 24.0);
            p.text(at, Align2::CENTER_CENTER, tr!("Attitude unknown"), theme::semibold(17.0), Color32::WHITE);
        }
    }
    values(ui, &p, rect, v);
}

/// The horizon, the pitch ladder and the bank marks.
fn attitude(p: &Painter, rect: Rect, k: f32, roll: f32, pitch: f32) {
    let (sin, cos) = (-roll).to_radians().sin_cos();
    // Turned with the horizon, and moved with it.
    let turned = |x: f32, y: f32| rect.center() + vec2(x * cos - y * sin, x * sin + y * cos) * k;
    let moved = |x: f32, y: f32| turned(x, y + pitch * PPD);
    let still = |x: f32, y: f32| rect.center() + vec2(x, y) * k;
    let white = |w: f32| Stroke::new((w * k).max(1.0), Color32::WHITE);

    let band = |top: (f32, u32), bottom: (f32, u32)| {
        let color = |c: u32| {
            let [_, r, g, b] = c.to_be_bytes();
            Color32::from_rgb(r, g, b)
        };
        let mut m = Mesh::default();
        for (y, c) in [top, bottom] {
            for x in [-500.0, 500.0] {
                m.colored_vertex(moved(x, y), color(c));
            }
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        p.add(Shape::mesh(m));
    };
    band((-700.0, 0x0f_4fb0), (-125.0, 0x0f_4fb0));
    band((-125.0, 0x0f_4fb0), (0.0, 0x6f_b4ff));
    band((0.0, 0x9a_6a2c), (150.0, 0x4a_3010));
    band((150.0, 0x4a_3010), (700.0, 0x4a_3010));
    p.line_segment([moved(-500.0, 0.0), moved(500.0, 0.0)], white(0.8));
    for d in (-60..=60).step_by(10).filter(|d| *d != 0) {
        let y = -(d as f32) * PPD;
        p.line_segment([moved(-16.0, y), moved(16.0, y)], white(0.7));
        p.text(
            moved(21.0, y),
            Align2::CENTER_CENTER,
            d,
            FontId::proportional((4.5 * k).round().max(9.0)),
            Color32::WHITE,
        );
    }

    let on_arc = |deg: f32, r: f32| {
        let (s, c) = deg.to_radians().sin_cos();
        turned(r * s, -r * c)
    };
    p.line((-12..=12).map(|i| on_arc(i as f32 * 5.0, 52.0)).collect(), white(0.7));
    for a in BANK {
        p.line_segment([on_arc(a, 52.0), on_arc(a, 55.0)], white(0.7));
    }
    let pointer = vec![still(0.0, -51.0), still(-2.5, -46.5), still(2.5, -46.5)];
    p.add(Shape::convex_polygon(pointer, RED, Stroke::NONE));
    let plane = [(-24.0, 0.0), (-9.0, 0.0), (-4.5, 4.5), (0.0, 0.0), (4.5, 4.5), (9.0, 0.0), (24.0, 0.0)];
    p.line(plane.iter().map(|(x, y)| still(*x, *y)).collect(), Stroke::new(1.4 * k, RED));
}

fn values(ui: &Ui, p: &Painter, rect: Rect, v: Option<&VehicleState>) {
    let u = units::of(ui.ctx());
    let show = |id: &str| readouts::text(id, v, &u);
    let words = |at: Pos2, side: Align2, text: String, size: f32, color: Color32| {
        // Readable on the sky and on the ground.
        for d in [Vec2::splat(1.0), Vec2::splat(-1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0)] {
            p.text(at + d, side, &text, theme::semibold(size), Color32::from_black_alpha(160));
        }
        p.text(at, side, text, theme::semibold(size), color)
    };
    let boxed = |at: Pos2, side: Align2, text: String| {
        let g = p.layout_no_wrap(text, theme::semibold(17.0), Color32::WHITE);
        let r = side.anchor_size(at, g.size() + vec2(16.0, 4.0));
        p.rect(r, 0.0, Color32::BLACK, Stroke::new(1.0, Color32::WHITE), eframe::egui::StrokeKind::Inside);
        p.galley(r.min + vec2(8.0, 2.0), g, Color32::WHITE);
    };
    boxed(pos2(rect.center().x, rect.top() + 6.0), Align2::CENTER_TOP, show("heading"));
    boxed(rect.left_center(), Align2::LEFT_CENTER, show("groundspeed"));
    boxed(rect.right_center(), Align2::RIGHT_CENTER, show("altRel"));

    corner(rect, Align2::LEFT_BOTTOM, |at, side, i| match i {
        0 => words(
            at,
            side,
            format!("{} {} {}", show("batteryVoltage"), show("batteryCurrent"), show("batteryRemaining")),
            13.0,
            Color32::WHITE,
        ),
        1 => words(at, side, format!("GS {}", show("groundspeed")), 13.0, Color32::WHITE),
        _ => words(at, side, format!("AS {}", show("airspeed")), 13.0, Color32::WHITE),
    });
    corner(rect, Align2::RIGHT_BOTTOM, |at, side, i| match i {
        0 => words(at, side, show("linkQuality"), 13.0, Color32::WHITE),
        1 => words(at, side, format!("GPS {} {}", show("gpsFix"), show("gpsSats")), 13.0, Color32::WHITE),
        _ => words(at, side, v.map_or("--".into(), |v| v.mode_name.clone()), 18.0, Color32::WHITE),
    });
    if let Some(v) = v {
        let (text, color) = if v.armed {
            (tr!("ARMED"), Color32::from_rgb(0xff, 0x5a, 0x5a))
        } else {
            (tr!("DISARMED"), Color32::WHITE)
        };
        words(rect.left_top() + vec2(8.0, 6.0), Align2::LEFT_TOP, text.into(), 18.0, color);
    }
}

/// Three lines, from the bottom up.
fn corner(rect: Rect, side: Align2, mut line: impl FnMut(Pos2, Align2, usize) -> Rect) {
    let mut at = side.pos_in_rect(&rect.shrink2(vec2(8.0, 6.0)));
    for i in 0..3 {
        at.y = line(at, side, i).top() - 1.0;
    }
}
