//! What all maps share: the tiles on the GPU, the vehicles with their tracks, and where they were
//! sent. However many maps are open, a tile is loaded and a track point uploaded once.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Color32};
use eframe::egui_wgpu::RenderState;
use mcs_vehicle::hub::Snapshot;
use mcs_vehicle::vehicle::VehicleClass;

use crate::cache::TileCache;
use crate::gpu::{MAX_SLOTS, MapGpu, TileAtlas};
use crate::heights::HeightSource;
use crate::line::{GpuLine, short_steps};
use crate::map_ui::adsb;
use crate::map_ui::guided::Targets;
use crate::map_ui::layers;
use crate::map_ui::loops::Loops;
use crate::map_ui::notes::Facts;
use crate::map_ui::overlays::{self, Overlay};
use crate::map_ui::plugins;
use crate::map_ui::servers;
use crate::map_ui::sources::{self, MapType};
use crate::map_ui::vehicles::{self, Nav, TargetBearing};
use crate::markers::MarkerGpu;
use crate::motion::{Attitude, Fix, Motion};
use crate::telemetry::TrackPoint;
use crate::terrain_gpu::GpuAltitudes;
use crate::theme;
use crate::tiles::{TileSource, WORKERS};
use crate::{data_dir, net_ui};

/// A position this far from the last one starts the track again (another place, or a log's jump).
const TRACK_JUMP_M: f64 = 5000.0;
/// Nearer points than this are left out of the track.
const TRACK_STEP_M: f64 = 1.0;

/// A line at its altitudes. The 2D map draws `line` alone; the altitudes reach the GPU only while
/// a 3D view is open.
pub struct Track {
    pub line: GpuLine,
    pub alts: Vec<f32>,
    pub(crate) gpu_alts: GpuAltitudes,
    /// The point appended last.
    last: Option<([f64; 2], f32)>,
}

impl Track {
    pub fn new(color: Color32, width: f32) -> Self {
        Self {
            line: GpuLine::new(color, width),
            alts: Vec::new(),
            gpu_alts: GpuAltitudes::default(),
            last: None,
        }
    }

    /// Keep the last `most` points.
    fn trim(&mut self, gpu: &MapGpu, most: usize) {
        if let Some(gone) = self.line.trim(gpu, most) {
            self.alts.drain(..gone);
            self.gpu_alts = GpuAltitudes::default();
        }
    }

    pub fn append(&mut self, gpu: &MapGpu, points: &[([f64; 2], f32)]) {
        let points = short_steps(self.last, points);
        self.last = points.last().copied().or(self.last);
        self.line.append(gpu, points.iter().map(|p| p.0));
        self.alts.extend(points.iter().map(|p| p.1));
    }
}

pub(crate) struct Vehicle {
    pub(crate) motion: Motion,
    pub(crate) connected: bool,
    pub(crate) class: VehicleClass,
    pub(crate) home: Option<(f64, f64)>,
    pub(crate) nav: Option<Nav>,
    pub(crate) bearing: TargetBearing,
    pub(crate) track: Track,
    pub(crate) last_point: Option<([f64; 2], f32)>,
    /// The track's points while a log plays, for a jump in it.
    flown: Vec<TrackPoint>,
}

/// What the map needs to know of a vehicle.
pub struct VehicleUpdate {
    pub sysid: u8,
    pub fix: Fix,
    pub attitude: Attitude,
    /// When the message arrived.
    pub at: Instant,
    pub connected: bool,
    pub class: VehicleClass,
    pub home: Option<(f64, f64)>,
    /// None when it isn't going anywhere (disarmed, no waypoint).
    pub nav: Option<Nav>,
}

/// What the maps may show now, as their menus list it.
#[derive(Default)]
pub struct Offer {
    pub types: Vec<MapType>,
    pub overlays: Vec<Overlay>,
    /// What it was made from: the users' servers, the network's settings, the tiles there are.
    of: Option<[u64; 3]>,
    /// Goes up when it is another.
    pub changes: u64,
}

impl Offer {
    fn renew(&mut self) {
        let of = [servers::changes(), net_ui::changes(), data_dir::looked()];
        if self.of.replace(of) == Some(of) {
            return;
        }
        let mine = servers::in_use();
        let downloads = data_dir::stores().0.tile_policy().commercial_downloads;
        let cached = data_dir::info().and_then(|i| i.layers).unwrap_or_default();
        self.types = sources::offered(&mine, downloads, &cached);
        self.overlays = overlays::offered(&mine);
        self.changes += 1;
    }
}

pub struct MapWorld {
    pub(crate) cache: TileCache,
    pub(crate) gpu: MapGpu,
    pub(crate) marker_gpu: Option<MarkerGpu>,
    pub(crate) vehicles: BTreeMap<u8, Vehicle>,
    /// Lines that are nobody's track (the benchmark's).
    pub(crate) lines: Vec<Track>,
    /// The vehicle the panels show; a click on another one changes it.
    pub selected: Option<u8>,
    pub targets: Targets,
    /// Other aircraft, as the vehicles' ADS-B receivers hear them.
    pub traffic: adsb::Traffic,
    pub plugins: plugins::Layer,
    /// The tracks up to where the log playing jumped, until their vehicles are heard again.
    kept: BTreeMap<u8, Vec<TrackPoint>>,
    /// Goes up when the last vehicle went: the next one's first position is news again.
    pub epoch: u64,
    pub(crate) render: RenderState,
    pub(crate) height_source: Arc<dyn HeightSource>,
    pub(crate) offer: Offer,
    pub(crate) source: Arc<dyn TileSource>,
    pub(crate) loops: Loops,
    pub(crate) facts: Facts,
    /// `net_ui::changes` and `net_ui::back_online` when missing tiles were last asked for again.
    net: [u64; 2],
    /// The data folder the tiles are from (`data_dir::moved`).
    folder: u64,
}

impl MapWorld {
    pub fn new(rs: &RenderState, ctx: &egui::Context, source: Arc<dyn TileSource>, height_source: Arc<dyn HeightSource>) -> Self {
        let wake = ctx.clone();
        let atlas = TileAtlas::new(rs, MAX_SLOTS);
        Self {
            gpu: MapGpu::new(rs, &atlas),
            cache: TileCache::new(atlas, source.clone(), WORKERS, move || wake.request_repaint()),
            marker_gpu: None,
            vehicles: BTreeMap::new(),
            lines: Vec::new(),
            selected: None,
            targets: Targets::default(),
            traffic: adsb::Traffic::default(),
            plugins: plugins::Layer::default(),
            kept: BTreeMap::new(),
            epoch: 0,
            render: rs.clone(),
            height_source,
            offer: Offer::default(),
            source,
            loops: Loops::default(),
            facts: Facts::default(),
            net: [net_ui::changes(), net_ui::back_online()],
            folder: data_dir::moved(),
        }
    }

    /// Before the maps of a frame are drawn.
    pub fn begin(&mut self, ctx: &egui::Context) {
        self.offer.renew();
        self.loops.begin(ctx);
        self.plugins.renew(&self.gpu, theme::of(ctx).accent);
        let folder = data_dir::moved();
        if std::mem::replace(&mut self.folder, folder) != folder {
            self.cache.forget();
            data_dir::look(ctx);
        }
        let net = [net_ui::changes(), net_ui::back_online()];
        let was = std::mem::replace(&mut self.net, net);
        if was != net {
            self.cache.retry_missing();
        }
        if was[1] != net[1] {
            // An edition gone out of date is fetched again.
            self.cache.refresh_layer(sources::CHART.number());
        }
        if self.cache.take_loaded(|_, _| ()) {
            ctx.request_repaint();
        }
    }

    pub fn new_line(&mut self, color: Color32, width: f32, points: &[([f64; 2], f32)]) {
        let mut l = Track::new(color, width);
        l.append(&self.gpu, points);
        self.lines.push(l);
    }

    pub fn clear_lines(&mut self) {
        self.lines.clear();
    }

    pub fn track_points(&self) -> usize {
        self.vehicles.values().map(|v| &v.track).chain(&self.lines).map(|t| t.line.len()).sum()
    }

    pub fn clear_tracks(&mut self) {
        for v in self.vehicles.values_mut() {
            v.track = Track::new(vehicles::TRACK, 2.0);
            v.last_point = None;
            v.flown.clear();
        }
        self.kept.clear();
    }

    /// The log playing jumped to this moment (ms). Back: the tracks lose what came after it, and go on
    /// from there. Forward: what comes next isn't joined to them.
    pub fn jump(&mut self, ms: f64) {
        for (id, v) in std::mem::take(&mut self.vehicles) {
            if !v.flown.is_empty() {
                self.kept.insert(id, v.flown);
            }
        }
        for points in self.kept.values_mut() {
            cut(points, ms);
        }
    }

    pub fn clear_vehicles(&mut self) {
        self.vehicles.clear();
        self.kept.clear();
        self.epoch += 1;
    }

    /// The vehicles there are now: others are gone from the maps too.
    pub fn has(&mut self, s: &Snapshot) {
        let had = !self.vehicles.is_empty();
        self.vehicles.retain(|id, _| s.vehicles.iter().any(|v| v.sysid == *id));
        if had && self.vehicles.is_empty() {
            self.epoch += 1;
        }
        self.targets.follow(s);
    }

    pub fn update_vehicle(&mut self, u: &VehicleUpdate) {
        let kept = if self.vehicles.contains_key(&u.sysid) {
            None
        } else {
            self.kept.remove(&u.sysid)
        };
        let v = self.vehicles.entry(u.sysid).or_insert_with(|| Vehicle {
            motion: Motion::default(),
            connected: false,
            class: u.class,
            home: None,
            nav: None,
            bearing: TargetBearing::default(),
            track: Track::new(vehicles::TRACK, 2.0),
            last_point: None,
            flown: Vec::new(),
        });
        if let Some(points) = kept {
            let line: Vec<_> = points.iter().map(|p| (p.0, p.1)).collect();
            v.track.append(&self.gpu, &line);
            v.last_point = line.last().copied().filter(|p| p.0[0].is_finite());
            v.flown = points;
        }
        v.motion.update(u.fix, u.attitude, u.at);
        (v.connected, v.class, v.home, v.nav) = (u.connected, u.class, u.home, u.nav);
        if let Some(n) = u.nav {
            v.bearing.update(n, (u.fix.lat, u.fix.lon), v.motion.at(u.at).as_ref(), u.at);
        }
    }

    pub fn append_track(&mut self, sysid: u8, points: &[TrackPoint]) {
        let Some(v) = self.vehicles.get_mut(&sysid) else { return };
        let mut new = Vec::with_capacity(points.len());
        for (p, ms) in points.iter().map(|p| ((p.0, p.1), p.2)) {
            if let Some((at, alt)) = v.last_point {
                let m = world_m(at, p.0);
                if m > TRACK_JUMP_M {
                    v.track = Track::new(vehicles::TRACK, 2.0);
                    new.clear();
                    v.flown.clear();
                } else if m < TRACK_STEP_M && (p.1 - alt).abs() < TRACK_STEP_M as f32 {
                    continue;
                }
            }
            v.last_point = Some(p);
            new.push(p);
            if ms.is_finite() {
                v.flown.push((p.0, p.1, ms));
            }
        }
        if !new.is_empty() {
            v.track.append(&self.gpu, &new);
        }
        let most = layers::TRACK_LENGTH.get().max(2);
        v.track.trim(&self.gpu, most);
        if v.flown.len() > 2 * most {
            v.flown.drain(..v.flown.len() - most);
        }
    }
}

/// A track at a jump of the log to `ms`: only what was flown by then, or a gap after all of it.
fn cut(points: &mut Vec<TrackPoint>, ms: f64) {
    let last = points.iter().rev().find(|p| p.0[0].is_finite()).map(|p| p.2);
    if last.is_some_and(|l| ms < l) {
        points.retain(|p| p.2 <= ms);
    } else if points.last().is_some_and(|p| p.0[0].is_finite()) {
        points.push(([f64::NAN; 2], 0.0, ms));
    }
}

/// Meters between two world points close to each other.
fn world_m(a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let cos = 1.0 / (std::f64::consts::PI * (1.0 - 2.0 * a[1])).cosh();
    (dx - dx.round()).hypot(b[1] - a[1]) * mcs_geo::mercator::AROUND_M * cos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jump_back_cuts_the_track_and_one_ahead_leaves_a_gap() {
        let mut track: Vec<TrackPoint> = (0..5).map(|i| ([0.5 + f64::from(i) * 1e-6, 0.5], 10.0, f64::from(i) * 1000.0)).collect();
        cut(&mut track, 9000.0);
        assert!(track.len() == 6 && track[5].0[0].is_nan());
        cut(&mut track, 9500.0);
        assert_eq!(track.len(), 6, "one gap is enough");
        cut(&mut track, 2500.0);
        assert_eq!(track.iter().map(|p| p.2).collect::<Vec<_>>(), [0.0, 1000.0, 2000.0]);
        cut(&mut track, -1.0);
        assert!(track.is_empty());
    }
}
