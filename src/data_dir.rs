//! Where map tiles and terrain come from (src/core/dataDir.ts, terrainSource.ts, terrainMemory.ts):
//! the data folder, which terrain answers ground heights, and how much memory it may take. Edited
//! on SETTINGS > General only.

use mcs_ui::tr;
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::Context;
use mcs_map::srtm::Terrain;
use mcs_map::terrain_heatmap::{MAX_RADIUS_3D_M, MIN_RADIUS_3D_M, RADIUS_3D_M};
use mcs_map::terrain_source::{TerrainDataset, TerrainSettings, TerrainSources, TerrainUse};
use mcs_map::tiles::{self, TileStore};
use mcs_map::{srtm, terrain_tiles};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::terrain::{GroundHeight, TerrainGap};
use serde::{Deserialize, Serialize};

use crate::connection::away;
use crate::platform;
use crate::settings::Key;
use crate::tiles::Part;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// The default folder; named so in saved settings, wherever it is.
    #[default]
    MissionPlanner,
    Custom,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub source: Source,
    /// Kept when going back to the default folder.
    pub custom: String,
}

impl Folder {
    /// The custom folder, once one is filled in.
    pub fn chosen(&self) -> Option<PathBuf> {
        let dir = self.custom.trim();
        (self.source == Source::Custom && !dir.is_empty()).then(|| dir.into())
    }
}

pub const FOLDER: Key<Folder> = Key::new("data.dir", Folder::default);
pub const TERRAIN: Key<TerrainSettings> = Key::new("terrain.source", TerrainSettings::default);
/// MB of SRTM squares kept in memory.
pub const MEMORY: Key<u32> = Key::new("terrain.memoryMb", || DEFAULT_MB);
pub const MEMORY_MB: [u32; 5] = [100, 200, 400, 800, 1600];
pub const DEFAULT_MB: u32 = (srtm::DEFAULT_CACHE_BYTES >> 20) as u32;
/// How far around the vehicle the maps' 3D view shows terrain, m.
pub const RADIUS_3D: Key<f64> = Key::new("map3d.terrainRadius", || RADIUS_3D_M);

/// The saved radius, within the limits.
pub fn radius_3d() -> f64 {
    let m = RADIUS_3D.get();
    if m.is_finite() {
        m.clamp(MIN_RADIUS_3D_M, MAX_RADIUS_3D_M)
    } else {
        RADIUS_3D_M
    }
}

/// The one store of each, for the whole program.
pub fn stores() -> &'static (Arc<TileStore>, Arc<TerrainSources>) {
    static STORES: OnceLock<(Arc<TileStore>, Arc<TerrainSources>)> = OnceLock::new();
    STORES.get_or_init(|| (Arc::new(TileStore::at_default_dir()), Arc::new(TerrainSources::at_default_dir())))
}

/// What the folder in use holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Info {
    pub dir: PathBuf,
    pub default_dir: PathBuf,
    pub exists: bool,
    /// The layers with tiles; None: no map cache there.
    pub layers: Option<Vec<String>>,
    /// SRTM squares, and Terrain Tiles.
    pub squares: Option<usize>,
    pub terrarium: Option<usize>,
}

static INFO: Mutex<Option<Info>> = Mutex::new(None);
static LOOKED: AtomicU64 = AtomicU64::new(0);
static MOVED: AtomicU64 = AtomicU64::new(0);

/// Goes up when tiles and heights are to be read again from another folder.
pub fn moved() -> u64 {
    MOVED.load(Ordering::Relaxed)
}

/// Goes up when the ground may now come out different: another folder or another terrain.
pub fn terrain_changes() -> u64 {
    moved() + stores().1.revision()
}

/// None until the folder was looked at ([`look`]).
pub fn info() -> Option<Info> {
    INFO.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Goes up with every [`look`]: [`info`] may be another.
pub fn looked() -> u64 {
    LOOKED.load(Ordering::Relaxed)
}

/// Whose the maps' heights are: the terrain chosen, then the one that fills its gaps.
pub fn terrain_credit() -> impl Iterator<Item = &'static [Part]> {
    const SRTM: &[Part] = &[(Cow::Borrowed("Terrain: NASA SRTM"), "")];
    const TILES: &[Part] = &[
        (Cow::Borrowed("Terrain: "), ""),
        (Cow::Borrowed("Terrain Tiles"), "https://registry.opendata.aws/terrain-tiles/"),
        (Cow::Borrowed(" (Mapzen; "), ""),
        (Cow::Borrowed("sources"), "https://github.com/tilezen/joerd/blob/master/docs/attribution.md"),
        (Cow::Borrowed(")"), ""),
    ];
    let (first, second) = terrain_settings().order(TerrainUse::Maps);
    std::iter::once(first).chain(second).map(|d| match d {
        TerrainDataset::Srtm => SRTM,
        TerrainDataset::TerrainTiles => TILES,
    })
}

/// The saved choices, before the first map is drawn.
pub fn start() {
    if let Some(dir) = FOLDER.get().chosen() {
        read_from(&dir);
    }
    apply_terrain();
}

/// Ground heights for the vehicles' terrain requests (src-tauri/src/lib.rs `terrain_source`), from
/// the terrain chosen for them; what is missing is downloaded unless MCS is offline.
pub fn answer_vehicles(hub: &Hub) {
    let terrain = stores().1.clone();
    hub.set_terrain_source(Some(Arc::new(move |lat, lon| {
        let gap = |gap| GroundHeight::Unavailable {
            area: srtm::tile_name(lat.floor() as i32, lon.floor() as i32),
            gap,
        };
        match terrain.lookup(TerrainUse::Vehicle, lat, lon, true).terrain {
            Terrain::Height(h) => GroundHeight::Height(h),
            Terrain::Ocean => GroundHeight::Height(0.0),
            Terrain::Downloading => gap(TerrainGap::Downloading),
            Terrain::Offline => gap(TerrainGap::Offline),
            Terrain::Missing => gap(TerrainGap::NoData),
        }
    })));
}

fn read_from(dir: &std::path::Path) {
    let (tiles, terrain) = stores();
    tiles.set_root(tiles::cache_dir_in(dir));
    terrain.set_data_dir(dir);
}

/// What the mission's ground is from, for its notes.
pub fn mission_ground() -> &'static str {
    match terrain_settings().dataset {
        TerrainDataset::Srtm => "SRTM",
        TerrainDataset::TerrainTiles => "Terrain Tiles",
    }
}

/// The choice. A page may not read SRTM's server, whose squares are large for one too.
pub fn terrain_settings() -> TerrainSettings {
    if platform::DESKTOP {
        return TERRAIN.get();
    }
    TerrainSettings {
        dataset: TerrainDataset::TerrainTiles,
        ..TerrainSettings::default()
    }
}

fn apply_terrain() {
    let terrain = &stores().1;
    terrain.set_settings(terrain_settings());
    let mb = MEMORY.get();
    let mb = if MEMORY_MB.contains(&mb) { mb } else { DEFAULT_MB };
    terrain.srtm().set_cache_limit((mb as usize) << 20);
}

/// Put the terrain choices in force, off the UI thread: it waits for lookups being made.
pub fn change_terrain(ctx: &Context) {
    in_turn(ctx, apply_terrain);
}

/// Read from the saved folder from now on, if it is another, and see what it holds.
pub fn look(ctx: &Context) {
    in_turn(ctx, || {
        let default_dir = tiles::default_data_dir();
        let dir = FOLDER.get().chosen().unwrap_or_else(|| default_dir.clone());
        let (tiles, _) = stores();
        if tiles.root() != tiles::cache_dir_in(&dir) {
            read_from(&dir);
            MOVED.fetch_add(1, Ordering::Relaxed);
        }
        let info = Info {
            exists: dir.is_dir(),
            layers: tiles.layers_present(),
            squares: srtm::count_tiles(&srtm::dir_in(&dir)),
            terrarium: terrain_tiles::count_tiles(&terrain_tiles::dir_in(&dir)),
            dir,
            default_dir,
        };
        *INFO.lock().unwrap_or_else(|e| e.into_inner()) = Some(info);
        LOOKED.fetch_add(1, Ordering::Relaxed);
    });
}

/// One after another, each with the newest saved choice: a slow one never undoes a later one.
fn in_turn(ctx: &Context, work: impl FnOnce() + Send + 'static) {
    static TURN: Mutex<()> = Mutex::new(());
    drop(away(ctx, move || {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        work();
    }));
}

/// What to say about the folder: whether each is good news, and the text.
pub fn report(info: &Info, folder: &Folder, layer: impl Fn(&str) -> String) -> Vec<(bool, String)> {
    let custom = folder.source == Source::Custom;
    let mut out = Vec::new();
    if custom && folder.chosen().is_none() {
        out.push((false, tr!("Choose a folder. Until then the default folder is used.").into()));
    }
    let dir = info.dir.display();
    if !info.exists {
        let text = if custom {
            tr!("{dir} doesn't exist.", dir)
        } else {
            tr!("{dir} doesn't exist yet: it is created when map tiles are downloaded.", dir)
        };
        out.push((false, text));
        return out;
    }
    out.push(match &info.layers {
        None => (false, tr!("No map tiles here (no gmapcache\\TileDBv3\\en folder).").into()),
        Some(l) if l.is_empty() => (false, tr!("The map cache is empty.").into()),
        Some(l) => (
            true,
            tr!("Map tiles: {names}", names = l.iter().map(|l| layer(l)).collect::<Vec<_>>().join(", ")),
        ),
    });
    out.push(match info.squares {
        None => (false, tr!("No terrain here (no srtm folder).").into()),
        Some(0) => (false, tr!("No terrain tiles (.hgt) in the srtm folder.").into()),
        Some(n) => (true, tr!("Terrain: {n} tile (.hgt)" | "Terrain: {n} tiles (.hgt)" % n)),
    });
    if let Some(n) = info.terrarium.filter(|n| *n > 0) {
        out.push((true, tr!("Terrain Tiles (AWS): {n} tile" | "Terrain Tiles (AWS): {n} tiles" % n)));
    }
    // A common slip.
    let name = info.dir.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if info.layers.is_none() && info.squares.is_none() && ["gmapcache", "tiledbv3", "srtm"].contains(&name.as_str()) {
        out.push((false, tr!("Pick the folder that contains gmapcache and srtm, not one of them.").into()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_apps_setting() {
        let f: Folder = serde_json::from_str(r#"{"source":"custom","custom":" D:\\Maps "}"#).unwrap();
        assert_eq!(f.chosen(), Some(r"D:\Maps".into()));
        let f: Folder = serde_json::from_str(r#"{"source":"missionPlanner","custom":"D:\\Maps"}"#).unwrap();
        assert_eq!((f.chosen(), f.custom.as_str()), (None, r"D:\Maps"));
        let t: TerrainSettings =
            serde_json::from_str(r#"{"dataset":"terrainTiles","fillGaps":{"maps":true,"mission":false,"vehicle":false,"sitl":false}}"#).unwrap();
        assert!(t.fill_gaps.maps && !t.fill_gaps.sitl);
    }

    #[test]
    fn says_what_the_folder_holds() {
        let mut folder = Folder {
            source: Source::Custom,
            custom: "D:/Maps/srtm".into(),
        };
        let mut info = Info {
            dir: "D:/Maps/srtm".into(),
            exists: true,
            ..Default::default()
        };
        let texts = |i: &Info, f: &Folder| report(i, f, str::to_uppercase);
        assert!(texts(&info, &folder).last().unwrap().1.starts_with("Pick the folder"));
        (info.layers, info.squares) = (Some(vec!["a".into(), "b".into()]), Some(1));
        let ok = [(true, "Map tiles: A, B".to_string()), (true, "Terrain: 1 tile (.hgt)".into())];
        assert_eq!(texts(&info, &folder), ok);
        info.exists = false;
        folder.custom.clear();
        let bad = texts(&info, &folder);
        assert!(bad.len() == 2 && bad[1].1.ends_with("doesn't exist."));
    }
}
