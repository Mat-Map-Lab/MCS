//! Which terrain data answers MCS's ground heights (SETTINGS > General > Map and terrain data):
//! SRTM from terrain.ardupilot.org ([`crate::srtm`], the default, what Mission Planner uses) or
//! the AWS Terrain Tiles ([`crate::terrain_tiles`]). Each use (the maps, mission checks, the
//! vehicle's terrain requests, the simulator's home) asks through [`TerrainSources::lookup`],
//! and may let the other dataset fill the gaps of the chosen one (off by default: nothing goes to
//! a second service unless the user asks for it). Plugins always get the SRTM folder (they read
//! `.hgt` files).

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use serde::{Deserialize, Serialize};

use crate::srtm::{Srtm, Terrain};
use crate::terrain_tiles::TerrainTiles;

/// A terrain dataset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerrainDataset {
    /// SRTM `.hgt` squares from terrain.ardupilot.org (as Mission Planner).
    #[default]
    Srtm,
    /// The AWS Open Data Terrain Tiles (Mapzen's Terrarium PNGs).
    TerrainTiles,
}

impl TerrainDataset {
    pub fn other(self) -> Self {
        match self {
            TerrainDataset::Srtm => TerrainDataset::TerrainTiles,
            TerrainDataset::TerrainTiles => TerrainDataset::Srtm,
        }
    }
}

/// What a terrain lookup is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerrainUse {
    /// The cursor's Ground readout and the Terrain overlay.
    Maps,
    /// Ground clearance in the mission table, the Mission Graph, home altitude.
    Mission,
    /// Heights sent to the autopilot's terrain database (TERRAIN_DATA).
    Vehicle,
    /// The simulator's home altitude.
    Sitl,
}

/// For each use: may the other dataset answer where the chosen one can't (not in the folder and
/// not downloadable, offline, a void)? Not while the chosen one is still downloading.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerrainFillGaps {
    pub maps: bool,
    pub mission: bool,
    pub vehicle: bool,
    pub sitl: bool,
}

impl TerrainFillGaps {
    pub fn allows(&self, purpose: TerrainUse) -> bool {
        match purpose {
            TerrainUse::Maps => self.maps,
            TerrainUse::Mission => self.mission,
            TerrainUse::Vehicle => self.vehicle,
            TerrainUse::Sitl => self.sitl,
        }
    }
}

/// The terrain setting (SETTINGS > General; the UI saves it and sends it as it starts).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerrainSettings {
    pub dataset: TerrainDataset,
    pub fill_gaps: TerrainFillGaps,
}

impl TerrainSettings {
    /// The datasets `purpose` asks, in order.
    pub fn order(&self, purpose: TerrainUse) -> (TerrainDataset, Option<TerrainDataset>) {
        (self.dataset, self.fill_gaps.allows(purpose).then(|| self.dataset.other()))
    }
}

/// A lookup's answer and the dataset that gave it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sourced {
    pub terrain: Terrain,
    pub dataset: TerrainDataset,
}

/// Both datasets and the setting that picks between them.
pub struct TerrainSources {
    srtm: Arc<Srtm>,
    tiles: Arc<TerrainTiles>,
    settings: RwLock<TerrainSettings>,
    /// Goes up when the setting changes (the overlay draws its tiles again).
    revision: AtomicU64,
}

impl TerrainSources {
    pub fn new(srtm: Arc<Srtm>, tiles: Arc<TerrainTiles>) -> Self {
        Self {
            srtm,
            tiles,
            settings: RwLock::new(TerrainSettings::default()),
            revision: AtomicU64::new(0),
        }
    }

    /// Both in their folders of the default data folder.
    pub fn at_default_dir() -> Self {
        Self::new(Arc::new(Srtm::at_default_dir()), Arc::new(TerrainTiles::at_default_dir()))
    }

    pub fn srtm(&self) -> &Arc<Srtm> {
        &self.srtm
    }

    pub fn tiles(&self) -> &Arc<TerrainTiles> {
        &self.tiles
    }

    pub fn settings(&self) -> TerrainSettings {
        *self.settings.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for the lookups running now ([`TerrainSources::lookup`]).
    pub fn set_settings(&self, s: TerrainSettings) {
        let mut cur = self.settings.write().unwrap_or_else(PoisonError::into_inner);
        if *cur != s {
            *cur = s;
            self.revision.fetch_add(1, Ordering::Relaxed);
            // A waiting tile doesn't say which use asked for it: none goes out unless a use the
            // new setting still lets read Terrain Tiles asks for it again.
            self.tiles.cancel_waiting();
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    /// Both read from (and download into) their folders in `data_dir`.
    pub fn set_data_dir(&self, data_dir: &Path) {
        self.srtm.set_dir(crate::srtm::dir_in(data_dir));
        self.tiles.set_dir(crate::terrain_tiles::dir_in(data_dir));
    }

    /// Downloads allowed (MCS is online).
    pub fn set_online(&self, online: bool) {
        self.srtm.set_online(online);
        self.tiles.set_online(online);
    }

    /// One dataset's answer.
    pub fn lookup_in(&self, dataset: TerrainDataset, lat: f64, lon: f64, fetch: bool) -> Terrain {
        match dataset {
            TerrainDataset::Srtm => self.srtm.lookup(lat, lon, fetch),
            TerrainDataset::TerrainTiles => self.tiles.lookup(lat, lon, fetch),
        }
    }

    /// Ground at a point for `purpose`: the chosen dataset, else (where the setting allows) the
    /// other one. A missing piece is downloaded when `fetch`; never waits for the network.
    pub fn lookup(&self, purpose: TerrainUse, lat: f64, lon: f64, fetch: bool) -> Sourced {
        // Held to the end: a setting change ([`TerrainSources::set_settings`], which drops the
        // tiles waiting) waits for this lookup, so it can't queue a tile under the old setting
        // after that. Nothing below reads the setting again (a second read could wait behind a
        // writer that waits for this one).
        let settings = self.settings.read().unwrap_or_else(PoisonError::into_inner);
        let (first, then) = settings.order(purpose);
        let terrain = self.lookup_in(first, lat, lon, fetch);
        match (terrain, then) {
            (Terrain::Missing | Terrain::Offline, Some(other)) => match self.lookup_in(other, lat, lon, fetch) {
                t @ (Terrain::Height(_) | Terrain::Ocean | Terrain::Downloading) => Sourced { terrain: t, dataset: other },
                // Neither has it: say why the chosen one doesn't.
                _ => Sourced { terrain, dataset: first },
            },
            _ => Sourced { terrain, dataset: first },
        }
    }

    /// Ground height (m AMSL, sea level over the ocean) from what is already on disk. A one-time
    /// read waits for nothing: where the setting allows, the other dataset answers also while
    /// the chosen one is still downloading.
    pub fn elevation(&self, purpose: TerrainUse, lat: f64, lon: f64) -> Option<f64> {
        let height = |t| match t {
            Terrain::Height(h) => Some(h),
            Terrain::Ocean => Some(0.0),
            _ => None,
        };
        let (first, then) = self.settings().order(purpose);
        height(self.lookup_in(first, lat, lon, false)).or_else(|| height(self.lookup_in(then?, lat, lon, false)))
    }
}

/// Where ground heights come from.
pub trait GroundSource: Send + Sync {
    /// The ground at one point, for the mission; a missing square is downloaded. Reads files: not
    /// for the UI thread.
    fn lookup(&self, lat: f64, lon: f64) -> Terrain;
    /// The same as chosen for the maps, which may be another terrain; `fetch`: a missing square is
    /// downloaded. Reads files too.
    fn ground(&self, lat: f64, lon: f64, fetch: bool) -> Terrain {
        let _ = fetch;
        self.lookup(lat, lon)
    }
    /// What `lookup` reads, in order.
    fn datasets(&self) -> (TerrainDataset, Option<TerrainDataset>) {
        (TerrainDataset::Srtm, None)
    }
    /// Goes up when `lookup` may now answer something else: another folder or another terrain.
    fn changes(&self) -> u64 {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// SRTM with one flat 3" square (N41W088 at 100 m), Terrain Tiles with one level-12 tile
    /// (around 47.6, -122.3 at 56 m), nothing downloads.
    fn sources(name: &str) -> (TerrainSources, std::path::PathBuf) {
        let data = std::env::temp_dir().join(format!("mcs-terrain-source-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let srtm_dir = crate::srtm::dir_in(&data);
        std::fs::create_dir_all(&srtm_dir).unwrap();
        std::fs::write(
            srtm_dir.join("N41W088.hgt"),
            (0..1201 * 1201).flat_map(|_| 100i16.to_be_bytes()).collect::<Vec<u8>>(),
        )
        .unwrap();
        let tiles_dir = crate::terrain_tiles::dir_in(&data);
        let p = crate::terrain_tiles::pixel_of(crate::terrain_tiles::LOOKUP_LEVEL, 47.6, -122.3).unwrap();
        let file = tiles_dir.join(p.key.0.to_string()).join(p.key.1.to_string()).join(format!("{}.png", p.key.2));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, crate::terrain_tiles::tests::flat_png(56.0)).unwrap();
        let s = TerrainSources::new(Arc::new(Srtm::new(srtm_dir)), Arc::new(TerrainTiles::new(tiles_dir)));
        s.set_online(false);
        (s, data)
    }

    #[test]
    fn the_chosen_dataset_answers() {
        let (s, data) = sources("chosen");
        // Default: SRTM only.
        assert_eq!(s.settings(), TerrainSettings::default());
        assert_eq!(
            s.lookup(TerrainUse::Maps, 41.5, -87.5, true),
            Sourced {
                terrain: Terrain::Height(100.0),
                dataset: TerrainDataset::Srtm
            }
        );
        assert_eq!(s.lookup(TerrainUse::Maps, 47.6, -122.3, true).terrain, Terrain::Offline);
        // Terrain Tiles chosen: every use reads them.
        let rev = s.revision();
        s.set_settings(TerrainSettings {
            dataset: TerrainDataset::TerrainTiles,
            ..Default::default()
        });
        assert!(s.revision() > rev);
        for purpose in [TerrainUse::Maps, TerrainUse::Mission, TerrainUse::Vehicle, TerrainUse::Sitl] {
            assert_eq!(
                s.lookup(purpose, 47.6, -122.3, true),
                Sourced {
                    terrain: Terrain::Height(56.0),
                    dataset: TerrainDataset::TerrainTiles
                }
            );
            assert_eq!(s.lookup(purpose, 41.5, -87.5, true).terrain, Terrain::Offline);
        }
        assert_eq!(s.elevation(TerrainUse::Sitl, 47.6, -122.3), Some(56.0));
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn the_other_fills_gaps_only_where_allowed() {
        let (s, data) = sources("gaps");
        s.set_settings(TerrainSettings {
            dataset: TerrainDataset::Srtm,
            fill_gaps: TerrainFillGaps {
                maps: true,
                vehicle: false,
                ..Default::default()
            },
        });
        assert_eq!(
            s.lookup(TerrainUse::Maps, 47.6, -122.3, true),
            Sourced {
                terrain: Terrain::Height(56.0),
                dataset: TerrainDataset::TerrainTiles
            }
        );
        assert_eq!(
            s.lookup(TerrainUse::Vehicle, 47.6, -122.3, true),
            Sourced {
                terrain: Terrain::Offline,
                dataset: TerrainDataset::Srtm
            }
        );
        // Where the chosen one has it, it answers.
        assert_eq!(s.lookup(TerrainUse::Maps, 41.5, -87.5, true).dataset, TerrainDataset::Srtm);
        // Neither: the chosen one's reason.
        assert_eq!(
            s.lookup(TerrainUse::Maps, -33.9, 151.2, true),
            Sourced {
                terrain: Terrain::Offline,
                dataset: TerrainDataset::Srtm
            }
        );
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_one_time_read_takes_the_other_while_the_chosen_one_downloads() {
        let (s, data) = sources("one-time");
        let here = crate::terrain_tiles::pixel_of(crate::terrain_tiles::LOOKUP_LEVEL, 41.5, -87.5).unwrap().key;
        s.tiles().pretend_downloading(here);
        s.set_settings(TerrainSettings {
            dataset: TerrainDataset::TerrainTiles,
            fill_gaps: TerrainFillGaps {
                sitl: true,
                ..Default::default()
            },
        });
        // Lookups that come back later wait for the chosen one ...
        assert_eq!(s.lookup(TerrainUse::Sitl, 41.5, -87.5, false).terrain, Terrain::Downloading);
        // ... the simulator's home, read once, takes SRTM's height on disk.
        assert_eq!(s.elevation(TerrainUse::Sitl, 41.5, -87.5), Some(100.0));
        // Only where the setting allows it.
        s.set_settings(TerrainSettings {
            dataset: TerrainDataset::TerrainTiles,
            ..Default::default()
        });
        assert_eq!(s.elevation(TerrainUse::Sitl, 41.5, -87.5), None);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_setting_change_drops_the_tiles_waiting_their_turn() {
        let (s, data) = sources("waiting");
        s.set_settings(TerrainSettings {
            dataset: TerrainDataset::Srtm,
            fill_gaps: TerrainFillGaps {
                maps: true,
                vehicle: true,
                ..Default::default()
            },
        });
        let key = crate::terrain_tiles::pixel_of(crate::terrain_tiles::LOOKUP_LEVEL, -33.9, 151.2).unwrap().key;
        s.tiles().pretend_waiting(key);
        // The same setting again: nothing changes.
        s.set_settings(TerrainSettings {
            dataset: TerrainDataset::Srtm,
            fill_gaps: TerrainFillGaps {
                maps: true,
                vehicle: true,
                ..Default::default()
            },
        });
        assert_eq!(s.tiles().waiting(), 1);
        // Vehicle gap filling off, Maps on: the waiting tile may have been the vehicle's.
        s.set_settings(TerrainSettings {
            dataset: TerrainDataset::Srtm,
            fill_gaps: TerrainFillGaps {
                maps: true,
                ..Default::default()
            },
        });
        assert_eq!(s.tiles().waiting(), 0);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_setting_change_waits_for_a_lookup_running_now() {
        let (s, data) = sources("running");
        let s = Arc::new(s);
        let vehicle = TerrainSettings {
            dataset: TerrainDataset::Srtm,
            fill_gaps: TerrainFillGaps {
                maps: true,
                vehicle: true,
                ..Default::default()
            },
        };
        s.set_settings(vehicle);
        let key = crate::terrain_tiles::pixel_of(crate::terrain_tiles::LOOKUP_LEVEL, -33.9, 151.2).unwrap().key;
        // A lookup under the old setting, between reading it and queueing its tile (as `lookup`
        // holds it) ...
        let reading = s.settings.read().unwrap();
        let changer = {
            let s = s.clone();
            std::thread::spawn(move || {
                s.set_settings(TerrainSettings {
                    fill_gaps: TerrainFillGaps {
                        maps: true,
                        ..Default::default()
                    },
                    ..vehicle
                })
            })
        };
        std::thread::sleep(Duration::from_millis(100));
        assert!(!changer.is_finished(), "the change waits for the lookup");
        s.tiles().pretend_waiting(key);
        drop(reading);
        changer.join().unwrap();
        // ... then the change: the tile it queued doesn't go out.
        assert_eq!(s.tiles().waiting(), 0);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn the_setting_reads_as_the_ui_writes_it() {
        let s: TerrainSettings =
            serde_json::from_str(r#"{"dataset":"terrainTiles","fillGaps":{"maps":true,"mission":false,"vehicle":false,"sitl":true}}"#).unwrap();
        assert_eq!(s.order(TerrainUse::Maps), (TerrainDataset::TerrainTiles, Some(TerrainDataset::Srtm)));
        assert_eq!(s.order(TerrainUse::Vehicle), (TerrainDataset::TerrainTiles, None));
    }
}
