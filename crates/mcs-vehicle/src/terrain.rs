//! Answering the autopilot's terrain data requests (MAVLink TERRAIN_REQUEST → TERRAIN_DATA).
//!
//! ArduPilot keeps a terrain database on its SD card (`TERRAIN_ENABLE`) and fills it by asking
//! the ground station for the grid blocks around its position, home, and the mission and rally
//! points: at most one TERRAIN_REQUEST every 2 s per link, each a grid corner (south-west, 1e-7°),
//! a spacing (m, `TERRAIN_SPACING`) and a 56-bit mask of the 4×4 blocks it still lacks. Bit `b`
//! is the block `b / 8` blocks north and `b % 8` blocks east of the corner; TERRAIN_DATA carries
//! one block, heights in m MSL, `data[x * 4 + y]` with x north and y east. The vehicle asks again
//! for whatever didn't arrive, so a block MCS can't answer yet (its terrain square is still
//! downloading) is simply left out. Built from the MAVLink spec (`common.xml`) and ArduPilot's
//! documented behavior.
//!
//! Heights come from a [`TerrainSource`] the app gives the hub (SRTM, in mcs-map: this crate
//! doesn't depend on it). Lookups can read a large file, so they run on a sender thread of their
//! own, started when a request arrives and ended when there is nothing left to send, never on
//! the link's reader thread; that thread also paces the answers ([`SEND_GAP`]) so a slow radio
//! link keeps room for telemetry.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use serde::Serialize;

/// Blocks per grid: 7 north × 8 east.
const BLOCKS_NORTH: u8 = 7;
const BLOCKS_EAST: u8 = 8;
const BLOCKS: u8 = BLOCKS_NORTH * BLOCKS_EAST;
/// Points along each side of one block.
const BLOCK_SIDE: usize = 4;
/// Time between two TERRAIN_DATA messages: 30 a second (about 1.7 kB/s), one full grid in under
/// 2 s, the vehicle's request period.
pub const SEND_GAP: Duration = Duration::from_millis(33);
/// Requests waiting at most; the oldest is dropped (the vehicle asks again for what it still needs).
const MAX_JOBS: usize = 16;
/// An area MCS couldn't answer is listed this long after the vehicle last asked for it (it asks
/// every 2 s while it still needs it).
const AREA_KEEP: Duration = Duration::from_secs(10);

/// The ground height at a point, as the app's terrain data can give it.
#[derive(Debug, Clone, PartialEq)]
pub enum GroundHeight {
    /// Meters above mean sea level (sea: 0).
    Height(f64),
    /// Not available now; `area` names the piece of terrain data that is missing (e.g. the
    /// SRTM square `N41W088`).
    Unavailable { area: String, gap: TerrainGap },
}

/// Gives ground heights to answer the vehicle with. Never waits for the network: a missing
/// square is queued for download and answered [`TerrainGap::Downloading`].
pub type TerrainSource = Arc<dyn Fn(f64, f64) -> GroundHeight + Send + Sync>;

/// Why MCS can't send terrain for an area the vehicle asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TerrainGap {
    /// Being downloaded: MCS answers once it arrives.
    Downloading,
    /// Not in the terrain folder, and MCS can't download it (the maps' Online box is off, or
    /// the last download failed).
    Offline,
    /// The terrain data has no height there (a void, or an unreadable file).
    NoData,
}

/// An area of terrain data the vehicle asked for that MCS couldn't send (yet).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerrainArea {
    /// The source's name for it, e.g. the SRTM square `N41W088`.
    pub name: String,
    pub gap: TerrainGap,
}

/// What MCS has done about one vehicle's terrain requests since it connected.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerrainSupply {
    /// The vehicle has asked for terrain (TERRAIN_REQUEST) since it connected.
    pub requested: bool,
    /// 4×4 blocks of heights sent (TERRAIN_DATA).
    pub blocks_sent: u32,
    /// Areas it asked for in the last few seconds that MCS couldn't answer, by name.
    pub areas: Vec<TerrainArea>,
    /// MCS has no terrain source (never the case in the app; tests and tools).
    pub no_source: bool,
}

/// The vehicle's terrain database as it reports it (TERRAIN_REPORT, ArduPilot: with its
/// telemetry, for its own position).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerrainReport {
    /// Ground height under the vehicle, m MSL; None when its database has none there.
    pub terrain_height: Option<f32>,
    /// The vehicle's height above that ground, m; None when its database has none there.
    pub current_height: Option<f32>,
    /// Its grid spacing, m (`TERRAIN_SPACING`); 0 when it has no terrain where it is.
    pub spacing: u16,
    /// 4×4 blocks it still lacks (it asks the ground station for them).
    pub pending: u16,
    /// 4×4 blocks it holds in memory.
    pub loaded: u16,
    /// No TERRAIN_REPORT for [`crate::vehicle::TERRAIN_REPORT_STALE`]: these numbers are the last
    /// ones it sent, maybe no longer true where it is now (set at snapshot time; in log time while
    /// a log plays).
    pub stale: bool,
}

/// A reported height this far from 0 (m) is no height a vehicle could have: taken as unknown.
const MAX_HEIGHT_M: f32 = 100_000.0;

impl TerrainReport {
    pub fn from_mavlink(r: &apm::TERRAIN_REPORT_DATA) -> Self {
        // Spacing 0 = no data at this point (the heights are then 0, or an extrapolated guess).
        // 0, 0 = the vehicle has no position yet (ArduPilot then reports for 0, 0).
        let placed = r.lat != 0 || r.lon != 0;
        let known = |x: f32| (placed && r.spacing != 0 && x.is_finite() && x.abs() < MAX_HEIGHT_M).then_some(x);
        TerrainReport {
            terrain_height: known(r.terrain_height),
            current_height: known(r.current_height),
            spacing: r.spacing,
            pending: r.pending,
            loaded: r.loaded,
            stale: false,
        }
    }
}

/// A message for the user about terrain supply (the Messages panel), MAV_SEVERITY numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainNotice {
    pub sysid: u8,
    pub severity: u8,
    pub text: String,
}

/// Meters per 1e-7° of latitude in ArduPilot's flat-earth math.
const ARDUPILOT_M_PER_E7: f64 = 0.011_131_884_502_145_034;

/// ArduPilot's longitude scale at a latitude (1e-7°): its cosine, at least 0.01.
fn longitude_scale(lat_e7: f64) -> f64 {
    (lat_e7 * 1e-7).to_radians().cos().clamp(0.01, 1.0)
}

/// The south-west corner of the 1° square holding a coordinate (1e-7°).
fn degree_floor(v_e7: i32) -> f64 {
    (f64::from(v_e7) / 1e7).floor() * 1e7
}

/// Where the vehicle puts point (`x` north, `y` east, in grid spacings) of the grid whose corner
/// is `lat_e7`, `lon_e7`: in degrees. ArduPilot finds a point's place in its terrain grids from
/// its distance to the south-west corner of its 1° square (north: 1e-7° of latitude =
/// 0.011131884502145034 m; east: scaled by the cosine of the latitude halfway between that
/// corner and the point), not from the grid's corner, so the points are placed the same way.
pub fn grid_point(lat_e7: i32, lon_e7: i32, spacing: u16, x: u32, y: u32) -> (f64, f64) {
    let spacing = f64::from(spacing);
    let (ref_lat, ref_lon) = (degree_floor(lat_e7), degree_floor(lon_e7));
    // The grid corner's place in that square, in whole spacings (it is a whole number of blocks
    // from the square's corner; rounding drops ArduPilot's integer rounding of the corner).
    let corner_north = ((f64::from(lat_e7) - ref_lat) * ARDUPILOT_M_PER_E7 / spacing).round();
    let corner_east = ((f64::from(lon_e7) - ref_lon) * ARDUPILOT_M_PER_E7 * longitude_scale((ref_lat + f64::from(lat_e7)) / 2.0) / spacing).round();
    let lat = ref_lat + (corner_north + f64::from(x)) * spacing / ARDUPILOT_M_PER_E7;
    let lon = ref_lon + (corner_east + f64::from(y)) * spacing / (ARDUPILOT_M_PER_E7 * longitude_scale((ref_lat + lat) / 2.0));
    (lat * 1e-7, lon * 1e-7)
}

/// The 16 heights of block `gridbit` of the grid at `lat_e7`, `lon_e7` (TERRAIN_DATA order:
/// `x * 4 + y`, x north, y east), rounded to whole meters; the first point that can't be
/// answered stops it.
pub fn block_heights(source: &dyn Fn(f64, f64) -> GroundHeight, lat_e7: i32, lon_e7: i32, spacing: u16, gridbit: u8) -> Result<[i16; 16], TerrainArea> {
    let (bx, by) = (u32::from(gridbit / BLOCKS_EAST), u32::from(gridbit % BLOCKS_EAST));
    let side = BLOCK_SIDE as u32;
    let mut data = [0i16; 16];
    for (i, height) in data.iter_mut().enumerate() {
        let (x, y) = (i / BLOCK_SIDE, i % BLOCK_SIDE);
        let (lat, lon) = grid_point(lat_e7, lon_e7, spacing, bx * side + x as u32, by * side + y as u32);
        *height = match source(lat, lon) {
            GroundHeight::Height(h) if h.is_finite() => h.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16,
            // Named by its 1° square only: the name is logged, and a point would be a location.
            GroundHeight::Height(_) => {
                return Err(TerrainArea {
                    name: format!("{}°, {}°", lat.floor(), lon.floor()),
                    gap: TerrainGap::NoData,
                });
            }
            GroundHeight::Unavailable { area, gap } => return Err(TerrainArea { name: area, gap }),
        };
    }
    Ok(data)
}

/// One TERRAIN_REQUEST being answered.
struct Job {
    id: u64,
    sysid: u8,
    lat: i32,
    lon: i32,
    spacing: u16,
    /// Blocks asked for.
    mask: u64,
    /// Blocks sent since this job started (not sent again while it lasts: still in flight).
    sent: u64,
    /// Blocks tried and not available (tried again when asked for again).
    tried: u64,
}

#[derive(Default)]
struct VehicleSupply {
    requested: bool,
    blocks_sent: u32,
    /// Area name → why, and when the vehicle last needed it.
    areas: BTreeMap<String, (TerrainGap, Instant)>,
}

#[derive(Default)]
struct State {
    source: Option<TerrainSource>,
    jobs: VecDeque<Job>,
    next_id: u64,
    /// A sender thread is running.
    sending: bool,
    vehicles: BTreeMap<u8, VehicleSupply>,
}

/// The terrain requests of every vehicle on the link, and what was sent.
#[derive(Default)]
pub struct TerrainServer {
    state: Mutex<State>,
}

/// What the sender thread does next.
enum Step {
    Block {
        id: u64,
        sysid: u8,
        lat: i32,
        lon: i32,
        spacing: u16,
        gridbit: u8,
        source: TerrainSource,
    },
    Idle,
}

impl TerrainServer {
    /// The state, even after a panic elsewhere left the lock poisoned (it is never left half
    /// changed: worst case a request is answered twice).
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_source(&self, source: Option<TerrainSource>) {
        self.lock().source = source;
    }

    /// Forget every request and what was sent (the link closed).
    pub fn reset(&self) {
        let mut s = self.lock();
        s.jobs.clear();
        s.vehicles.clear();
    }

    /// The sender thread ended without finishing (it couldn't start, or panicked): drop the
    /// requests, so the next one starts a new sender.
    pub fn stopped(&self) {
        let mut s = self.lock();
        s.jobs.clear();
        s.sending = false;
    }

    /// A TERRAIN_REQUEST from vehicle `sysid`'s autopilot. Returns true when the caller must start
    /// a sender thread running [`TerrainServer::run`]. A request for a grid already being
    /// answered adds its blocks not sent yet to that one.
    pub fn request(&self, sysid: u8, r: &apm::TERRAIN_REQUEST_DATA) -> bool {
        let mut s = self.lock();
        s.vehicles.entry(sysid).or_default().requested = true;
        let mask = r.mask & ((1u64 << BLOCKS) - 1);
        if mask == 0 || r.grid_spacing == 0 || s.source.is_none() {
            return false;
        }
        let same = |j: &&mut Job| j.sysid == sysid && j.lat == r.lat && j.lon == r.lon && j.spacing == r.grid_spacing;
        if let Some(job) = s.jobs.iter_mut().find(same) {
            job.mask |= mask;
            job.tried &= !mask;
        } else {
            s.next_id += 1;
            let id = s.next_id;
            s.jobs.push_back(Job {
                id,
                sysid,
                lat: r.lat,
                lon: r.lon,
                spacing: r.grid_spacing,
                mask,
                sent: 0,
                tried: 0,
            });
            if s.jobs.len() > MAX_JOBS {
                s.jobs.pop_front();
            }
        }
        let start = !s.sending;
        s.sending = true;
        start
    }

    /// What MCS did for vehicle `sysid` (None: it never asked for terrain).
    pub fn supply(&self, sysid: u8) -> Option<TerrainSupply> {
        let s = self.lock();
        let v = s.vehicles.get(&sysid)?;
        Some(TerrainSupply {
            requested: v.requested,
            blocks_sent: v.blocks_sent,
            areas: v
                .areas
                .iter()
                .filter(|(_, (_, at))| at.elapsed() < AREA_KEEP)
                .map(|(name, (gap, _))| TerrainArea { name: name.clone(), gap: *gap })
                .collect(),
            no_source: s.source.is_none(),
        })
    }

    /// The sender thread's body: answers every queued request, one block per [`SEND_GAP`], and
    /// returns when none is left. `send` sends to the vehicle (false: not sent, e.g. the link
    /// closed, which ends this run); `changed` says the supply status changed; `notice` tells
    /// the user about an area MCS can't answer.
    pub fn run(&self, send: &dyn Fn(&MavMessage) -> bool, changed: &dyn Fn(), notice: &dyn Fn(TerrainNotice)) {
        loop {
            let Step::Block {
                id,
                sysid,
                lat,
                lon,
                spacing,
                gridbit,
                source,
            } = self.next_step()
            else {
                return;
            };
            let result = block_heights(&*source, lat, lon, spacing, gridbit);
            let sent = match &result {
                Ok(data) => {
                    let msg = MavMessage::TERRAIN_DATA(apm::TERRAIN_DATA_DATA {
                        lat,
                        lon,
                        grid_spacing: spacing,
                        data: *data,
                        gridbit,
                    });
                    if !send(&msg) {
                        // Link gone: the hub resets on disconnect; stop either way.
                        let mut s = self.lock();
                        s.jobs.clear();
                        s.sending = false;
                        return;
                    }
                    true
                }
                Err(_) => false,
            };
            let new_notice = {
                let mut s = self.lock();
                if let Some(job) = s.jobs.iter_mut().find(|j| j.id == id) {
                    if sent {
                        job.sent |= 1 << gridbit;
                    } else {
                        job.tried |= 1 << gridbit;
                    }
                }
                let v = s.vehicles.entry(sysid).or_default();
                match result {
                    Ok(_) => {
                        v.blocks_sent += 1;
                        None
                    }
                    Err(area) => {
                        let fresh = v.areas.get(&area.name).is_none_or(|(g, at)| *g != area.gap || at.elapsed() >= AREA_KEEP);
                        v.areas.insert(area.name.clone(), (area.gap, Instant::now()));
                        fresh.then_some(area)
                    }
                }
            };
            if let Some(area) = new_notice {
                log::info!("terrain for vehicle {sysid}: {} {:?}", area.name, area.gap);
                notice(notice_for(sysid, &area));
            }
            changed();
            if sent {
                std::thread::sleep(SEND_GAP);
            }
        }
    }

    /// The next block to look up, dropping finished requests; [`Step::Idle`] (and the sender
    /// marked stopped) when there is none.
    fn next_step(&self) -> Step {
        let mut s = self.lock();
        loop {
            let Some(job) = s.jobs.front() else {
                s.sending = false;
                return Step::Idle;
            };
            let left = job.mask & !job.sent & !job.tried;
            if left == 0 {
                s.jobs.pop_front();
                continue;
            }
            let Some(source) = s.source.clone() else {
                s.jobs.clear();
                continue;
            };
            let gridbit = left.trailing_zeros() as u8;
            return Step::Block {
                id: job.id,
                sysid: job.sysid,
                lat: job.lat,
                lon: job.lon,
                spacing: job.spacing,
                gridbit,
                source,
            };
        }
    }
}

/// What the Messages panel says when the vehicle needs terrain MCS can't send.
fn notice_for(sysid: u8, area: &TerrainArea) -> TerrainNotice {
    let (severity, text) = match area.gap {
        TerrainGap::Downloading => (6, format!("Terrain: downloading {} for vehicle {sysid}, which asked for it", area.name)),
        TerrainGap::Offline => (
            4,
            format!(
                "Terrain: vehicle {sysid} needs {}, which is not in the terrain folder, and MCS can't download it \
                 (the map's Online box is off, or there is no internet)",
                area.name
            ),
        ),
        TerrainGap::NoData => (4, format!("Terrain: vehicle {sysid} needs {}, where the terrain data has no height", area.name)),
    };
    TerrainNotice { sysid, severity, text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn an_impossible_height_is_unknown() {
        let r = |current_height| apm::TERRAIN_REPORT_DATA {
            lat: 1,
            lon: 1,
            spacing: 100,
            terrain_height: 180.0,
            current_height,
            ..Default::default()
        };
        assert_eq!(TerrainReport::from_mavlink(&r(42.0)).current_height, Some(42.0));
        assert_eq!(TerrainReport::from_mavlink(&r(3e38)).current_height, None);
        assert_eq!(TerrainReport::from_mavlink(&r(-3e38)).current_height, None);
    }

    #[test]
    fn grid_points_on_the_equator() {
        // 1 km north is 1000 / 0.011131884502145034 = 89832.0495 1e-7 degrees; east the same at 0°.
        let (lat, lon) = grid_point(0, 0, 100, 10, 0);
        assert!((lat - 0.008_983_204_95).abs() < 1e-9);
        assert_eq!(lon, 0.0);
        let (lat, lon) = grid_point(0, 0, 100, 0, 10);
        assert_eq!(lat, 0.0);
        assert!((lon - 0.008_983_204_95).abs() < 1e-9);
    }

    /// The grid corner as the vehicle works it out: its 1° square's corner moved `north`, `east`
    /// m (ArduPilot's Location offset: whole 1e-7°, longitude scaled halfway).
    fn vehicle_corner(ref_lat: i32, ref_lon: i32, north: f64, east: f64) -> (i32, i32) {
        let dlat = (north / ARDUPILOT_M_PER_E7) as i32;
        let dlon = (east / ARDUPILOT_M_PER_E7 / longitude_scale(f64::from(ref_lat) + f64::from(dlat) / 2.0)) as i32;
        (ref_lat + dlat, ref_lon + dlon)
    }

    /// Where the vehicle puts a point in its grids, in spacings north and east of its 1° square's
    /// corner (ArduPilot: distance from that corner, longitude scaled halfway, ÷ spacing).
    fn vehicle_index(lat: f64, lon: f64, spacing: f64) -> (f64, f64) {
        let (lat, lon) = (lat * 1e7, lon * 1e7);
        let (ref_lat, ref_lon) = ((lat / 1e7).floor() * 1e7, (lon / 1e7).floor() * 1e7);
        let north = (lat - ref_lat) * ARDUPILOT_M_PER_E7;
        let east = (lon - ref_lon) * ARDUPILOT_M_PER_E7 * longitude_scale((ref_lat + lat) / 2.0);
        (north / spacing, east / spacing)
    }

    #[test]
    fn grid_points_are_where_the_vehicle_looks() {
        // Grids far into their square (where an offset from the grid's corner drifts by meters;
        // still inside it at 64°, as the vehicle's grids always are),
        // in every hemisphere; the points must land on their index, as the vehicle computes it.
        for (ref_lat, ref_lon) in [(41, -88), (-36, 149), (0, 0), (64, 21)] {
            for spacing in [30u16, 100] {
                for (gx, gy) in [(0u32, 0u32), (13, 9), (40, 15)] {
                    let (n0, e0) = (gx * 24, gy * 28);
                    let (lat, lon) = vehicle_corner(
                        ref_lat * 10_000_000,
                        ref_lon * 10_000_000,
                        f64::from(n0 * u32::from(spacing)),
                        f64::from(e0 * u32::from(spacing)),
                    );
                    for (x, y) in [(0u32, 0u32), (27, 0), (0, 31), (13, 17), (27, 31)] {
                        let (plat, plon) = grid_point(lat, lon, spacing, x, y);
                        let (n, e) = vehicle_index(plat, plon, f64::from(spacing));
                        let want = (f64::from(n0 + x), f64::from(e0 + y));
                        assert!(
                            (n - want.0).abs() < 1e-3 && (e - want.1).abs() < 1e-3,
                            "square {ref_lat},{ref_lon} grid {gx},{gy} point {x},{y} is off its index"
                        );
                    }
                }
            }
        }
    }

    /// A ground that rises 1 m per 1e-5° north and 2 m per 1e-5° east of 41.8, -87.6.
    fn slope(lat: f64, lon: f64) -> GroundHeight {
        GroundHeight::Height(100.0 + (lat - 41.8) * 1e5 + (lon + 87.6) * 2e5)
    }

    #[test]
    fn blocks_are_x_north_y_east() {
        // Block 9 = 1 north, 1 east: its first point is 4 spacings north and east of the corner.
        let spacing = 100;
        let d = block_heights(&slope, 418_000_000, -876_000_000, spacing, 9).unwrap();
        let at = |x: usize, y: usize| {
            let (lat, lon) = grid_point(418_000_000, -876_000_000, spacing, 4 + x as u32, 4 + y as u32);
            match slope(lat, lon) {
                GroundHeight::Height(h) => h.round() as i16,
                _ => unreachable!(),
            }
        };
        for x in 0..4 {
            for y in 0..4 {
                assert_eq!(d[x * 4 + y], at(x, y), "x {x} y {y}");
            }
        }
        // Going north (x) climbs less than going east (y) on this slope.
        assert!(d[4] - d[0] < d[1] - d[0]);
    }

    #[test]
    fn a_missing_point_names_its_area() {
        let src = |lat: f64, _: f64| {
            if lat > 41.81 {
                GroundHeight::Unavailable {
                    area: "N41W088".into(),
                    gap: TerrainGap::Offline,
                }
            } else {
                GroundHeight::Height(5.0)
            }
        };
        assert_eq!(block_heights(&src, 418_000_000, -876_000_000, 100, 0), Ok([5; 16]));
        // Block 48 (6 north) is 2.4 km north: past 41.81.
        assert_eq!(
            block_heights(&src, 418_000_000, -876_000_000, 100, 48),
            Err(TerrainArea {
                name: "N41W088".into(),
                gap: TerrainGap::Offline
            })
        );
        // A height the source has but can't give (not a number): named by its 1° square, not the point.
        let nan = |_: f64, _: f64| GroundHeight::Height(f64::NAN);
        assert_eq!(
            block_heights(&nan, 418_000_000, -876_000_000, 100, 0),
            Err(TerrainArea {
                name: "41°, -88°".into(),
                gap: TerrainGap::NoData
            })
        );
    }

    fn request(mask: u64) -> apm::TERRAIN_REQUEST_DATA {
        apm::TERRAIN_REQUEST_DATA {
            mask,
            lat: 418_000_000,
            lon: -876_000_000,
            grid_spacing: 100,
        }
    }

    #[test]
    fn answers_each_requested_block_once() {
        let server = TerrainServer::default();
        assert!(!server.request(1, &request(0b1011)), "no source: nothing to do");
        server.set_source(Some(Arc::new(slope)));
        assert!(server.request(1, &request(0b1011)));
        // The same grid again while queued: merged, no second thread.
        assert!(!server.request(1, &request(0b1_0000_0000)));
        let sent = Mutex::new(Vec::new());
        let changes = AtomicUsize::new(0);
        server.run(
            &|m| {
                sent.lock().unwrap().push(m.clone());
                true
            },
            &|| {
                changes.fetch_add(1, Ordering::Relaxed);
            },
            &|_| panic!("no notice expected"),
        );
        let bits: Vec<u8> = sent
            .lock()
            .unwrap()
            .iter()
            .map(|m| match m {
                MavMessage::TERRAIN_DATA(d) => {
                    assert_eq!((d.lat, d.lon, d.grid_spacing), (418_000_000, -876_000_000, 100));
                    d.gridbit
                }
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(bits, [0, 1, 3, 8]);
        assert_eq!(changes.load(Ordering::Relaxed), 4);
        let supply = server.supply(1).unwrap();
        assert!(supply.requested && supply.areas.is_empty());
        assert_eq!(supply.blocks_sent, 4);
        // Finished: the next request starts a new sender.
        assert!(server.request(1, &request(1)));
    }

    #[test]
    fn unavailable_areas_are_listed_and_told_once() {
        let server = TerrainServer::default();
        server.set_source(Some(Arc::new(|lat: f64, _: f64| {
            if lat > 41.81 {
                GroundHeight::Unavailable {
                    area: "N41W088".into(),
                    gap: TerrainGap::Offline,
                }
            } else {
                GroundHeight::Height(5.0)
            }
        })));
        let notices = Mutex::new(Vec::new());
        let sent = AtomicUsize::new(0);
        for _ in 0..2 {
            // Blocks 0 (answerable) and 48 (not), asked twice as the vehicle would.
            server.request(1, &request(1 | 1 << 48));
            server.run(
                &|_| {
                    sent.fetch_add(1, Ordering::Relaxed);
                    true
                },
                &|| {},
                &|n| notices.lock().unwrap().push(n),
            );
        }
        assert_eq!(sent.load(Ordering::Relaxed), 2);
        let notices = notices.lock().unwrap();
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert_eq!(notices[0].severity, 4);
        assert!(notices[0].text.contains("N41W088") && notices[0].text.contains("Online"), "{}", notices[0].text);
        let supply = server.supply(1).unwrap();
        assert_eq!(
            supply.areas,
            [TerrainArea {
                name: "N41W088".into(),
                gap: TerrainGap::Offline
            }]
        );
        assert_eq!(supply.blocks_sent, 2);
        server.reset();
        assert_eq!(server.supply(1), None);
    }

    #[test]
    fn a_closed_link_ends_the_run() {
        let server = TerrainServer::default();
        server.set_source(Some(Arc::new(slope)));
        server.request(1, &request(0xFF));
        let tries = AtomicUsize::new(0);
        server.run(
            &|_| {
                tries.fetch_add(1, Ordering::Relaxed);
                false
            },
            &|| {},
            &|_| {},
        );
        assert_eq!(tries.load(Ordering::Relaxed), 1);
        assert!(server.request(1, &request(1)), "stopped: the next request starts a sender");
    }
}
