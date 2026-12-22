//! The maps' "Terrain" overlay: elevation tiles made from the terrain the user chose
//! ([`crate::terrain_source`], use "Maps"): the SRTM `.hgt` files in the terrain folder
//! ([`crate::srtm`]) or the AWS Terrain Tiles ([`crate::terrain_tiles`], read pixel for pixel: they
//! are the same Web Mercator grid), the other one filling the gaps where the setting allows it.
//! Served to MapLibre as Terrarium-encoded PNG (a `raster-dem` source). MapLibre colors and shades them on the GPU (`color-relief` and `hillshade` layers),
//! so the color scale is a paint property: changing it (the view's lowest to highest ground,
//! [`TerrainHeatmap::range`]) never draws a tile again here.
//!
//! The `.hgt` files are read here, into a cache of thinned grids capped at [`CACHE_BYTES`] (a
//! tile at level 9 needs every 8th sample of a 1" square), not through [`Srtm`]'s own cache,
//! which keeps every square it loads at full size (26 MB each): a wide view would hold
//! gigabytes. A square that is not in the folder is asked of [`Srtm::lookup`] with `fetch`,
//! which downloads it as every other terrain lookup does (the maps' Online box, one square at a
//! time); tiles drawn meanwhile leave it out (no data), and [`TerrainHeatmap::range`] reports
//! when it has arrived (`generation`) so the maps load their tiles again. Terrain Tiles download
//! as their own lookups do, and are waited for the same way.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::srtm::{Terrain, tile_name};
use crate::terrain_source::{TerrainDataset, TerrainSources, TerrainUse};
use crate::terrain_tiles::{self, Heights, TileAnswer, TileKey};

/// The layer name its tiles are asked for under (`mcstile://localhost/TerrainHeatmap/z/x/y`).
pub const LAYER: &str = "TerrainHeatmap";
/// Tiles are drawn from this tile level (the number the maps show) up: further out a view
/// covers dozens of 1° squares (and the maps download missing terrain only from level 9).
pub const MIN_LEVEL: u32 = 9;
/// The closest level drawn (SRTM1 samples are ~30 m; MapLibre enlarges beyond).
pub const MAX_LEVEL: u32 = 14;
/// The elevation written where nothing is known (a square still downloading, a void): far
/// below any ground, so the UI's color ramp makes it transparent.
pub const NO_DATA: f64 = -12000.0;
/// The 3D views' terrain (3D map, synthetic vision): the same tiles, around one point only
/// (`mcstile://localhost/Terrain3d/<lat>,<lon>[,<radius m>]/z/x/y`, [`TerrainHeatmap::tile_3d`]).
pub const LAYER_3D: &str = "Terrain3d";
/// A view at the horizon asks for coarser tiles than a map does: one level more than the
/// maps' (a level-8 tile is ~127 km wide at 36° N).
pub const MIN_LEVEL_3D: u32 = 8;
/// The 3D views show terrain this far from their point (the vehicle) unless the user chose
/// another radius (SETTINGS > General, [`Radius3d`]): beyond it is a flat plane, and its
/// squares are the only ones read or downloaded.
pub const RADIUS_3D_M: f64 = 30_000.0;
/// The radii the user may choose: from a close look around to the 1° squares of a wide region
/// (each one more is a download of its own).
pub const MIN_RADIUS_3D_M: f64 = 5_000.0;
pub const MAX_RADIUS_3D_M: f64 = 100_000.0;
/// Over this last stretch of the radius (at most a third of it) the 3D terrain eases into the
/// plane, so its edge is a gentle slope and never a wall.
pub const FADE_3D_M: f64 = 5_000.0;

/// How far from their point the 3D views show terrain, m: within
/// [`MIN_RADIUS_3D_M`]..=[`MAX_RADIUS_3D_M`] (anything else, or not a number, is brought there
/// or to [`RADIUS_3D_M`]), so a tile URL can never ask for a continent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radius3d(f64);

impl Radius3d {
    pub const DEFAULT: Self = Self(RADIUS_3D_M);

    pub fn new(m: f64) -> Self {
        if m.is_finite() {
            Self(m.clamp(MIN_RADIUS_3D_M, MAX_RADIUS_3D_M))
        } else {
            Self::DEFAULT
        }
    }

    /// The radius, m.
    pub fn m(self) -> f64 {
        self.0
    }

    /// The stretch at its edge where the terrain eases into the plane, m.
    pub fn fade(self) -> f64 {
        FADE_3D_M.min(self.0 / 3.0)
    }

    /// 0 within the terrain, rising to 1 at its edge over [`Self::fade`] (smoothstep: no kink
    /// where the easing starts or ends); `d`: m from the point.
    pub fn edge(self, d: f64) -> f64 {
        let fade = self.fade();
        let t = ((d - (self.0 - fade)) / fade).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// A tile URL's point: `<lat>,<lon>` or `<lat>,<lon>,<radius m>` (the default radius when
    /// left out).
    pub fn parse_focus(s: &str) -> Option<((f64, f64), Self)> {
        let mut it = s.split(',').map(str::parse::<f64>);
        let lat = it.next()?.ok()?;
        let lon = it.next()?.ok()?;
        let radius = match it.next() {
            Some(r) => Self::new(r.ok()?),
            None => Self::DEFAULT,
        };
        it.next().is_none().then_some(((lat, lon), radius))
    }
}
const EARTH_RADIUS_M: f64 = 6_371_000.0;
/// Memory for thinned grids; the least recently used are dropped beyond it.
const CACHE_BYTES: usize = 200 << 20;
pub(crate) const TILE_PX: usize = 256;
/// [`TerrainHeatmap::range`] samples a grid of this many points a side over the view.
const RANGE_SAMPLES: usize = 48;
const VOID: i16 = -32768;

type Square = (i32, i32);

/// The lowest and highest ground in a map view, for the overlay's color scale.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TerrainRange {
    /// Lowest ground sampled, m AMSL; `null` when no terrain in the view is known.
    pub min: Option<f64>,
    /// Highest ground sampled, m AMSL; `null` when no terrain in the view is known.
    pub max: Option<f64>,
    /// Share of the samples (0–1) where terrain is known: below 1, part of the area has none
    /// (missing, a void, or still downloading).
    pub known: f64,
    /// Terrain squares the maps showed are still downloading: ask again shortly.
    pub downloading: bool,
    /// Goes up each time downloaded terrain has arrived, or the terrain setting changed: the
    /// maps load their tiles again.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub generation: u64,
}

/// A square's samples, thinned: `size`×`size`, rows north → south, m AMSL ([`VOID`] = none).
struct Grid {
    size: usize,
    data: Vec<i16>,
    /// Each sample repeated along the rows ([`doubled_columns`]): read through a smoothing filter.
    doubled: bool,
}

/// What a 1° square holds for a tile.
#[derive(Clone)]
enum Cover {
    Grid(Arc<Grid>),
    Ocean,
    /// Downloading: the other dataset doesn't fill in (this one comes shortly).
    Pending,
    Unknown,
}

/// One pixel's ground from one dataset.
enum Px {
    Height(f64),
    /// Downloading: shown once it arrives.
    Pending,
    /// Not known (missing, offline, a void): the other dataset may fill it.
    Gap,
}

/// What one tile or range has looked at so far (each square or tile is asked once).
struct Seen {
    covers: Vec<(Square, Cover)>,
    tiles: Vec<(TileKey, Option<Arc<Heights>>, bool)>,
    /// The SRTM detail ([`detail`]) and the Terrain Tiles level read.
    k: u32,
    z: u32,
    fetch: bool,
    order: (TerrainDataset, Option<TerrainDataset>),
    /// The height of a square SRTM leaves out as all water: sea level on the maps; `None` (not
    /// known) in the 3D views, where a lake may be far above the sea.
    ocean: Option<f64>,
}

struct Cached {
    grid: Arc<Grid>,
    used: u64,
}

struct State {
    dir: PathBuf,
    /// By square and detail ([`detail`]).
    grids: HashMap<(Square, u32), Cached>,
    bytes: usize,
    tick: u64,
    /// Files that are not SRTM tiles.
    bad: HashSet<Square>,
    /// Squares left out of a tile because they were downloading.
    pending: HashSet<Square>,
    /// Terrain Tiles left out of a tile because they were downloading.
    pending_tiles: HashSet<TileKey>,
    generation: u64,
}

/// Terrain heatmap tiles from the chosen terrain (which it follows when the data folder or the
/// setting changes).
pub struct TerrainHeatmap {
    sources: Arc<TerrainSources>,
    state: Mutex<State>,
}

impl TerrainHeatmap {
    pub fn new(sources: Arc<TerrainSources>) -> Self {
        let dir = sources.srtm().dir();
        Self {
            sources,
            state: Mutex::new(State {
                dir,
                grids: HashMap::new(),
                bytes: 0,
                tick: 0,
                bad: HashSet::new(),
                pending: HashSet::new(),
                pending_tiles: HashSet::new(),
                generation: 0,
            }),
        }
    }

    fn seen(&self, k: u32, z: u32) -> Seen {
        let order = self.sources.settings().order(TerrainUse::Maps);
        Seen {
            covers: Vec::new(),
            tiles: Vec::new(),
            k,
            z,
            fetch: true,
            order,
            ocean: Some(0.0),
        }
    }

    /// As [`Self::seen`], for the 3D views: water SRTM leaves out is not known.
    fn seen_3d(&self, z: u32) -> Seen {
        Seen {
            ocean: None,
            ..self.seen(detail(z), z)
        }
    }

    /// Tile `z/x/y` (256 px, Web Mercator) as a Terrarium PNG; `None` outside
    /// [`MIN_LEVEL`]..=[`MAX_LEVEL`] or when no terrain under it is known (yet). Missing squares
    /// are downloaded (as every terrain lookup does).
    pub fn tile(&self, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        if z < MIN_LEVEL {
            return None;
        }
        self.draw(z, x, y, None)
    }

    /// A tile of the 3D views' terrain ([`LAYER_3D`]) around `focus` (lat, lon), from level
    /// [`MIN_LEVEL_3D`]: the ground within `radius`, easing over its last [`Radius3d::fade`]
    /// into a flat plane at the ground's height at the focus ([`Self::plane_3d`]), which is all
    /// there is beyond (never read or downloaded). Where nothing is known (downloading, a void,
    /// a square SRTM leaves out as all water: a lake may be far above the sea) it is the plane
    /// too: no holes or steps. Every tile is drawn, even one wholly beyond.
    pub fn tile_3d(&self, focus: (f64, f64), radius: Radius3d, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        if z < MIN_LEVEL_3D || !focus.0.is_finite() || !focus.1.is_finite() || focus.0.abs() > 85.0 {
            return None;
        }
        self.draw(z, x, y, Some((focus, radius, self.plane_3d(focus))))
    }

    /// The height of the 3D views' plane around `focus`: the ground there (read at one detail,
    /// so every tile agrees; water SRTM leaves out as the 3D tiles read it), else 0 until it is
    /// known.
    pub fn plane_3d(&self, focus: (f64, f64)) -> f64 {
        self.height_in(&mut self.seen_3d(MIN_LEVEL_3D), focus.0, wrap_lon(focus.1))
            .unwrap_or(0.0)
            .round()
    }

    /// `focus`: the 3D views' point, radius and plane height (see [`Self::tile_3d`]).
    fn draw(&self, z: u32, x: u32, y: u32, focus: Option<((f64, f64), Radius3d, f64)>) -> Option<Vec<u8>> {
        if z > MAX_LEVEL || x >= 1 << z || y >= 1 << z {
            return None;
        }
        let n = f64::from(1u32 << z);
        if let Some((f, radius, plane)) = focus
            && beyond_3d(f, radius, z, x, y)
        {
            return Some(png_rgb(TILE_PX, TILE_PX, &terrarium(plane).repeat(TILE_PX * TILE_PX)));
        }
        let k = detail(z);
        let world = (TILE_PX as f64) * n;
        let lons: Vec<f64> = (0..TILE_PX)
            .map(|c| ((x as usize * TILE_PX + c) as f64 + 0.5) / world * 360.0 - 180.0)
            .collect();
        let lats: Vec<f64> = (0..TILE_PX).map(|r| mercator_lat(((y as usize * TILE_PX + r) as f64 + 0.5) / world)).collect();
        let mut seen = if focus.is_some() { self.seen_3d(z) } else { self.seen(k, z) };
        let mut rgb = Vec::with_capacity(TILE_PX * TILE_PX * 3);
        let mut known = false;
        for &lat in &lats {
            for &lon in &lons {
                let Some((f, radius, plane)) = focus else {
                    let h = self.height_in(&mut seen, lat, lon);
                    known |= h.is_some();
                    rgb.extend_from_slice(&terrarium(h.unwrap_or(NO_DATA)));
                    continue;
                };
                let d = distance_m(f, (lat, lon));
                let h = if d >= radius.m() {
                    plane
                } else {
                    faded(self.height_in(&mut seen, lat, lon).unwrap_or(plane), plane, radius.edge(d))
                };
                rgb.extend_from_slice(&terrarium(h));
            }
        }
        (known || focus.is_some()).then(|| png_rgb(TILE_PX, TILE_PX, &rgb))
    }

    /// The 3D views' ground on tile `z/x/y` around `focus`, for drawing over the terrain (contour
    /// lines): `(height, distance from focus)` at each pixel's center and one pixel beyond each
    /// edge, `(TILE_PX + 2)²` values, rows north → south. Read as [`Self::tile_3d`] reads it (at
    /// most [`MAX_LEVEL`]'s detail; deeper levels are the same ground, finer), but ground that is
    /// not known is `None`, not the plane, and nothing is faded. `None` when the whole tile is
    /// beyond `radius`, below [`MIN_LEVEL_3D`] or `focus` is not a point.
    pub(crate) fn ground_3d(&self, focus: (f64, f64), radius: Radius3d, z: u32, x: u32, y: u32) -> Option<Vec<(Option<f64>, f64)>> {
        if !(MIN_LEVEL_3D..=22).contains(&z) || x >= 1 << z || y >= 1 << z || !focus.0.is_finite() || !focus.1.is_finite() || focus.0.abs() > 85.0 {
            return None;
        }
        if beyond_3d(focus, radius, z, x, y) {
            return None;
        }
        let world = (TILE_PX as f64) * f64::from(1u32 << z);
        let edge = 0..TILE_PX + 2;
        let at = |i: usize, first: u32| (f64::from(first) * TILE_PX as f64 + i as f64 - 0.5) / world;
        let lons: Vec<f64> = edge.clone().map(|c| wrap_lon(at(c, x) * 360.0 - 180.0)).collect();
        let lats: Vec<f64> = edge.map(|r| mercator_lat(at(r, y))).collect();
        let mut seen = self.seen_3d(z.min(MAX_LEVEL));
        let mut out = Vec::with_capacity(lats.len() * lons.len());
        for &lat in &lats {
            for &lon in &lons {
                let d = distance_m(focus, (lat, lon));
                out.push(((d < radius.m()).then(|| self.height_in(&mut seen, lat, lon)).flatten(), d));
            }
        }
        Some(out)
    }

    /// The lowest and highest ground in a view (degrees; `west` may be below -180 or `east`
    /// above 180 after panning around the world), sampled on a grid at the detail of tile
    /// `level` (the one the map shows, so its tiles' grids are reused). Squares in the view not
    /// in the folder start downloading, as the view's tiles would (they may be asked for after
    /// this); `downloading` says the view waits for some: ask again shortly.
    pub fn range(&self, west: f64, south: f64, east: f64, north: f64, level: u32) -> TerrainRange {
        let generation = self.settle_pending();
        let mut out = TerrainRange {
            min: None,
            max: None,
            known: 0.0,
            downloading: false,
            generation,
        };
        let finite = [west, south, east, north].iter().all(|v| v.is_finite());
        // Further out than the tiles are drawn the view covers too many squares to read (a
        // level-9 view on a large screen is a few degrees across).
        let size_ok = east > west && north > south && east - west <= 20.0 && north - south <= 20.0;
        if !finite || level < MIN_LEVEL || !size_ok {
            out.downloading = self.waiting();
            return out;
        }
        let k = detail(level.min(MAX_LEVEL));
        let (south, north) = (south.max(-85.0), north.min(85.0));
        let mut seen = self.seen(k, level.min(MAX_LEVEL));
        self.sample_range(&mut out, &mut seen, (south, north), (west, east), None);
        out.downloading = self.waiting();
        out
    }

    /// The lowest and highest ground within `radius` of (`lat`, `lon`): the 3D views' color
    /// scale, which follows the vehicle. Sampled as [`Self::range`] at the detail of tile `level`
    /// (from [`MIN_LEVEL_3D`]); squares within the circle start downloading. Water SRTM leaves
    /// out is not known here, as in [`Self::tile_3d`].
    pub fn range_around(&self, lat: f64, lon: f64, radius: Radius3d, level: u32) -> TerrainRange {
        let generation = self.settle_pending();
        let mut out = TerrainRange {
            min: None,
            max: None,
            known: 0.0,
            downloading: false,
            generation,
        };
        if lat.is_finite() && lon.is_finite() && lat.abs() <= 85.0 {
            let mut seen = self.seen_3d(level.clamp(MIN_LEVEL_3D, MAX_LEVEL));
            let dlat = (radius.m() / EARTH_RADIUS_M).to_degrees();
            let dlon = dlat / lat.to_radians().cos();
            self.sample_range(
                &mut out,
                &mut seen,
                (lat - dlat, lat + dlat),
                (lon - dlon, lon + dlon),
                Some(((lat, lon), radius)),
            );
        }
        out.downloading = self.waiting();
        out
    }

    /// Lowest, highest and the share known on a [`RANGE_SAMPLES`]² grid over the box, only the
    /// points within the circle (center, radius) when given.
    fn sample_range(
        &self,
        out: &mut TerrainRange,
        seen: &mut Seen,
        (south, north): (f64, f64),
        (west, east): (f64, f64),
        circle: Option<((f64, f64), Radius3d)>,
    ) {
        let (mut asked, mut found) = (0u32, 0u32);
        for i in 0..RANGE_SAMPLES {
            let lat = south + (north - south) * (i as f64 + 0.5) / RANGE_SAMPLES as f64;
            for j in 0..RANGE_SAMPLES {
                let lon = west + (east - west) * (j as f64 + 0.5) / RANGE_SAMPLES as f64;
                if circle.is_some_and(|(c, r)| distance_m(c, (lat, lon)) > r.m()) {
                    continue;
                }
                asked += 1;
                if let Some(h) = self.height_in(seen, lat, wrap_lon(lon)) {
                    found += 1;
                    out.min = Some(out.min.map_or(h, |m| m.min(h)));
                    out.max = Some(out.max.map_or(h, |m| m.max(h)));
                }
            }
        }
        out.known = if asked > 0 { f64::from(found) / f64::from(asked) } else { 0.0 };
    }

    /// Ground height at a point: the chosen dataset, else the other where the setting allows.
    fn height_in(&self, seen: &mut Seen, lat: f64, lon: f64) -> Option<f64> {
        let (first, then) = seen.order;
        match self.px(seen, first, lat, lon) {
            Px::Height(h) => Some(h),
            Px::Pending => None,
            Px::Gap => match then.map(|d| self.px(seen, d, lat, lon)) {
                Some(Px::Height(h)) => Some(h),
                _ => None,
            },
        }
    }

    fn px(&self, seen: &mut Seen, dataset: TerrainDataset, lat: f64, lon: f64) -> Px {
        match dataset {
            TerrainDataset::Srtm => self.srtm_px(seen, lat, lon),
            TerrainDataset::TerrainTiles => self.tiles_px(seen, lat, lon),
        }
    }

    /// From the SRTM squares this tile / range has looked at so far.
    fn srtm_px(&self, seen: &mut Seen, lat: f64, lon: f64) -> Px {
        let sq = (lat.floor() as i32, lon.floor() as i32);
        let cover = match seen.covers.iter().find(|(s, _)| *s == sq) {
            Some((_, c)) => c.clone(),
            None => {
                let c = self.cover(sq, seen.k, seen.fetch);
                seen.covers.push((sq, c.clone()));
                c
            }
        };
        match cover {
            Cover::Grid(g) => g.sample(lat - f64::from(sq.0), lon - f64::from(sq.1)).map_or(Px::Gap, Px::Height),
            Cover::Ocean => seen.ocean.map_or(Px::Gap, Px::Height),
            Cover::Pending => Px::Pending,
            Cover::Unknown => Px::Gap,
        }
    }

    /// From the Terrain Tile of level `seen.z` under the point (its pixel: a tile at the same
    /// level is the same grid). Sea floor is sea level, as SRTM's ocean.
    fn tiles_px(&self, seen: &mut Seen, lat: f64, lon: f64) -> Px {
        let Some(p) = terrain_tiles::pixel_of(seen.z, lat, lon) else { return Px::Gap };
        let (heights, pending) = match seen.tiles.iter().find(|(key, _, _)| *key == p.key) {
            Some((_, h, pending)) => (h.clone(), *pending),
            None => {
                let (h, pending) = match self.sources.tiles().tile(p.key, seen.fetch) {
                    TileAnswer::Ready(h) => (Some(h), false),
                    TileAnswer::Downloading => {
                        self.state.lock().unwrap().pending_tiles.insert(p.key);
                        (None, true)
                    }
                    TileAnswer::Missing | TileAnswer::Offline => (None, false),
                };
                seen.tiles.push((p.key, h.clone(), pending));
                (h, pending)
            }
        };
        match heights {
            Some(h) => {
                let v = h.at(p.y as usize, p.x as usize);
                Px::Height(if v < terrain_tiles::SEA_BELOW { 0.0 } else { f64::from(v) })
            }
            None if pending => Px::Pending,
            None => Px::Gap,
        }
    }

    /// A square's grid at detail `k`: from the cache, else its `.hgt` file; a square not in the
    /// folder is asked of the SRTM lookup (downloaded when `fetch`).
    fn cover(&self, sq: Square, k: u32, fetch: bool) -> Cover {
        if sq.0.abs() >= 90 {
            return Cover::Unknown;
        }
        let srtm = self.sources.srtm();
        let dir = srtm.dir();
        {
            let mut st = self.state.lock().unwrap();
            follow_dir(&mut st, &dir);
            st.tick += 1;
            let tick = st.tick;
            if let Some(c) = st.grids.get_mut(&(sq, k)) {
                c.used = tick;
                return Cover::Grid(c.grid.clone());
            }
            if st.bad.contains(&sq) {
                return Cover::Unknown;
            }
        }
        // Read outside the lock: other tiles keep drawing meanwhile.
        if let Ok(bytes) = std::fs::read(hgt_path(&dir, sq)) {
            let grid = thin(&bytes, k).map(Arc::new);
            let mut st = self.state.lock().unwrap();
            if st.dir != dir {
                return Cover::Unknown; // the folder changed meanwhile
            }
            let Some(grid) = grid else {
                st.bad.insert(sq);
                return Cover::Unknown;
            };
            return Cover::Grid(insert(&mut st, (sq, k), grid, CACHE_BYTES));
        }
        // Not in the folder: the terrain code downloads it (or knows it is ocean).
        match srtm.lookup(f64::from(sq.0) + 0.5, f64::from(sq.1) + 0.5, fetch) {
            Terrain::Ocean => Cover::Ocean,
            // Height: the file arrived just now; the next range() sees it and reloads.
            Terrain::Downloading | Terrain::Height(_) => {
                self.state.lock().unwrap().pending.insert(sq);
                Cover::Pending
            }
            Terrain::Missing | Terrain::Offline => Cover::Unknown,
        }
    }

    /// Drop the squares that are no longer downloading; `generation` goes up when one arrived
    /// (or failed: the tiles are asked for again, which tries again after the pause). Returns
    /// the generation, which also counts changes of the terrain setting.
    fn settle_pending(&self) -> u64 {
        let srtm = self.sources.srtm();
        let dir = srtm.dir();
        let (pending, pending_tiles): (Vec<Square>, Vec<TileKey>) = {
            let st = self.state.lock().unwrap();
            (st.pending.iter().copied().collect(), st.pending_tiles.iter().copied().collect())
        };
        let settled: Vec<Square> = pending
            .into_iter()
            .filter(|&sq| {
                // The file first: a lookup would load the square into Srtm's own cache.
                hgt_path(&dir, sq).is_file() || srtm.lookup(f64::from(sq.0) + 0.5, f64::from(sq.1) + 0.5, false) != Terrain::Downloading
            })
            .collect();
        let tiles = self.sources.tiles();
        let settled_tiles: Vec<TileKey> = pending_tiles
            .into_iter()
            .filter(|&key| !matches!(tiles.tile(key, false), TileAnswer::Downloading))
            .collect();
        let mut st = self.state.lock().unwrap();
        follow_dir(&mut st, &dir);
        let before = st.pending.len() + st.pending_tiles.len();
        st.pending.retain(|sq| !settled.contains(sq));
        st.pending_tiles.retain(|key| !settled_tiles.contains(key));
        if st.pending.len() + st.pending_tiles.len() < before {
            st.generation += 1;
        }
        st.generation + self.sources.revision()
    }

    /// Terrain the overlay waits for.
    fn waiting(&self) -> bool {
        let st = self.state.lock().unwrap();
        !st.pending.is_empty() || !st.pending_tiles.is_empty()
    }
}

fn hgt_path(dir: &Path, sq: Square) -> PathBuf {
    dir.join(format!("{}.hgt", tile_name(sq.0, sq.1)))
}

/// Another terrain folder (SYSTEM > Settings): forget everything read from the old one.
fn follow_dir(st: &mut State, dir: &Path) {
    if st.dir != dir {
        st.dir = dir.to_path_buf();
        st.grids.clear();
        st.bytes = 0;
        st.bad.clear();
        st.pending.clear();
        st.pending_tiles.clear();
    }
}

/// Cache a grid (unless another thread just did), dropping the least recently used beyond
/// `budget` bytes ([`CACHE_BYTES`]). Returns the cached one.
fn insert(st: &mut State, key: (Square, u32), grid: Arc<Grid>, budget: usize) -> Arc<Grid> {
    st.tick += 1;
    let tick = st.tick;
    if let Some(c) = st.grids.get_mut(&key) {
        c.used = tick;
        return c.grid.clone();
    }
    st.bytes += grid.data.len() * 2;
    st.grids.insert(
        key,
        Cached {
            grid: grid.clone(),
            used: tick,
        },
    );
    while st.bytes > budget && st.grids.len() > 1 {
        let Some(oldest) = st.grids.iter().filter(|(k, _)| **k != key).min_by_key(|(_, c)| c.used).map(|(k, _)| *k) else {
            break;
        };
        if let Some(c) = st.grids.remove(&oldest) {
            st.bytes -= c.grid.data.len() * 2;
        }
    }
    grid
}

/// The detail tile level `z` needs: samples about 2^k arc-seconds apart (a pixel's width).
fn detail(z: u32) -> u32 {
    let arcsec = 360.0 * 3600.0 / (TILE_PX as f64 * f64::from(1u32 << z));
    arcsec.log2().floor().max(0.0) as u32
}

/// An `.hgt` file's samples at detail `k`: every `step`th of a 1" (3601²) or 3" (1201²) tile,
/// `step` a power of two up to 16 that keeps them at most 2^k arc-seconds apart.
fn thin(bytes: &[u8], k: u32) -> Option<Grid> {
    let size = match bytes.len() {
        n if n == 3601 * 3601 * 2 => 3601,
        n if n == 1201 * 1201 * 2 => 1201,
        _ => return None,
    };
    let spacing = 3600 / (size - 1); // arc-seconds: 1 or 3
    let mut step = 1;
    while step < 16 && step * 2 * spacing <= 1 << k && (size - 1) % (step * 2) == 0 {
        step *= 2;
    }
    let out = (size - 1) / step + 1;
    let mut data = Vec::with_capacity(out * out);
    for r in 0..out {
        let row = r * step * size;
        for c in 0..out {
            let i = (row + c * step) * 2;
            data.push(i16::from_be_bytes([bytes[i], bytes[i + 1]]));
        }
    }
    // Every 2nd column is kept when thinned, so doubled columns only matter at full detail.
    let doubled = step == 1 && doubled_columns(&data, out);
    Some(Grid { size: out, data, doubled })
}

/// Whether a square repeats its samples along the rows: coarser data (~2" east-west) stretched
/// to a 1" file by repeating samples, mostly in pairs. Seen in terrain.ardupilot.org's SRTM1
/// N33W106: 54 % of east neighbors equal against 17 % of north ones (real 1" data: about the
/// same both ways). Every pair makes a step that the hill shading draws as a vertical stripe.
fn doubled_columns(data: &[i16], size: usize) -> bool {
    let (mut east, mut north) = (0usize, 0usize);
    for r in (0..size - 1).step_by(7) {
        for c in 0..size - 1 {
            let v = data[r * size + c];
            east += usize::from(v == data[r * size + c + 1]);
            north += usize::from(v == data[(r + 1) * size + c]);
        }
    }
    let samples = size.div_ceil(7) * (size - 1);
    east * 10 > samples * 3 && east > north * 2
}

impl Grid {
    /// The sample at (r, c), m; `None` for a void. In a square with doubled columns, smoothed
    /// along the row ([1, 2, 1] / 4), which turns each pair's step into a ramp; never on the
    /// square's east and west edges, which the neighboring squares share.
    fn value(&self, r: usize, c: usize) -> Option<f64> {
        let at = |c: usize| self.data[r * self.size + c];
        let v = at(c);
        if v == VOID {
            return None;
        }
        if !self.doubled || c == 0 || c == self.size - 1 {
            return Some(f64::from(v));
        }
        let (w, e) = (at(c - 1), at(c + 1));
        if w == VOID || e == VOID {
            return Some(f64::from(v));
        }
        Some((f64::from(w) + 2.0 * f64::from(v) + f64::from(e)) / 4.0)
    }

    /// Height at a point given as its fraction of the square (0..1 north and east of its
    /// south-west corner). `None` next to a void.
    ///
    /// A cubic B-spline of the samples: heights are whole meters, so on gentle slopes
    /// neighboring samples are often equal, and bilinear heights make flat runs and kinks that
    /// the hill shading draws as stripes when zoomed in. Within 2 samples of the square's edge it
    /// blends to bilinear, which the next square matches exactly (they share edge samples).
    fn sample(&self, f_lat: f64, f_lon: f64) -> Option<f64> {
        let n = (self.size - 1) as f64;
        let row = ((1.0 - f_lat) * n).clamp(0.0, n); // row 0 is the north edge
        let col = (f_lon * n).clamp(0.0, n);
        let linear = self.bilinear(row, col)?;
        let edge = row.min(n - row).min(col).min(n - col);
        if edge <= 1.0 {
            return Some(linear);
        }
        let smooth = self.bspline(row, col).unwrap_or(linear);
        Some(linear + (smooth - linear) * (edge - 1.0).min(1.0))
    }

    /// Cubic B-spline at (row, col), at least one sample inside the edge.
    fn bspline(&self, row: f64, col: f64) -> Option<f64> {
        let weights = |t: f64| {
            let t2 = t * t;
            let t3 = t2 * t;
            [
                (1.0 - t).powi(3) / 6.0,
                (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0,
                (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0,
                t3 / 6.0,
            ]
        };
        let (r0, c0) = (row.floor() as usize, col.floor() as usize);
        let (wr, wc) = (weights(row - r0 as f64), weights(col - c0 as f64));
        let mut h = 0.0;
        for (i, wr) in wr.iter().enumerate() {
            let r = (r0 + i - 1).min(self.size - 1);
            for (j, wc) in wc.iter().enumerate() {
                h += wr * wc * self.value(r, (c0 + j - 1).min(self.size - 1))?;
            }
        }
        Some(h)
    }

    /// Bilinear height at (row, col) in samples. `None` next to a void.
    fn bilinear(&self, row: f64, col: f64) -> Option<f64> {
        let (r0, c0) = (row.floor() as usize, col.floor() as usize);
        let (r1, c1) = ((r0 + 1).min(self.size - 1), (c0 + 1).min(self.size - 1));
        let corners = [self.value(r0, c0)?, self.value(r0, c1)?, self.value(r1, c0)?, self.value(r1, c1)?];
        let (fr, fc) = (row - r0 as f64, col - c0 as f64);
        let top = corners[0] * (1.0 - fc) + corners[1] * fc;
        let bottom = corners[2] * (1.0 - fc) + corners[3] * fc;
        Some(top * (1.0 - fr) + bottom * fr)
    }
}

/// Latitude of a point `t` of the way down a Web Mercator world (0 = north edge).
fn mercator_lat(t: f64) -> f64 {
    (std::f64::consts::PI * (1.0 - 2.0 * t)).sinh().atan().to_degrees()
}

fn wrap_lon(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

/// Ground `h` eased into the `plane` over the last
/// [`Radius3d::fade`] of the radius: `edge` is [`Radius3d::edge`] there (0 within, 1 at the edge).
fn faded(h: f64, plane: f64, edge: f64) -> f64 {
    h + (plane - h) * edge
}

/// Whether tile `z/x/y` lies wholly beyond `radius` of the 3D views' `focus`.
fn beyond_3d(focus: (f64, f64), radius: Radius3d, z: u32, x: u32, y: u32) -> bool {
    let n = f64::from(1u32 << z);
    // The tile's nearest point to the focus (close enough at these distances).
    let (north, south) = (mercator_lat(f64::from(y) / n), mercator_lat(f64::from(y + 1) / n));
    let (west, east) = (f64::from(x) / n * 360.0 - 180.0, f64::from(x + 1) / n * 360.0 - 180.0);
    // The tile's copy nearest the focus: across the antimeridian it is a world away.
    let shift = ((focus.1 - (west + east) / 2.0) / 360.0).round() * 360.0;
    let (west, east) = (west + shift, east + shift);
    distance_m(focus, (focus.0.clamp(south, north), focus.1.clamp(west, east))) > radius.m()
}

/// Great-circle distance between two (lat, lon) points, m.
fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let (dla, dlo) = (la2 - la1, (b.1 - a.1).to_radians());
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * h.sqrt().min(1.0).asin()
}

/// Mapzen Terrarium: height + 32768 = R·256 + G + B/256.
fn terrarium(h: f64) -> [u8; 3] {
    let v = (h + 32768.0).clamp(0.0, 65535.0 + 255.0 / 256.0);
    let whole = v.floor() as u32;
    [(whole >> 8) as u8, (whole & 0xff) as u8, ((v - v.floor()) * 256.0) as u8]
}

/// An 8-bit RGB PNG (no filtering, fast deflate: these never leave the PC).
fn png_rgb(width: usize, height: usize, rgb: &[u8]) -> Vec<u8> {
    png(width, height, 3, rgb)
}

/// An 8-bit RGBA PNG (straight alpha), as [`png_rgb`].
pub(crate) fn png_rgba(width: usize, height: usize, rgba: &[u8]) -> Vec<u8> {
    png(width, height, 4, rgba)
}

/// `channels`: 3 (RGB) or 4 (RGBA).
fn png(width: usize, height: usize, channels: usize, pixels: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width * channels + 1) * height);
    for row in pixels.chunks_exact(width * channels) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::with_capacity(raw.len() / 2), flate2::Compression::fast());
    // Writing into a Vec cannot fail.
    let idat = z.write_all(&raw).and_then(|_| z.finish()).unwrap_or_default();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    // 8 bits, RGB (2) or RGBA (6), deflate, no filter method, no interlace.
    ihdr.extend_from_slice(&[8, if channels == 4 { 6 } else { 2 }, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", &ihdr[..]), (b"IDAT", &idat[..]), (b"IEND", &[][..])] {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// A 3" tile whose height is 100 m + 1 m per sample east, with a void at its south-east
    /// corner.
    fn ramp_tile() -> Vec<u8> {
        let mut out = Vec::with_capacity(1201 * 1201 * 2);
        for r in 0..1201 {
            for c in 0..1201 {
                let h: i16 = if r == 1200 && c == 1200 { VOID } else { 100 + c as i16 };
                out.extend_from_slice(&h.to_be_bytes());
            }
        }
        out
    }

    fn heatmap(name: &str) -> (TerrainHeatmap, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mcs-heatmap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sources = Arc::new(TerrainSources::new(
            Arc::new(crate::srtm::Srtm::new(dir.clone())),
            Arc::new(crate::terrain_tiles::TerrainTiles::new(dir.join("terrarium"))),
        ));
        sources.set_online(false); // tests never download
        (TerrainHeatmap::new(sources), dir)
    }

    /// Decode what png_rgb wrote (one IDAT, no filtering) back to RGB.
    fn unpng(png: &[u8]) -> Vec<u8> {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let (mut i, mut idat) = (8, Vec::new());
        while i < png.len() {
            let len = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
            let kind = &png[i + 4..i + 8];
            let data = &png[i + 8..i + 8 + len];
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(data);
            assert_eq!(crc.sum().to_be_bytes(), png[i + 8 + len..i + 12 + len], "chunk CRC");
            if kind == b"IDAT" {
                idat.extend_from_slice(data);
            }
            i += 12 + len;
        }
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(&idat[..]).read_to_end(&mut raw).unwrap();
        raw.chunks_exact(TILE_PX * 3 + 1).flat_map(|row| row[1..].to_vec()).collect()
    }

    fn unterrarium(p: &[u8]) -> f64 {
        f64::from(p[0]) * 256.0 + f64::from(p[1]) + f64::from(p[2]) / 256.0 - 32768.0
    }

    #[test]
    fn encodes_terrarium() {
        for h in [0.0, 8848.5, -430.25, NO_DATA] {
            assert_eq!(unterrarium(&terrarium(h)), h);
        }
    }

    #[test]
    fn thins_to_the_detail_a_level_needs() {
        // Level 9 pixels are ~10" wide: a 3" tile keeps every 2nd sample, a 1" tile every 8th.
        assert_eq!(detail(9), 3);
        assert_eq!(detail(12), 0);
        assert_eq!(detail(14), 0);
        let g = thin(&ramp_tile(), detail(9)).unwrap();
        assert_eq!(g.size, 601);
        assert_eq!(g.data[1], 102); // the 3rd sample of the row
        assert_eq!(thin(&ramp_tile(), 0).unwrap().size, 1201);
        assert!(thin(&[0; 100], 0).is_none());
    }

    #[test]
    fn draws_tiles_from_the_terrain_folder() {
        let (h, dir) = heatmap("tile");
        std::fs::write(dir.join("N41W088.hgt"), ramp_tile()).unwrap();
        // Level 12 tile 1050/1522 lies inside N41W088 (lon -87.71…-87.62, lat 41.84…41.90).
        let rgb = unpng(&h.tile(12, 1050, 1522).expect("a tile"));
        assert_eq!(rgb.len(), TILE_PX * TILE_PX * 3);
        let west = unterrarium(&rgb[0..3]);
        let east = unterrarium(&rgb[(TILE_PX - 1) * 3..TILE_PX * 3]);
        // 100 m + 1 m per 3" east of -88°.
        let expect = |lon: f64| 100.0 + (lon + 88.0) * 1200.0;
        let lon_of = |px: f64| (1050.0 * 256.0 + px) / (256.0 * 4096.0) * 360.0 - 180.0;
        assert!((west - expect(lon_of(0.5))).abs() < 0.05, "{west}");
        assert!((east - expect(lon_of(255.5))).abs() < 0.05, "{east}");
        // Nothing known under a tile: none (the map draws nothing there).
        assert!(h.tile(12, 0, 0).is_none());
        // Outside the levels drawn.
        assert!(h.tile(8, 131, 190).is_none());
        assert!(h.tile(15, 0, 0).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn leaves_out_squares_it_does_not_have() {
        let (h, dir) = heatmap("edge");
        std::fs::write(dir.join("N41W088.hgt"), ramp_tile()).unwrap();
        // Level 9 tile 130/190 straddles -88° (lon -88.59…-87.89): W089 is missing.
        let rgb = unpng(&h.tile(9, 130, 190).expect("a tile"));
        let row = 100 * TILE_PX * 3; // a row inside lat 41…42
        assert_eq!(unterrarium(&rgb[row..row + 3]), NO_DATA);
        assert!(unterrarium(&rgb[row + (TILE_PX - 1) * 3..row + TILE_PX * 3]) > 100.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn finds_the_range_of_a_view() {
        let (h, dir) = heatmap("range");
        std::fs::write(dir.join("N41W088.hgt"), ramp_tile()).unwrap();
        let r = h.range(-87.75, 41.5, -87.25, 41.6, 11);
        let (min, max) = (r.min.unwrap(), r.max.unwrap());
        // Samples run from 0.5/48 to 47.5/48 of the way across the view.
        assert!((min - (100.0 + (0.25 + 0.5 / 48.0 * 0.5) * 1200.0)).abs() < 1.0, "{min}");
        assert!((max - (100.0 + (0.75 - 0.5 / 48.0 * 0.5) * 1200.0)).abs() < 1.0, "{max}");
        assert!(!r.downloading);
        // A view past the antimeridian wraps; a view of nothing known has no range.
        let wrapped = h.range(-87.75 - 360.0, 41.5, -87.25 - 360.0, 41.6, 11);
        assert!((wrapped.min.unwrap() - min).abs() < 1e-6 && (wrapped.max.unwrap() - max).abs() < 1e-6);
        assert_eq!(h.range(10.0, 41.5, 10.5, 41.6, 11).min, None);
        // Too far out to read: no range.
        assert_eq!(h.range(-87.75, 41.5, -87.25, 41.6, 8).min, None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn fades_3d_terrain_into_the_plane() {
        let r = Radius3d::DEFAULT;
        let at = |d: f64| faded(500.0, 100.0, r.edge(d));
        let edge = RADIUS_3D_M - FADE_3D_M;
        assert_eq!(at(0.0), 500.0);
        assert_eq!(at(edge), 500.0);
        assert!((at(edge + FADE_3D_M / 2.0) - 300.0).abs() < 1e-9);
        assert_eq!(at(RADIUS_3D_M), 100.0);
        // Steady: never past either end.
        let mut last = 500.0;
        for i in 0..=100 {
            let h = at(edge + FADE_3D_M * f64::from(i) / 100.0);
            assert!(h <= last && h >= 100.0);
            last = h;
        }
    }

    #[test]
    fn keeps_the_3d_radius_within_its_limits() {
        assert_eq!(Radius3d::new(50_000.0).m(), 50_000.0);
        assert_eq!(Radius3d::new(1.0).m(), MIN_RADIUS_3D_M);
        assert_eq!(Radius3d::new(1e9).m(), MAX_RADIUS_3D_M);
        assert_eq!(Radius3d::new(f64::NAN), Radius3d::DEFAULT);
        assert_eq!(Radius3d::new(f64::INFINITY), Radius3d::DEFAULT);
        // The easing is at most a third of a small radius, the full stretch of a large one.
        assert_eq!(Radius3d::new(6_000.0).fade(), 2_000.0);
        assert_eq!(Radius3d::new(90_000.0).fade(), FADE_3D_M);
        let small = Radius3d::new(6_000.0);
        assert_eq!(small.edge(4_000.0), 0.0);
        assert!((small.edge(5_000.0) - 0.5).abs() < 1e-9);
        assert_eq!(small.edge(6_000.0), 1.0);
        // In a tile URL: the radius may be left out.
        assert_eq!(Radius3d::parse_focus("41.5,-87.5"), Some(((41.5, -87.5), Radius3d::DEFAULT)));
        assert_eq!(Radius3d::parse_focus("41.5,-87.5,60000"), Some(((41.5, -87.5), Radius3d::new(60_000.0))));
        assert_eq!(Radius3d::parse_focus("41.5,-87.5,9e9"), Some(((41.5, -87.5), Radius3d::new(MAX_RADIUS_3D_M))));
        assert_eq!(Radius3d::parse_focus("41.5"), None);
        assert_eq!(Radius3d::parse_focus("41.5,x"), None);
        assert_eq!(Radius3d::parse_focus("41.5,-87.5,x"), None);
        assert_eq!(Radius3d::parse_focus("41.5,-87.5,1,2"), None);
    }

    #[test]
    fn reads_3d_terrain_only_within_the_radius() {
        let (h, dir) = heatmap("3d");
        std::fs::write(dir.join("N41W088.hgt"), ramp_tile()).unwrap();
        std::fs::write(dir.join("N41W089.hgt"), ramp_tile()).unwrap();
        let focus = (41.5, -87.5);
        let plane = h.plane_3d(focus);
        assert!((plane - (100.0 + 0.5 * 1200.0)).abs() < 20.0, "{plane}");
        // Level 12 tile 1050/1522 (lat 41.84…41.90) is ~38 km from the focus: all plane, though
        // the maps' layer has the ground there; around a focus inside it, it is the ground.
        assert!(h.tile(12, 1050, 1522).is_some());
        let r = Radius3d::DEFAULT;
        let far = unpng(&h.tile_3d(focus, r, 12, 1050, 1522).expect("a tile beyond"));
        assert!(far.as_chunks::<3>().0.iter().all(|p| unterrarium(p) == plane));
        let near = unpng(&h.tile_3d((41.87, -87.66), r, 12, 1050, 1522).unwrap());
        assert!(near.as_chunks::<3>().0.iter().any(|p| unterrarium(p) != plane));
        // A larger radius reaches it from the same focus; a smaller one leaves out what 30 km had.
        let wide = unpng(&h.tile_3d(focus, Radius3d::new(60_000.0), 12, 1050, 1522).unwrap());
        assert!(wide.as_chunks::<3>().0.iter().any(|p| unterrarium(p) != plane));
        // From ~7.5 km west of the tile (lon -87.71…-87.63): ground within 30 km, plane within 5.
        let west = (41.87, -87.80);
        let at30 = unpng(&h.tile_3d(west, r, 12, 1050, 1522).unwrap());
        assert!(at30.as_chunks::<3>().0.iter().any(|p| unterrarium(p) != h.plane_3d(west)));
        let at5 = unpng(&h.tile_3d(west, Radius3d::new(5_000.0), 12, 1050, 1522).unwrap());
        assert!(at5.as_chunks::<3>().0.iter().all(|p| unterrarium(p) == h.plane_3d(west)));
        // Level 8 (one below the maps'): tile 65/95 (lon -88.59…-87.19) holds the focus.
        assert!(h.tile(8, 65, 95).is_none());
        let rgb = unpng(&h.tile_3d(focus, r, 8, 65, 95).expect("a level-8 tile"));
        let world = 256.0 * 256.0;
        let col = ((focus.1 + 180.0) / 360.0 * world - 65.0 * 256.0) as usize;
        let row = (0..TILE_PX)
            .min_by(|&a, &b| {
                let lat = |r: usize| (mercator_lat((95.0 * 256.0 + r as f64 + 0.5) / world) - focus.0).abs();
                lat(a).total_cmp(&lat(b))
            })
            .unwrap();
        let at = |r: usize, c: usize| unterrarium(&rgb[(r * TILE_PX + c) * 3..(r * TILE_PX + c) * 3 + 3]);
        assert!((at(row, col) - (100.0 + 0.5 * 1200.0)).abs() < 20.0, "{}", at(row, col));
        // The west edge (in N41W089, ~75 km away) is the plane although the file is there.
        assert_eq!(at(row, 0), plane);
        // Bad focus or out of levels: nothing.
        assert!(h.tile_3d((f64::NAN, 0.0), r, 8, 65, 95).is_none());
        assert!(h.tile_3d(focus, r, 7, 32, 47).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_3d_terrain_across_the_antimeridian() {
        let (h, dir) = heatmap("3d-wrap");
        std::fs::write(dir.join("N00E179.hgt"), ramp_tile()).unwrap();
        // ~11 km west of the antimeridian's far side: level 8 tile 255/127 (lon 178.59…180,
        // lat 0…1.4) is next to it, not a world away.
        let focus = (0.5, -179.9);
        let plane = h.plane_3d(focus);
        let rgb = unpng(&h.tile_3d(focus, Radius3d::DEFAULT, 8, 255, 127).expect("a tile"));
        assert!(rgb.as_chunks::<3>().0.iter().any(|p| unterrarium(p) > plane + 50.0));
        // A focus past ±180 (a view panned around the world) is the same place.
        std::fs::write(dir.join("N00W180.hgt"), ramp_tile()).unwrap();
        assert_eq!(h.plane_3d((0.5, 180.1)), h.plane_3d((0.5, -179.9)));
        assert!(h.plane_3d((0.5, 180.1)) > 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn water_srtm_leaves_out_is_sea_level_on_the_maps_only() {
        let (h, dir) = heatmap("ocean");
        // A lake may be far above the sea: the 3D views leave it to the plane (and the range).
        let ocean = |mut seen: Seen| {
            seen.covers.push(((0, 0), Cover::Ocean));
            h.height_in(&mut seen, 0.5, 0.5)
        };
        assert_eq!(ocean(h.seen(0, 12)), Some(0.0));
        assert_eq!(ocean(h.seen_3d(12)), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn finds_the_range_within_the_radius() {
        let (h, dir) = heatmap("around");
        std::fs::write(dir.join("N41W088.hgt"), ramp_tile()).unwrap();
        // 30 km at 41.5° N is ±0.36° of longitude: 100 m + 1 m per 3" east of -88°.
        let d = Radius3d::DEFAULT;
        let r = h.range_around(41.5, -87.5, d, 12);
        let (min, max) = (r.min.unwrap(), r.max.unwrap());
        assert!((min - (100.0 + 0.14 * 1200.0)).abs() < 30.0, "{min}");
        assert!((max - (100.0 + 0.86 * 1200.0)).abs() < 30.0, "{max}");
        assert_eq!(r.known, 1.0);
        // 10 km is ±0.12°: a narrower range.
        let close = h.range_around(41.5, -87.5, Radius3d::new(10_000.0), 12);
        assert!((close.min.unwrap() - (100.0 + 0.38 * 1200.0)).abs() < 30.0, "{:?}", close.min);
        assert!((close.max.unwrap() - (100.0 + 0.62 * 1200.0)).abs() < 30.0, "{:?}", close.max);
        // Half the circle over a square that isn't there: half known.
        let half = h.range_around(41.5, -87.0, d, 12);
        assert!((half.known - 0.5).abs() < 0.1, "{}", half.known);
        assert_eq!(h.range_around(f64::NAN, 0.0, d, 12).known, 0.0);
        // The maps' range says how much of the view is known too.
        assert_eq!(h.range(-87.75, 41.5, -87.25, 41.6, 11).known, 1.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn keeps_its_cache_within_budget() {
        let mut st = State {
            dir: PathBuf::new(),
            grids: HashMap::new(),
            bytes: 0,
            tick: 0,
            bad: HashSet::new(),
            pending: HashSet::new(),
            pending_tiles: HashSet::new(),
            generation: 0,
        };
        let grid = || {
            Arc::new(Grid {
                size: 101,
                data: vec![0; 101 * 101],
                doubled: false,
            })
        };
        let budget = 101 * 101 * 2 * 5;
        for lon in 0..20 {
            insert(&mut st, ((0, lon), 0), grid(), budget);
        }
        assert_eq!(st.grids.len(), 5);
        assert!(st.bytes <= budget);
        assert!(st.grids.contains_key(&((0, 19), 0)), "the newest stays");
        assert!(!st.grids.contains_key(&((0, 0), 0)), "the oldest went");
    }

    #[test]
    fn smooths_whole_meter_steps_and_keeps_square_edges() {
        // Steps of 1 m every 4 samples east (a gentle slope stored in whole meters).
        let size = 101;
        let data: Vec<i16> = (0..size * size).map(|i| ((i % size) / 4) as i16).collect();
        let g = Grid { size, data, doubled: false };
        let n = (size - 1) as f64;
        let at = |col: f64| g.sample(0.5, col / n).unwrap();
        // Samples 40-43 are all 10 m, 44 is 11 m: bilinear is flat from 42 to 43, the spline
        // already rises toward the step.
        assert_eq!(g.bilinear(50.0, 42.5), g.bilinear(50.0, 43.0));
        assert!(at(42.5) > 10.01 && at(43.0) > at(42.5) + 0.1, "{} {}", at(42.5), at(43.0));
        // On the edge: exactly the samples, as the neighboring square has them.
        assert_eq!(g.sample(0.5, 0.0), Some(0.0));
        assert_eq!(g.sample(0.5, 1.0), Some(25.0));
    }

    #[test]
    fn ramps_squares_with_doubled_columns() {
        // A 1" file holding 2" data: each sample twice along the row, rising 10 m a pair, and
        // rising 3 m a row north to south (no repeats that way).
        let mut bytes = Vec::with_capacity(3601 * 3601 * 2);
        for r in 0..3601 {
            for c in 0..3601 {
                bytes.extend_from_slice(&((c / 2 * 10 + r * 3) as i16).to_be_bytes());
            }
        }
        let g = thin(&bytes, 0).unwrap();
        assert!(g.doubled);
        // 0 0 10 10 20 → 2.5 7.5 12.5 (a ramp, not steps); the square's edges stay as they are.
        let row: Vec<f64> = (1..4).map(|c| g.value(0, c).unwrap()).collect();
        assert_eq!(row, vec![2.5, 7.5, 12.5]);
        assert_eq!(g.value(0, 0), Some(0.0));
        assert_eq!(g.value(0, 3600), Some(18000.0));
        // As N33W106: stretched 1.9 times (pairs, now and then a single), 1 in 6 north
        // neighbors equal. Flat both ways (whole-meter steps) is not stretched.
        let grid = |f: &dyn Fn(usize, usize) -> usize| (0..400 * 400).map(|i| f(i / 400, i % 400) as i16).collect::<Vec<_>>();
        assert!(doubled_columns(&grid(&|r, c| c * 10 / 19 * 7 + r * 5 / 6), 400));
        assert!(!doubled_columns(&grid(&|r, c| c / 2 + r / 2), 400));
        // Real 1" data, and thinned grids, are read as they are.
        assert!(!thin(&ramp_tile(), 0).unwrap().doubled);
        assert!(!thin(&bytes, 1).unwrap().doubled);
    }

    #[test]
    fn says_when_downloaded_terrain_arrived() {
        let (h, dir) = heatmap("arrived");
        let view = || h.range(-87.75, 41.5, -87.25, 41.6, 11);
        assert_eq!((view().min, view().generation), (None, 0));
        // A square the tiles left out while it downloaded (as Srtm::lookup answered then).
        h.state.lock().unwrap().pending.insert((41, -88));
        std::fs::write(dir.join("N41W088.hgt"), ramp_tile()).unwrap();
        let r = view();
        assert_eq!((r.generation, r.downloading), (1, false), "the maps load their tiles again");
        assert!(r.min.is_some());
        assert_eq!(view().generation, 1, "once");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn draws_the_chosen_dataset_and_fills_gaps_only_when_allowed() {
        use crate::terrain_source::{TerrainFillGaps, TerrainSettings};
        let (h, dir) = heatmap("dataset");
        // A Terrain Tile at 300 m where the SRTM folder has nothing.
        let tile = dir.join("terrarium").join("12").join("1050");
        std::fs::create_dir_all(&tile).unwrap();
        std::fs::write(tile.join("1522.png"), crate::terrain_tiles::tests::flat_png(300.0)).unwrap();
        let middle = |png: &[u8]| {
            let rgb = unpng(png);
            let i = (128 * TILE_PX + 128) * 3;
            unterrarium(&rgb[i..i + 3])
        };
        // SRTM only (the default): nothing known here.
        assert!(h.tile(12, 1050, 1522).is_none());
        let generation = h.range(-87.75, 41.5, -87.25, 41.6, 12).generation;
        // Terrain Tiles chosen: drawn from them, and the maps are told to reload.
        h.sources.set_settings(TerrainSettings {
            dataset: TerrainDataset::TerrainTiles,
            ..Default::default()
        });
        assert!(h.range(-87.75, 41.5, -87.25, 41.6, 12).generation > generation);
        assert_eq!(middle(&h.tile(12, 1050, 1522).unwrap()), 300.0);
        // SRTM chosen, the maps may fill its gaps: the tile fills in.
        h.sources.set_settings(TerrainSettings {
            dataset: TerrainDataset::Srtm,
            fill_gaps: TerrainFillGaps {
                maps: true,
                ..Default::default()
            },
        });
        assert_eq!(middle(&h.tile(12, 1050, 1522).unwrap()), 300.0);
        // Only the maps' box counts here.
        h.sources.set_settings(TerrainSettings {
            dataset: TerrainDataset::Srtm,
            fill_gaps: TerrainFillGaps {
                maps: false,
                mission: true,
                vehicle: true,
                sitl: true,
            },
        });
        assert!(h.tile(12, 1050, 1522).is_none());
        // Where SRTM has the square, it is what is drawn.
        std::fs::write(dir.join("N41W088.hgt"), ramp_tile()).unwrap();
        h.sources.set_settings(TerrainSettings {
            dataset: TerrainDataset::Srtm,
            fill_gaps: TerrainFillGaps {
                maps: true,
                ..Default::default()
            },
        });
        assert_ne!(middle(&h.tile(12, 1050, 1522).unwrap()), 300.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn follows_the_terrain_folder() {
        let (h, dir) = heatmap("switch");
        std::fs::write(dir.join("N41W088.hgt"), ramp_tile()).unwrap();
        assert!(h.tile(12, 1050, 1522).is_some());
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        h.sources.srtm().set_dir(other);
        assert!(h.tile(12, 1050, 1522).is_none(), "nothing cached from the old folder");
        let _ = std::fs::remove_dir_all(dir);
    }
}
