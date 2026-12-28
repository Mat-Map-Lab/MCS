//! The maps' Offline coverage layer: before going to the field, what an offline map will show
//! there. The base map's cache colored by how far in it can be zoomed (a heat map over the
//! view), and a bold line round the terrain on this PC. What the cache holds is read off the UI
//! thread ([`mcs_map::coverage`]); here it is drawn, with its legend and what the pointer is on.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Stroke, Ui, pos2, vec2};
use mcs_map::coverage::{self, Detail};
use mcs_map::terrain_source::TerrainDataset;
use mcs_map::terrain_tiles;
use mcs_ui::{msg, tr};

use super::layers::{Layer, Swatch};
use crate::camera::world;
use crate::connection::away;
use crate::map_edit::View;
use crate::tiles::MapLayer;
use crate::{data_dir, platform, theme};

pub const LAYER: Layer = Layer {
    id: "coverage",
    label: msg!("Offline coverage"),
    color: None,
    hint: msg!(
        "What this PC holds for working offline: the base map colored by how far in it can be zoomed from the tiles already downloaded, \
         and a bold line round the terrain on this PC"
    ),
    off: true,
};

/// No tiles, then coarse to full detail (ColorBrewer RdYlBu, which color-blind eyes tell apart).
/// Data colors, not the app's: alike in all themes, as the terrain colors are.
const SCALE: [Color32; 5] = [
    Color32::from_rgb(0xd7, 0x30, 0x27),
    Color32::from_rgb(0xfc, 0x8d, 0x59),
    Color32::from_rgb(0xfe, 0xe0, 0x90),
    Color32::from_rgb(0x91, 0xbf, 0xdb),
    Color32::from_rgb(0x45, 0x75, 0xb4),
];
/// How much of the map shows through.
const TINT: f32 = 0.45;
/// The terrain's line: a color the scale doesn't have, with a dark edge on any picture.
const TERRAIN: Color32 = Color32::from_rgb(0xff, 0x3d, 0xf5);
const TERRAIN_EDGE: Color32 = Color32::from_rgb(0x14, 0x16, 0x18);
/// How much of the terrain's color fills a square that has it.
const TERRAIN_FILL: f32 = 0.16;
/// A square with terrain is never drawn smaller than this, points: zoomed out, a pocket of it
/// stays in sight.
const POCKET_PT: f32 = 4.0;
/// "No terrain data": on a square at least this big on the screen, at most this many in view.
const LABEL_SIZE: egui::Vec2 = vec2(100.0, 34.0);
const MAX_LABELS: i64 = 400;
/// On a globe a terrain edge is drawn in pieces no longer than this (world units, ~0.35°).
const GLOBE_PIECE: f64 = 1.0 / 1024.0;
const LABEL: Color32 = Color32::from_rgb(0xf2, 0xf2, 0xf2);
/// The zoom level at which a map shows a field and its tracks: from here on, "full detail".
const FULL: u32 = 17;
/// The most cells a view is worked out in: past it they are larger (a globe, a wide screen).
const MAX_CELLS: i64 = 4096;
/// The smallest cell, points: smaller is a carpet of colors.
const CELL_PT: f64 = 48.0;
/// How often terrain on this PC is looked at again while it shows (it grows while online).
const TERRAIN_AGAIN: Duration = Duration::from_secs(15);
/// While a layer's cache is being read.
const READING_AGAIN: Duration = Duration::from_millis(400);

/// The layer's switch in the Layers panel, with its scale: only on the desktop, which has the
/// data folder.
pub fn switch(ui: &mut Ui, hidden: &mut Vec<String>) {
    if !platform::DESKTOP {
        return;
    }
    let mut on = LAYER.shown(hidden);
    let scale = [SCALE[0], SCALE[1], SCALE[3], SCALE[4]];
    if super::layers::switch(ui, &mut on, LAYER.label.tr(), Swatch::Scale(scale), LAYER.hint.tr()).changed() {
        LAYER.show(hidden, on);
    }
}

/// Which bucket of [`SCALE`] a cell's deepest level is in, for a layer as deep as `max`, and the
/// lowest level of each bucket from the second.
fn buckets(max: u32) -> [u32; 4] {
    let full = FULL.min(max);
    [0, full.saturating_sub(4), full.saturating_sub(2), full]
}

fn bucket(level: Option<u32>, max: u32) -> usize {
    let Some(l) = level else { return 0 };
    let from = buckets(max);
    1 + from.iter().skip(1).filter(|f| l >= **f).count()
}

/// Of the layers stacked in a map type: the deepest any of them holds a place to, and below
/// that the deepest partly cached.
fn deepest(each: impl Iterator<Item = Detail>) -> Detail {
    let all: Vec<Detail> = each.collect();
    let level = all.iter().filter_map(|d| d.level).max();
    let partial = all
        .iter()
        .filter_map(|d| d.partial)
        .filter(|(l, _)| level.is_none_or(|top| *l > top))
        .max_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    Detail { level, partial }
}

/// The terrain on this PC, as lines on the map.
struct Outline {
    dataset: TerrainDataset,
    /// World points.
    edges: Vec<[[f64; 2]; 2]>,
    /// SRTM: (lon, lat) of their south-west corners; Terrain Tiles: column, row at
    /// [`terrain_tiles::LOOKUP_LEVEL`].
    squares: HashSet<(i64, i64)>,
    /// SRTM: the squares that are land (the server's lists); the others are ocean, answered as
    /// sea level. None: not known (no lists), or Terrain Tiles (which have the sea floor too).
    land: Option<HashSet<(i64, i64)>>,
}

/// What a grid square of the terrain is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ground {
    OnThisPc,
    /// SRTM's ocean: sea level, nothing to download.
    Ocean,
    Missing,
}

impl Outline {
    fn read(dataset: TerrainDataset) -> Self {
        let terrain = &data_dir::stores().1;
        // Grid squares: SRTM's by (lon, lat), the tiles' by (column, row).
        let squares: HashSet<(i64, i64)> = match dataset {
            TerrainDataset::Srtm => coverage::srtm_squares(&terrain.srtm().dir())
                .into_iter()
                .map(|(lat, lon)| (i64::from(lon), i64::from(lat)))
                .collect(),
            TerrainDataset::TerrainTiles => coverage::terrarium_tiles(&terrain.tiles().dir(), terrain_tiles::LOOKUP_LEVEL)
                .into_iter()
                .map(|(x, y)| (i64::from(x), i64::from(y)))
                .collect(),
        };
        let land = match dataset {
            TerrainDataset::Srtm => {
                coverage::srtm_land(&terrain.srtm().dir()).map(|l| l.into_iter().map(|(lat, lon)| (i64::from(lon), i64::from(lat))).collect())
            }
            TerrainDataset::TerrainTiles => None,
        };
        let mut o = Self {
            dataset,
            edges: Vec::new(),
            squares,
            land,
        };
        o.edges = coverage::outline(&o.squares).into_iter().map(|[a, b]| [o.corner(a), o.corner(b)]).collect();
        o
    }

    /// A grid corner as a world point (SRTM's: (lon, lat); the tiles': column, row).
    fn corner(&self, (i, j): (i64, i64)) -> [f64; 2] {
        match self.dataset {
            TerrainDataset::Srtm => world(j as f64, i as f64),
            TerrainDataset::TerrainTiles => {
                let n = f64::from(1u32 << terrain_tiles::LOOKUP_LEVEL);
                [i as f64 / n, j as f64 / n]
            }
        }
    }

    /// The grid square at a world point (its column may be past the antimeridian).
    fn square_at(&self, [x, y]: [f64; 2]) -> (i64, i64) {
        match self.dataset {
            TerrainDataset::Srtm => {
                let (lat, _) = crate::camera::lat_lon([x, y]);
                (((x - 0.5) * 360.0).floor() as i64, lat.floor() as i64)
            }
            TerrainDataset::TerrainTiles => {
                let n = f64::from(1u32 << terrain_tiles::LOOKUP_LEVEL);
                ((x * n).floor() as i64, (y * n).floor() as i64)
            }
        }
    }

    /// The same square, its column brought back round the antimeridian.
    fn wrap(&self, (i, j): (i64, i64)) -> (i64, i64) {
        match self.dataset {
            TerrainDataset::Srtm => ((i + 180).rem_euclid(360) - 180, j),
            TerrainDataset::TerrainTiles => (i.rem_euclid(1 << terrain_tiles::LOOKUP_LEVEL), j),
        }
    }

    fn ground(&self, square: (i64, i64)) -> Ground {
        let s = self.wrap(square);
        if self.squares.contains(&s) {
            Ground::OnThisPc
        } else if self.land.as_ref().is_some_and(|l| !l.contains(&s)) {
            Ground::Ocean
        } else {
            Ground::Missing
        }
    }

    /// Its four corners on the screen.
    fn on_screen(&self, view: &View, (i, j): (i64, i64)) -> Option<[Pos2; 4]> {
        let at = |c| self.corner(c);
        together(view, [at((i, j)), at((i + 1, j)), at((i + 1, j + 1)), at((i, j + 1))])
    }

    fn name(&self) -> &'static str {
        match self.dataset {
            TerrainDataset::Srtm => "SRTM",
            TerrainDataset::TerrainTiles => "Terrain Tiles",
        }
    }
}

/// The cells of a view: their level, and per cell its column, row and what it holds.
#[derive(Default)]
struct Cells {
    /// Layer, level, columns, rows, the index's generation and the data folder they were worked out from.
    of: Option<(String, u32, [i64; 4], u64, u64)>,
    list: Vec<(i64, i64, Detail)>,
}

/// One map's: while the layer is on.
#[derive(Default)]
pub struct Coverage {
    cells: Cells,
    cells_answer: Arc<Mutex<Option<Cells>>>,
    cells_busy: bool,
    /// A layer's cache is still being read.
    reading: bool,
    /// The base map's deepest level, and its tiles in the cache.
    max: u32,
    tiles: Option<usize>,
    terrain: Option<Outline>,
    /// The terrain read last, from which folder and terrain, and when.
    terrain_of: Option<(u64, TerrainDataset, Instant)>,
    terrain_answer: Arc<Mutex<Option<Outline>>>,
    terrain_busy: bool,
}

impl Coverage {
    /// Over the map's pictures, under everything else.
    pub fn paint(&mut self, ui: &Ui, painter: &Painter, view: &View, base: &[MapLayer]) {
        self.renew_terrain(ui);
        if !base.is_empty() {
            self.renew_cells(ui, view, base);
            self.paint_cells(painter, view);
        }
        self.paint_terrain(painter, view);
    }

    fn renew_terrain(&mut self, ui: &Ui) {
        if let Some(o) = self.terrain_answer.lock().unwrap_or_else(PoisonError::into_inner).take() {
            self.terrain = Some(o);
            self.terrain_busy = false;
        }
        let dataset = data_dir::terrain_settings().dataset;
        let folder = data_dir::moved();
        let due = self
            .terrain_of
            .is_none_or(|(f, d, at)| f != folder || d != dataset || at.elapsed() >= TERRAIN_AGAIN);
        if !due {
            ui.ctx().request_repaint_after(TERRAIN_AGAIN);
            return;
        }
        if self.terrain_busy {
            return;
        }
        self.terrain_of = Some((folder, dataset, Instant::now()));
        self.terrain_busy = true;
        let slot = self.terrain_answer.clone();
        drop(away(ui.ctx(), move || {
            *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(Outline::read(dataset));
        }));
    }

    /// `layers`: the map type's, bottom first; a place is as detailed as the deepest of them there
    /// (the US imagery over the world's, a chart over imagery). The cells are worked out on a
    /// thread of their own; until they come, the last ones are drawn (they stay on the ground).
    fn renew_cells(&mut self, ui: &Ui, view: &View, layers: &[MapLayer]) {
        if let Some(cells) = self.cells_answer.lock().unwrap_or_else(PoisonError::into_inner).take() {
            self.cells = cells;
            self.cells_busy = false;
        }
        self.max = layers.iter().map(|l| u32::from(l.max_zoom)).max().unwrap_or(0);
        let min = layers.iter().map(|l| u32::from(l.min_zoom)).min().unwrap_or(0);
        let store = &data_dir::stores().0;
        let indexes: Vec<_> = layers.iter().filter_map(|l| Some((u32::from(l.max_zoom), store.coverage(&l.name)?))).collect();
        if indexes.len() < layers.len() {
            self.reading = true;
            self.tiles = None;
            ui.ctx().request_repaint_after(READING_AGAIN);
            return;
        }
        self.reading = false;
        // Never waits: a tile being added now is counted the next time.
        let mut known = (0, 0);
        for (_, i) in &indexes {
            match i.try_read() {
                Ok(i) => known = (known.0 + i.tiles(), known.1 + i.generation()),
                Err(_) => return,
            }
        }
        self.tiles = Some(known.0);
        let Some((level, range)) = cells_in(view, min, self.max) else { return };
        let names = layers.iter().map(|l| &*l.name).collect::<Vec<_>>().join("+");
        // The folder too: another may hold as many tiles.
        let key = (names, level, range, known.1, data_dir::moved());
        if self.cells_busy || self.cells.of.as_ref() == Some(&key) {
            return;
        }
        self.cells_busy = true;
        let slot = self.cells_answer.clone();
        drop(away(ui.ctx(), move || {
            let list = cells_of(&indexes, level, range);
            *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(Cells { of: Some(key), list });
        }));
    }

    fn paint_cells(&self, painter: &Painter, view: &View) {
        let Some((_, level, ..)) = &self.cells.of else { return };
        let n = (1u64 << level) as f64;
        let mut mesh = Mesh::default();
        for (x, y, d) in &self.cells.list {
            let color = SCALE.get(bucket(d.level, self.max)).copied().unwrap_or(SCALE[0]).gamma_multiply(TINT);
            let at = |dx: i64, dy: i64| [(x + dx) as f64 / n, (y + dy) as f64 / n];
            let Some(quad) = together(view, [at(0, 0), at(1, 0), at(1, 1), at(0, 1)]) else {
                continue;
            };
            let i = mesh.vertices.len() as u32;
            for p in quad {
                mesh.colored_vertex(p, color);
            }
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i, i + 2, i + 3);
        }
        painter.add(mesh);
    }

    /// Squares with terrain lightly filled (a pocket too small to see kept a few points big),
    /// those without it labeled where they are large enough, then the outline.
    fn paint_terrain(&self, painter: &Painter, view: &View) {
        let Some(o) = &self.terrain else { return };
        let clip = painter.clip_rect().expand(4.0);
        if let Some([west, east, north, south]) = seen(view) {
            let (a, b) = (o.square_at([west, south]), o.square_at([east, north]));
            let (i0, i1, j0, j1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
            let in_view = (i1 - i0 + 1).saturating_mul(j1 - j0 + 1);
            let grid = || (j0..=j1).flat_map(move |j| (i0..=i1).map(move |i| (i, j)));
            let mut fill = Mesh::default();
            let mut square = |q: [Pos2; 4]| {
                let r = Rect::from_points(&q);
                let q = if r.width().min(r.height()) < POCKET_PT {
                    let r = Rect::from_center_size(r.center(), vec2(POCKET_PT, POCKET_PT));
                    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
                } else {
                    q
                };
                let i = fill.vertices.len() as u32;
                for p in q {
                    fill.colored_vertex(p, TERRAIN.gamma_multiply(TERRAIN_FILL));
                }
                fill.add_triangle(i, i + 1, i + 2);
                fill.add_triangle(i, i + 2, i + 3);
            };
            if in_view <= o.squares.len() as i64 {
                for s in grid().filter(|s| o.ground(*s) == Ground::OnThisPc) {
                    o.on_screen(view, s).into_iter().for_each(&mut square);
                }
            } else {
                for s in &o.squares {
                    o.on_screen(view, *s).into_iter().for_each(&mut square);
                }
            }
            painter.add(fill);
            // Labels only where a square is big enough for one: then there are few in view.
            let big = o
                .on_screen(view, o.square_at([(west + east) / 2.0, (north + south) / 2.0]))
                .map(|q| Rect::from_points(&q));
            if in_view <= MAX_LABELS && big.is_some_and(|r| r.width() >= LABEL_SIZE.x && r.height() >= LABEL_SIZE.y) {
                let font = FontId::proportional(11.0);
                for s in grid().filter(|s| o.ground(*s) == Ground::Missing) {
                    let Some(q) = o.on_screen(view, s) else { continue };
                    let at = Rect::from_points(&q).center();
                    if !clip.contains(at) {
                        continue;
                    }
                    let text = tr!("No terrain data");
                    painter.text(at + vec2(1.0, 1.0), Align2::CENTER_CENTER, text, font.clone(), TERRAIN_EDGE);
                    painter.text(at, Align2::CENTER_CENTER, text, font.clone(), LABEL);
                }
            }
        }
        let globe = view.camera.round().is_some();
        let line = |a: Pos2, b: Pos2| {
            if clip.intersects(Rect::from_two_pos(a, b)) {
                painter.line_segment([a, b], Stroke::new(5.0, TERRAIN_EDGE));
                painter.line_segment([a, b], Stroke::new(3.0, TERRAIN));
            }
        };
        for [a, b] in &o.edges {
            if !globe {
                if let Some([a, b]) = together(view, [*a, *b]) {
                    line(a, b);
                }
                continue;
            }
            // On a globe a long edge is a curve: in short pieces, each drawn where both ends are seen.
            let long = (b[0] - a[0]).abs().max((b[1] - a[1]).abs());
            let pieces = (long / GLOBE_PIECE).ceil().clamp(1.0, 64.0) as u32;
            let along = |k: u32| {
                let t = f64::from(k) / f64::from(pieces);
                view.screen([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])
            };
            for k in 0..pieces {
                if let (Some(p), Some(q)) = (along(k), along(k + 1)) {
                    line(p, q);
                }
            }
        }
    }

    /// What the pointer is on, for its tip.
    pub fn tip(&self, view: &View, p: Pos2) -> Option<String> {
        let (lat, lon) = view.ground(p)?;
        let w = world(lat, lon);
        let mut lines = Vec::new();
        if let Some((_, level, ..)) = &self.cells.of {
            let n = f64::from(1u32 << level);
            let (x, y) = ((w[0] * n).floor() as i64, (w[1] * n).floor() as i64);
            let d = self.cells.list.iter().find(|(cx, cy, _)| cx.rem_euclid(n as i64) == x && *cy == y).map(|c| c.2);
            if let Some(d) = d {
                lines.push(match d.level {
                    Some(l) => tr!("Map: cached to zoom {level} (the deepest is {max})", level = l, max = self.max),
                    None => tr!("Map: nothing cached here").into(),
                });
                if let Some((l, share)) = d.partial {
                    lines.push(tr!("Zoom {level}: {percent}% cached", level = l, percent = (share * 100.0).round().max(1.0)));
                }
            }
        }
        if let Some(o) = &self.terrain {
            lines.push(match o.ground(o.square_at(w)) {
                Ground::OnThisPc => tr!("Terrain ({source}): on this PC", source = o.name()),
                Ground::Ocean => tr!("Terrain ({source}): ocean, sea level", source = o.name()),
                Ground::Missing => tr!("Terrain ({source}): not on this PC", source = o.name()),
            });
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// The scale, its bottom right corner at `right_bottom`.
    pub fn legend(&self, ui: &Ui, right_bottom: Pos2) -> Rect {
        let t = theme::of(ui.ctx());
        let p = ui.painter();
        let font = FontId::proportional(11.0);
        let (wide, line) = (190.0, 14.0);
        let from = buckets(self.max);
        let labels = [
            tr!("offline coverage: no tiles cached" => "None").to_string(),
            format!("≤{}", from[1].saturating_sub(1)),
            format!("{}–{}", from[1], from[2].saturating_sub(1)),
            format!("{}–{}", from[2], from[3].saturating_sub(1)),
            format!("{}+", from[3]),
        ];
        let map_note = match (self.reading, self.tiles) {
            (true, _) => tr!("Reading the map cache…").to_string(),
            (false, Some(n)) => tr!("{n} map tile cached" | "{n} map tiles cached" % n),
            (false, None) => String::new(),
        };
        let terrain_note = match &self.terrain {
            Some(o) if o.squares.is_empty() => tr!("No {source} terrain on this PC", source = o.name()),
            Some(o) => tr!("{source} terrain on this PC", source = o.name()),
            None => tr!("Reading the terrain folder…").to_string(),
        };
        let high = 6.0 + line + 10.0 + line + line + line + 4.0;
        let r = Rect::from_min_max(right_bottom - vec2(wide, high), right_bottom);
        p.rect(r, 3.0, t.bg_panel.gamma_multiply(0.92), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        let (left, right) = (r.left() + 7.0, r.right() - 7.0);
        let mut y = r.top() + 4.0;
        p.text(pos2(left, y), Align2::LEFT_TOP, tr!("Map cached to zoom"), font.clone(), t.text);
        y += line;
        let one = (right - left) / SCALE.len() as f32;
        for (i, (c, label)) in SCALE.iter().zip(&labels).enumerate() {
            let x = left + one * i as f32;
            p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(one - 2.0, 8.0)), 1.0, *c);
            p.text(
                pos2(x + (one - 2.0) / 2.0, y + 9.0),
                Align2::CENTER_TOP,
                label,
                FontId::proportional(10.0),
                t.text_muted,
            );
        }
        y += 10.0 + line;
        p.text(pos2(left, y), Align2::LEFT_TOP, map_note, font.clone(), t.text_muted);
        y += line;
        let mid = y + line / 2.0;
        p.line_segment([pos2(left, mid), pos2(left + 16.0, mid)], Stroke::new(5.0, TERRAIN_EDGE));
        p.line_segment([pos2(left, mid), pos2(left + 16.0, mid)], Stroke::new(3.0, TERRAIN));
        p.text(pos2(left + 22.0, y), Align2::LEFT_TOP, terrain_note, font, t.text_muted);
        r
    }
}

/// The level of a view's cells (as small as [`CELL_PT`], within the layer's levels, and no more
/// than [`MAX_CELLS`] of them) and the columns and rows it sees of them (from, to: columns may run
/// past the antimeridian). None: no ground in view.
fn cells_in(view: &View, min: u32, max: u32) -> Option<(u32, [i64; 4])> {
    let c = view.camera;
    let [west, east, north, south] = seen(view)?;
    let fit = c.most_zoom() + (256.0 / (CELL_PT * view.ppp)).log2();
    let mut level = (fit.floor().max(0.0) as u32).clamp(min, max.max(min));
    loop {
        let n = f64::from(1u32 << level);
        // A cell more each way: what lies between the points looked at.
        let x0 = (west * n).floor() as i64 - 1;
        let x1 = ((east * n).ceil() as i64 + 1).min(x0 + n as i64);
        let y0 = ((north * n).floor() as i64 - 1).max(0);
        let y1 = ((south * n).ceil() as i64 + 1).min(n as i64);
        if (x1 - x0) * (y1 - y0) <= MAX_CELLS || level == 0 {
            return Some((level, [x0, x1, y0, y1]));
        }
        level -= 1;
    }
}

/// World points on the screen as one shape. On a flat map each point alone is put on the copy of
/// the world nearest the middle, so a shape across the edge where the map repeats would be torn
/// across the screen: there the others go from the first. On a globe each where it is (None: on
/// its far side).
fn together<const N: usize>(view: &View, points: [[f64; 2]; N]) -> Option<[Pos2; N]> {
    if view.camera.round().is_some() {
        let mut out = [Pos2::ZERO; N];
        for (o, p) in out.iter_mut().zip(points) {
            *o = view.screen(p)?;
        }
        return Some(out);
    }
    let first = *points.first()?;
    let origin = view.screen(first)?;
    let k = view.camera.scale() / view.ppp;
    Some(points.map(|[x, y]| origin + vec2(((x - first[0]) * k) as f32, ((y - first[1]) * k) as f32)))
}

/// What a view sees of the world (world units: west, east, north, south; east and west of its
/// middle the short way, so past 0 or 1 across the antimeridian), from points across the screen
/// (on a globe, those on it). None: no ground in view.
fn seen(view: &View) -> Option<[f64; 4]> {
    const STEPS: u16 = 16;
    let c = view.camera;
    let (mut west, mut east, mut north, mut south) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for i in 0..=STEPS {
        for j in 0..=STEPS {
            let at = view.rect.min + vec2(view.rect.width(), view.rect.height()) * vec2(f32::from(i), f32::from(j)) / f32::from(STEPS);
            let Some((lat, lon)) = view.ground(at) else { continue };
            let [x, y] = world(lat, lon);
            let dx = x - c.x;
            let x = c.x + dx - dx.round();
            (west, east, north, south) = (west.min(x), east.max(x), north.min(y), south.max(y));
        }
    }
    (west <= east).then_some([west, east, north, south])
}

/// What each cell holds: on a thread of its own (a few thousand cells).
fn cells_of(indexes: &[(u32, Arc<RwLock<coverage::TileIndex>>)], level: u32, [x0, x1, y0, y1]: [i64; 4]) -> Vec<(i64, i64, Detail)> {
    let read: Vec<_> = indexes
        .iter()
        .map(|(max, i)| (*max, i.read().unwrap_or_else(PoisonError::into_inner)))
        .collect();
    let n = 1i64 << level;
    let mut list = Vec::new();
    for y in y0.max(0)..y1.min(n) {
        for x in x0..x1 {
            let (wx, wy) = (x.rem_euclid(n) as u32, y as u32);
            let each = read.iter().map(|(max, i)| i.detail(level, wx, wy, *max));
            list.push((x, y, deepest(each)));
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_follow_the_layers_depth() {
        assert_eq!(buckets(19), [0, 13, 15, 17]);
        assert_eq!(bucket(None, 19), 0);
        assert_eq!(bucket(Some(8), 19), 1);
        assert_eq!(bucket(Some(13), 19), 2);
        assert_eq!(bucket(Some(16), 19), 3);
        assert_eq!(bucket(Some(17), 19), 4);
        assert_eq!(bucket(Some(19), 19), 4);
        // The chart goes to 12: all of it is full detail there.
        assert_eq!(buckets(12), [0, 8, 10, 12]);
        assert_eq!(bucket(Some(12), 12), 4);
    }

    #[test]
    fn terrain_squares_are_on_this_pc_ocean_or_missing() {
        let srtm = |land| Outline {
            dataset: TerrainDataset::Srtm,
            edges: Vec::new(),
            squares: HashSet::from([(-88, 41)]),
            land,
        };
        let known = srtm(Some(HashSet::from([(-88, 41), (-89, 41)])));
        let at = |o: &Outline, lat, lon| o.ground(o.square_at(world(lat, lon)));
        assert_eq!(known.square_at(world(41.5, -87.5)), (-88, 41));
        assert_eq!(at(&known, 41.5, -87.5), Ground::OnThisPc);
        assert_eq!(at(&known, 41.5, -88.5), Ground::Missing, "land without terrain");
        assert_eq!(at(&known, 41.5, -86.5), Ground::Ocean, "on no list: sea level");
        // Without the lists all that isn't here is missing.
        assert_eq!(at(&srtm(None), 41.5, -86.5), Ground::Missing);
        // Past the antimeridian, the same square.
        assert_eq!(known.ground((-88 + 360, 41)), Ground::OnThisPc);
        let tiles = Outline {
            dataset: TerrainDataset::TerrainTiles,
            edges: Vec::new(),
            squares: HashSet::from([(0, 7)]),
            land: None,
        };
        let n = 1i64 << terrain_tiles::LOOKUP_LEVEL;
        assert_eq!(tiles.ground((n, 7)), Ground::OnThisPc);
        assert_eq!(tiles.ground((1, 7)), Ground::Missing, "the tiles have the sea floor: never ocean");
    }

    /// CodeRabbit's case: zoom 2 at 0°, 0°, the map narrower than the screen; the cell at column 0
    /// of level 4 lies across the edge where it repeats. Torn, it was 960 points wide.
    #[test]
    fn a_cell_across_the_maps_edge_stays_whole() {
        let view = View {
            camera: crate::camera::Camera::at(0.0, 0.0, 2.0),
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)),
            ppp: 1.0,
        };
        let n = 16.0;
        for x in [0.0, 7.0, 15.0] {
            let q = together(
                &view,
                [[x / n, 0.5], [(x + 1.0) / n, 0.5], [(x + 1.0) / n, 0.5 + 1.0 / n], [x / n, 0.5 + 1.0 / n]],
            )
            .unwrap();
            let r = Rect::from_points(&q);
            assert!((r.width() - 64.0).abs() < 0.01 && (r.height() - 64.0).abs() < 0.01, "column {x}: {r:?}");
        }
    }

    #[test]
    fn stacked_layers_count_as_the_deepest() {
        let d = |level, partial| Detail { level, partial };
        let world = d(Some(12), Some((14, 0.5)));
        let us = d(Some(15), Some((16, 0.2)));
        assert_eq!(deepest([world, us].into_iter()), us);
        // The world's partial level is above the US imagery's complete one: not shown.
        assert_eq!(deepest([d(Some(15), None), world].into_iter()), d(Some(15), None));
        assert_eq!(deepest([d(None, None), d(None, Some((9, 0.1)))].into_iter()), d(None, Some((9, 0.1))));
        assert_eq!(deepest(std::iter::empty()), d(None, None));
    }

    #[test]
    fn the_cells_cover_the_view() {
        let view = View {
            camera: crate::camera::Camera::at(41.86, -87.61, 14.0),
            rect: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            ppp: 1.0,
        };
        let (level, [x0, x1, y0, y1]) = cells_in(&view, 0, 19).unwrap();
        assert_eq!(level, 16);
        // 800 x 600 points at zoom 14 is 3.1 x 2.3 tiles of 14: 12.5 x 9.4 of 16, and one more
        // each way.
        assert!((14..=17).contains(&(x1 - x0)) && (11..=14).contains(&(y1 - y0)), "{x0} {x1} {y0} {y1}");
        assert_eq!(cells_in(&view, 0, 12).unwrap().0, 12, "no deeper than the layer");
    }

    /// A globe is round up to zoom 14: once it was taken for half the world at the level of a
    /// close view, hundreds of millions of cells, and MCS froze.
    #[test]
    fn a_globe_is_never_more_than_a_few_thousand_cells() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
        for zoom in [2.0, 4.0, 8.0, 12.0, 13.9] {
            let mut camera = crate::camera::Camera::at(41.86, -87.61, zoom);
            camera.set_globe(true);
            let view = View { camera, rect, ppp: 1.0 };
            let (level, [x0, x1, y0, y1]) = cells_in(&view, 0, 19).unwrap();
            let cells = (x1 - x0) * (y1 - y0);
            assert!(cells <= MAX_CELLS, "zoom {zoom}: {cells} cells at level {level}");
            if zoom >= 8.0 {
                assert!(
                    level >= zoom as u32,
                    "zoom {zoom}: cells as small as the view allows, not the world's ({level})"
                );
            }
        }
    }
}
