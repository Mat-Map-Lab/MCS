//! Bottom left of the map (src/panels/map/CursorReadout.tsx, baseMap.tsx): the scale, the ground
//! and the position under the mouse, and whose pictures these are.

use mcs_ui::tr;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, Ui, pos2, vec2};
use mcs_map::srtm::Terrain;
use mcs_vehicle::readouts::Quantity;

use crate::camera::Camera;
use crate::heights::HeightSource;
use crate::platform::{Next, Worker};
use crate::tiles::Part;
use crate::{coords, units};

/// Missing terrain is downloaded only from this zoom on: further out the mouse crosses a square of
/// several MB every few hundred pixels.
const FETCH_ZOOM: f64 = 9.0;
const RETRY: Duration = Duration::from_secs(1);

type Place = (f64, f64, bool);

#[derive(Default)]
pub struct Cursor {
    at: Option<(f64, f64)>,
    zoom: f64,
    asked: Option<(Place, Instant)>,
    /// To the thread that looks up the ground, started with the first question.
    ask: Option<(Sender<Place>, Worker)>,
    ground: Arc<Mutex<Option<Terrain>>>,
    /// Where the pictures' credit was drawn last.
    pub credit: Option<Rect>,
    /// Where the tools were drawn last: the lines over the credit go beside them, not under them.
    pub covered: Option<Rect>,
}

/// Whose pictures these are, along the bottom of `rect`; where it was drawn.
pub fn credit_line(ui: &Ui, rect: Rect, credit: &[Part]) -> Rect {
    let back = Color32::from_rgba_unmultiplied(20, 22, 24, 179);
    // Short of what is bottom right (the Terrain overlay's colors).
    let g = ui.painter().layout_job(credit_job(credit, rect.width() - (rect.width() * 0.4).min(170.0)));
    let r = Rect::from_min_size(pos2(rect.left(), rect.bottom() - g.size().y - 4.0), g.size() + vec2(8.0, 4.0));
    ui.painter().rect_filled(r, 0.0, back);
    let (links, link) = credit_links(ui, r, &g, credit);
    if let Some(url) = link {
        links.on_hover_text(url);
    }
    r
}

/// The side of `credit_fold`'s button; the HUD over the pictures leaves it free.
pub const FOLD: f32 = crate::hud::CREDITS;

/// Whose pictures these are, behind an "i" in the bottom left corner of `rect`: a click shows them
/// beside it, another folds them again.
pub fn credit_fold(ui: &Ui, rect: Rect, credit: &[Part]) {
    let id = ui.scope_id().with("credit open");
    let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let button = Rect::from_min_size(rect.left_bottom() - vec2(0.0, FOLD), egui::Vec2::splat(FOLD));
    let r = ui
        .interact(button, id, egui::Sense::click())
        .on_hover_text(tr!("Whose maps and terrain these are"));
    if r.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    // Open, it lies over the HUD's elements: one text at a time.
    let back = Color32::from_rgba_unmultiplied(20, 22, 24, if open { 240 } else { 179 });
    let p = ui.painter();
    if open {
        let g = p.layout_job(credit_job(credit, (rect.width() - FOLD - 8.0).max(40.0)));
        let size = vec2(g.size().x + 8.0, (g.size().y + 4.0).max(FOLD));
        let line = Rect::from_min_size(pos2(button.right(), rect.bottom() - size.y), size);
        p.rect_filled(line.with_min_x(rect.left()), 0.0, back);
        let (links, link) = credit_links(ui, line, &g, credit);
        if let Some(url) = link {
            links.on_hover_text(url);
        }
    } else {
        p.rect_filled(button, 0.0, back);
    }
    let color = if r.hovered() || open { Color32::WHITE } else { CREDIT_TEXT };
    p.circle_stroke(button.center(), 7.0, Stroke::new(1.0, color));
    p.text(button.center(), egui::Align2::CENTER_CENTER, "i", FontId::proportional(11.0), color);
}

const CREDIT_TEXT: Color32 = Color32::from_gray(230);

fn credit_job(credit: &[Part], width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    for (s, link) in credit {
        let mut format = TextFormat::simple(FontId::proportional(10.0), CREDIT_TEXT);
        if !link.is_empty() {
            format.underline = Stroke::new(1.0, CREDIT_TEXT.gamma_multiply(0.6));
        }
        job.append(s, 0.0, format);
    }
    job
}

/// Draws the credit in `r`, its links clickable; the link under the mouse.
fn credit_links(ui: &Ui, r: Rect, g: &Arc<egui::Galley>, credit: &[Part]) -> (egui::Response, Option<&'static str>) {
    let at = r.min + vec2(4.0, 2.0);
    let links = ui.interact(r, ui.scope_id().with("credit"), egui::Sense::click());
    let on = links.hover_pos().filter(|m| m.x <= at.x + g.size().x);
    let link = on.and_then(|m| {
        let mut i: usize = g.cursor_from_pos(m - at).index.into();
        let part = credit.iter().find(|(s, _)| {
            let n = s.chars().count();
            let here = i < n;
            i = i.saturating_sub(n);
            here
        });
        part.map(|p| p.1).filter(|l| !l.is_empty())
    });
    ui.painter().galley(at, g.clone(), CREDIT_TEXT);
    let Some(url) = link else { return (links, None) };
    if links.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    (links.on_hover_cursor(egui::CursorIcon::PointingHand), link)
}

impl Cursor {
    pub fn moved(&mut self, at: (f64, f64), zoom: f64) {
        (self.at, self.zoom) = (Some(at), zoom);
    }

    /// Not on the ground.
    pub fn off(&mut self) {
        self.at = None;
    }

    fn look_up(&mut self, ctx: &egui::Context, heights: &Arc<dyn HeightSource>) -> Option<Terrain> {
        let (lat, lon) = self.at?;
        let place = (lat, lon, self.zoom.round() >= FETCH_ZOOM);
        let found = *self.ground.lock().unwrap_or_else(PoisonError::into_inner);
        let again = found == Some(Terrain::Downloading) && self.asked.is_some_and(|(_, at)| at.elapsed() >= RETRY);
        if again || self.asked.is_none_or(|(p, _)| p != place) {
            self.asked = Some((place, Instant::now()));
            let (ask, worker) = self.ask.get_or_insert_with(|| start(ctx.clone(), heights.clone(), self.ground.clone()));
            // Ended with a failure: another is started for the next question.
            if ask.send(place).is_ok() {
                worker.wake();
            } else {
                self.ask = None;
            }
        }
        if found == Some(Terrain::Downloading) {
            ctx.request_repaint_after(RETRY);
        }
        found
    }

    /// `meters_per_point`: None in 3D, where no one scale holds.
    pub fn ui(&mut self, ui: &mut Ui, rect: Rect, heights: &Arc<dyn HeightSource>, credit: &[Part], meters_per_point: Option<f64>) {
        let ground = self.look_up(ui.ctx(), heights);
        let u = units::of(ui.ctx());
        let text = Color32::from_gray(230);
        let back = Color32::from_rgba_unmultiplied(20, 22, 24, 179);
        let p = ui.painter();

        let r = credit_line(ui, rect, credit);
        self.credit = Some(r);
        let mut bottom = r.top() - 3.0;

        const LINES: f32 = 66.0;
        let covered = self.covered.filter(|c| c.bottom() > bottom - LINES);
        let left = covered.map_or(rect.left(), |c| c.right()) + 8.0;
        let meters = |m: f64| u.format(Quantity::Alt, m, 0);
        let elevation = match (self.at, ground) {
            (None, _) => "—".into(),
            (_, None) => "…".into(),
            (_, Some(Terrain::Height(h))) => tr!("{elevation} AMSL", elevation = meters(h)),
            (_, Some(Terrain::Ocean)) => tr!("{elevation} AMSL (sea)", elevation = meters(0.0)),
            (_, Some(Terrain::Downloading)) => tr!("downloading terrain…").into(),
            (_, Some(Terrain::Offline)) => tr!("no terrain data (offline)").into(),
            (_, Some(Terrain::Missing)) if self.zoom.round() < FETCH_ZOOM => tr!("zoom in for terrain").into(),
            (_, Some(Terrain::Missing)) => tr!("no terrain data").into(),
        };
        let position = self.at.map_or("—, —".into(), |(lat, lon)| u.position(lat, lon, 6));
        let mono = FontId::monospace(11.0);
        for (id, line) in [
            ("cursor position", position),
            ("cursor ground", tr!("map cursor readout: ground elevation" => "Ground {elevation}", elevation)),
        ] {
            let g = p.layout_no_wrap(line, mono.clone(), text);
            let r = Rect::from_min_size(pos2(left, bottom - g.size().y - 4.0), g.size() + vec2(10.0, 4.0));
            p.rect_filled(r, 3.0, back);
            p.galley(r.min + vec2(5.0, 2.0), g, text);
            bottom = r.top() - 3.0;
            let r = ui.interact(r, ui.scope_id().with(id), egui::Sense::hover());
            match self.at {
                Some((lat, lon)) if id == "cursor position" => {
                    r.on_hover_ui(|ui| {
                        ui.label(coords::in_all_formats(lat, lon, 6));
                    });
                }
                Some(_) => {
                    r.on_hover_text(tr!("Ground elevation under the mouse (above mean sea level)."));
                }
                None => {}
            }
        }
        if let Some(m) = meters_per_point {
            scale(p, pos2(left, bottom), m);
        }
    }
}

fn start(ctx: egui::Context, heights: Arc<dyn HeightSource>, ground: Arc<Mutex<Option<Terrain>>>) -> (Sender<Place>, Worker) {
    let (tx, rx) = channel::<Place>();
    let look = move || {
        // Only where the mouse is by now.
        let Some(place) = rx.try_iter().last() else { return Next::Idle };
        let found = heights.ground(place.0, place.1, place.2);
        if ground.lock().unwrap_or_else(PoisonError::into_inner).replace(found) != Some(found) {
            ctx.request_repaint();
        }
        Next::Again
    };
    (tx, Worker::start("cursor-ground", look))
}

/// Meters on the ground per point at the view's center.
pub fn meters_per_point(c: &Camera, ppp: f64) -> f64 {
    const AROUND: f64 = 40_075_016.686;
    let lat = crate::camera::lat_lon([c.x, c.y]).0;
    AROUND * lat.to_radians().cos() / c.scale() * ppp
}

/// The longest round distance not over `most`: 1, 2, 3 or 5 and zeros.
fn round_number(most: f64) -> f64 {
    let ten = 10f64.powf(most.max(1e-9).log10().floor());
    let d = most / ten;
    ten * [10.0, 5.0, 3.0, 2.0].into_iter().find(|n| d >= *n).unwrap_or(1.0)
}

/// A ruler of at most 100 points, its bottom left at `at`.
fn scale(p: &egui::Painter, at: Pos2, m: f64) {
    let long = round_number(100.0 * m);
    let text = if long >= 1000.0 {
        format!("{} km", long / 1000.0)
    } else {
        format!("{long} m")
    };
    let g = p.layout_no_wrap(text, FontId::monospace(11.0), Color32::from_gray(230));
    let r = Rect::from_min_max(at - vec2(0.0, g.size().y + 4.0), at + vec2((long / m) as f32, 0.0));
    p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(20, 22, 24, 179));
    p.galley(pos2(r.left() + 5.0, r.top() + 1.0), g, Color32::from_gray(230));
    let line = [r.left_top(), r.left_bottom(), r.right_bottom(), r.right_top()];
    p.add(egui::Shape::line(line.to_vec(), Stroke::new(2.0, Color32::from_gray(200))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folded_credits_open_and_fold_again() {
        let mut hand = crate::draw::testing::Hand::new(300.0, 200.0);
        let credit: Vec<Part> = vec![("Terrain: NASA SRTM".into(), "")];
        let panel = &mut |ui: &mut Ui| credit_fold(ui, ui.max_rect(), &credit);
        hand.frame(Vec::new(), panel);
        assert!(hand.shows("i") && !hand.shows("Terrain: NASA SRTM"));
        hand.click("i", egui::PointerButton::Primary, panel);
        assert!(hand.shows("Terrain: NASA SRTM"));
        hand.click("i", egui::PointerButton::Primary, panel);
        assert!(!hand.shows("Terrain: NASA SRTM"));
    }

    #[test]
    fn round_scales() {
        let shown: Vec<f64> = [1234.0, 999.0, 480.0, 250.0, 100.0, 0.7].into_iter().map(round_number).collect();
        for (a, b) in shown.iter().zip([1000.0, 500.0, 300.0, 200.0, 100.0, 0.5]) {
            assert!((a - b).abs() < 1e-9, "{shown:?}");
        }
        // At the equator, zoom 0 shows the world in 256 px.
        let m = meters_per_point(&Camera::at(0.0, 0.0, 2.0), 1.0);
        assert!((m - 40_075_016.686 / 1024.0).abs() < 1e-3);
    }
}
