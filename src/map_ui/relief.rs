//! The Terrain overlay of one map (src/panels/map/terrainOverlay.ts): the ground colored from the
//! lowest to the highest point in view. The GPU colors the height tiles (relief.wgsl); here is what
//! they are colored by, asked for anew once the map rests, and the legend.

use mcs_ui::tr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{Align2, Color32, FontId, Mesh, Rect, Sense, Shape, Ui, pos2, vec2};
use mcs_map::terrain_heatmap::{LAYER, MAX_LEVEL, MIN_LEVEL, TerrainRange};
use mcs_vehicle::readouts::Quantity;

use crate::cache::TileCache;
use crate::connection::away;
use crate::tiles::{MapLayer, TileSource};
use crate::{data_dir, net_ui, units};

/// Low to high; relief.wgsl has the same. The ground's colors, not the app's: alike in all themes.
const COLORS: [Color32; 7] = [
    Color32::from_rgb(0x5a, 0x2d, 0x8c),
    Color32::from_rgb(0x3a, 0x4f, 0xc4),
    Color32::from_rgb(0x2b, 0x9a, 0xd6),
    Color32::from_rgb(0x33, 0xb9, 0x7c),
    Color32::from_rgb(0xbf, 0xd2, 0x4a),
    Color32::from_rgb(0xf0, 0xa1, 0x33),
    Color32::from_rgb(0xd7, 0x30, 0x1f),
];
/// After the map stopped moving.
const SETTLE: Duration = Duration::from_millis(150);
/// While terrain in view downloads.
const ASK_AGAIN: Duration = Duration::from_millis(1500);
/// The flattest view still spreads the colors over this, m.
const LEAST_SPAN: f32 = 10.0;

pub const TILES: MapLayer = MapLayer {
    name: std::borrow::Cow::Borrowed(LAYER),
    min_zoom: MIN_LEVEL as u8,
    max_zoom: MAX_LEVEL as u8,
    // `data_dir::terrain_credit` has it.
    attribution: std::borrow::Cow::Borrowed(&[]),
};

/// West, south, east, north (degrees), and the level shown.
pub type Area = ([f64; 4], u8);

pub struct Relief {
    /// Lowest and highest, m; none yet: a start.
    pub scale: [f32; 2],
    known: bool,
    downloading: bool,
    near: bool,
    /// The area in view, with what else changes the answer; and since when.
    view: Option<(Area, [u64; 2])>,
    since: Instant,
    asked: bool,
    busy: bool,
    generation: u64,
    answer: Arc<Mutex<Option<Option<TerrainRange>>>>,
}

impl Default for Relief {
    fn default() -> Self {
        Self {
            scale: [0.0, 3000.0],
            known: false,
            downloading: false,
            near: true,
            view: None,
            since: Instant::now(),
            asked: false,
            busy: false,
            generation: 0,
            answer: Arc::default(),
        }
    }
}

impl Relief {
    /// Once a frame while it is shown.
    pub fn update(&mut self, ui: &Ui, source: &Arc<dyn TileSource>, cache: &mut TileCache, area: Area) {
        let answer = self.answer.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(r) = answer {
            self.busy = false;
            self.take(r, cache);
        }
        let changes = [data_dir::terrain_changes(), net_ui::back_online()];
        if self.view.is_none_or(|v| v != (area, changes)) {
            if self.view.is_some_and(|v| v.1 != changes) {
                cache.refresh_layer(TILES.number());
            }
            self.view = Some((area, changes));
            (self.since, self.asked) = (Instant::now(), false);
        }
        self.near = area.1 >= TILES.min_zoom;
        if !self.near {
            return;
        }
        let wait = if self.asked { ASK_AGAIN } else { SETTLE };
        if self.busy || (self.asked && !self.downloading) {
            return;
        }
        let waited = self.since.elapsed();
        if waited < wait {
            ui.ctx().request_repaint_after(wait - waited);
            return;
        }
        (self.since, self.asked, self.busy) = (Instant::now(), true, true);
        let (source, slot, (bounds, level)) = (source.clone(), self.answer.clone(), area);
        drop(away(ui.ctx(), move || {
            let r = source.terrain_range(bounds, u32::from(level).min(MAX_LEVEL));
            *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(r);
        }));
    }

    fn take(&mut self, r: Option<TerrainRange>, cache: &mut TileCache) {
        self.known = false;
        self.downloading = r.as_ref().is_some_and(|r| r.downloading);
        let Some(r) = r else { return };
        if std::mem::replace(&mut self.generation, r.generation) != r.generation {
            cache.refresh_layer(TILES.number());
        }
        if let (Some(low), Some(high)) = (r.min, r.max) {
            self.known = true;
            self.scale = [low as f32, (high as f32).max(low as f32 + LEAST_SPAN)];
        }
    }

    /// The color bar with the lowest and highest ground, its bottom right corner at `at`. As wide
    /// whatever it says.
    pub fn legend(&self, ui: &Ui, right_bottom: eframe::egui::Pos2) -> Rect {
        let u = units::of(ui.ctx());
        let font = FontId::monospace(11.0);
        let line = 14.0;
        let note = match (self.near, self.known, self.downloading) {
            (false, ..) => tr!("Terrain: zoom in to level {level}", level = MIN_LEVEL),
            (_, false, true) => tr!("Terrain: downloading…").into(),
            (_, false, false) => tr!("Terrain: no data here").into(),
            (_, true, true) => tr!("downloading…").into(),
            _ => String::new(),
        };
        let bar = self.near && self.known;
        let p = ui.painter();
        let note = p.layout(note, font.clone(), Color32::WHITE, 138.0);
        let high = 6.0 + if bar { 9.0 + line } else { 0.0 } + if note.text().is_empty() { 0.0 } else { note.size().y };
        let r = Rect::from_min_max(right_bottom - vec2(150.0, high), right_bottom);
        p.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(20, 22, 24, 179));
        let mut y = r.top() + 3.0;
        let (left, right) = (r.left() + 6.0, r.right() - 6.0);
        if bar {
            let mut m = Mesh::default();
            for (i, c) in COLORS.iter().enumerate() {
                let x = left + (right - left) * i as f32 / (COLORS.len() - 1) as f32;
                m.colored_vertex(pos2(x, y), *c);
                m.colored_vertex(pos2(x, y + 8.0), *c);
                if let Some(n) = (2 * i as u32).checked_sub(2) {
                    m.add_triangle(n, n + 1, n + 2);
                    m.add_triangle(n + 1, n + 2, n + 3);
                }
            }
            p.add(Shape::mesh(m));
            y += 9.0;
            let text = |m: f32| u.format(Quantity::Alt, f64::from(m), 0);
            p.text(pos2(left, y), Align2::LEFT_TOP, text(self.scale[0]), font.clone(), Color32::WHITE);
            p.text(pos2(right, y), Align2::RIGHT_TOP, text(self.scale[1]), font, Color32::WHITE);
            y += line;
        }
        let at = pos2(r.center().x - note.size().x / 2.0, y);
        p.galley(at, note, Color32::WHITE);
        ui.interact(r, ui.scope_id().with("terrain legend"), Sense::hover()).on_hover_text(tr!(
            "Terrain colors: the lowest to the highest ground in view (above mean sea level). The scale changes when the map stops moving."
        ));
        r
    }
}
