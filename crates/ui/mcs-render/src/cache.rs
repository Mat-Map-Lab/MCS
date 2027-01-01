//! The tiles held on the GPU, by key: loading, uploading, and making room (the least recently shown
//! goes first). All maps, 2D and 3D, share one for the maps' images.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::gpu::TileAtlas;
use crate::tiles::{Loader, TileKey, TileSource};

/// Tiles uploaded in one frame at most (256 KB each): a burst from a warm cache is spread out.
const UPLOADS_PER_FRAME: usize = 24;
/// A tile that could not be had is asked for again after this.
const RETRY_MISSING: Duration = Duration::from_secs(120);
/// A tile that failed to load (no answer, the server held back) is asked for again after this.
const RETRY_FAILED: Duration = Duration::from_secs(15);

/// Part of a held tile, standing for a tile or something smaller: `u`, `v` its corner, `size` its
/// share of the held tile's width.
#[derive(Clone, Copy)]
pub struct Part {
    pub slot: u32,
    pub u: f32,
    pub v: f32,
    pub size: f32,
}

impl TileKey {
    /// The tile `up` levels above.
    pub fn parent(self, up: u8) -> Self {
        Self {
            z: self.z - up,
            x: self.x >> up,
            y: self.y >> up,
            ..self
        }
    }
}

enum Entry {
    /// `stale`: shown, but to be loaded again (its source has more to give now).
    Here { slot: u32, used: u64, stale: bool },
    /// None there.
    Missing(Instant),
    /// It failed to load: it may come on a later try. Meanwhile it is drawn as not loaded yet.
    Failed(Instant),
}

pub struct TileCache {
    pub atlas: TileAtlas,
    pub loader: Loader,
    entries: HashMap<TileKey, Entry>,
    free: Vec<u32>,
    generation: u64,
    frame: u64,
    /// All slots were in view at this frame: nothing more is loaded for a while.
    full: Option<u64>,
    /// What each map wants this frame, most wanted last; and lists to use again.
    wanted: Vec<Vec<TileKey>>,
    spare: Vec<Vec<TileKey>>,
}

impl TileCache {
    pub fn new(atlas: TileAtlas, source: Arc<dyn TileSource>, workers: usize, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let free = (0..atlas.slots).collect();
        let loader = Loader::new(source, workers, wake);
        // Numbers the heights' layer before any other.
        for l in crate::heights::LAYERS {
            l.number();
        }
        Self {
            atlas,
            generation: loader.start_over(),
            loader,
            entries: HashMap::new(),
            free,
            frame: 1,
            full: None,
            wanted: Vec::new(),
            spare: Vec::new(),
        }
    }

    /// The tiles one map wants now, most wanted last (`keys` is left empty).
    pub fn want(&mut self, keys: &mut Vec<TileKey>) {
        self.wanted.push(std::mem::replace(keys, self.spare.pop().unwrap_or_default()));
    }

    /// When every map has said what it wants: they take turns, so none waits for another.
    pub fn load_wanted(&mut self) {
        let Some(mut all) = self.wanted.pop() else { return };
        if !self.wanted.is_empty() {
            let mut lists = std::mem::take(&mut self.wanted);
            lists.push(std::mem::take(&mut all));
            let most = lists.iter().map(Vec::len).max().unwrap_or(0);
            // From the least wanted on.
            for left in (1..=most).rev() {
                all.extend(lists.iter().filter_map(|l| l.get(l.len().checked_sub(left)?).copied()));
            }
        }
        self.loader.want(&mut all);
        all.clear();
        self.spare.push(all);
    }

    /// Load every tile again as it is next shown; the ones held show until then.
    pub fn refresh(&mut self) {
        self.generation = self.loader.start_over();
        self.entries.retain(|_, e| match e {
            Entry::Here { stale, .. } => {
                *stale = true;
                true
            }
            Entry::Missing(_) | Entry::Failed(_) => false,
        });
    }

    /// Ask again for what could not be had: it may be there now.
    pub fn retry_missing(&mut self) {
        self.entries.retain(|_, e| matches!(e, Entry::Here { .. }));
    }

    /// Load a layer's tiles again as they are next shown; the ones held show until then.
    pub fn refresh_layer(&mut self, layer: u16) {
        self.entries.retain(|k, e| k.layer != layer || matches!(e, Entry::Here { .. }));
        for (k, e) in &mut self.entries {
            if let Entry::Here { stale, .. } = e
                && k.layer == layer
            {
                *stale = true;
            }
        }
    }

    /// Drop every tile: they are from another data folder.
    pub fn forget(&mut self) {
        self.generation = self.loader.start_over();
        self.entries.clear();
        self.free = (0..self.atlas.slots).collect();
        self.full = None;
    }

    /// The nearest tile held at or above `key` (`key` itself, a parent …), and which part of it.
    pub fn nearest(&mut self, key: TileKey, min_z: u8) -> Option<Part> {
        (0..=key.z.saturating_sub(min_z)).find_map(|up| {
            let slot = self.show(key.parent(up))?;
            let size = 1.0 / (1u32 << up) as f32;
            let mask = (1u32 << up) - 1;
            Some(Part {
                slot,
                u: (key.x & mask) as f32 * size,
                v: (key.y & mask) as f32 * size,
                size,
            })
        })
    }

    pub fn holds(&self, key: &TileKey) -> bool {
        matches!(self.entries.get(key), Some(Entry::Here { .. }))
    }

    /// Once a frame: upload finished tiles (`each` sees their pixels); true if more are waiting
    /// for the next frame.
    pub fn take_loaded(&mut self, mut each: impl FnMut(TileKey, Vec<u8>)) -> bool {
        self.frame += 1;
        for _ in 0..UPLOADS_PER_FRAME {
            let Some(t) = self.loader.take() else { return false };
            if t.generation != self.generation {
                continue;
            }
            let held = match self.entries.get(&t.key) {
                Some(Entry::Here { slot, .. }) => Some(*slot),
                _ => None,
            };
            let Some(rgba) = t.rgba else {
                // A stale tile stays: old data shows rather than none.
                match self.entries.get_mut(&t.key) {
                    Some(Entry::Here { stale, .. }) => *stale = false,
                    _ => {
                        let entry = if t.failed {
                            Entry::Failed(Instant::now())
                        } else {
                            Entry::Missing(Instant::now())
                        };
                        self.entries.insert(t.key, entry);
                    }
                }
                continue;
            };
            let Some(slot) = held.or_else(|| self.free.pop()).or_else(|| self.evict()) else {
                self.full = Some(self.frame);
                continue;
            };
            self.atlas.upload(slot, &rgba);
            self.entries.insert(
                t.key,
                Entry::Here {
                    slot,
                    used: self.frame,
                    stale: false,
                },
            );
            each(t.key, rgba);
        }
        true
    }

    fn evict(&mut self) -> Option<u32> {
        let shown = self.frame - 1;
        let (key, slot) = self
            .entries
            .iter()
            .filter_map(|(k, e)| match e {
                Entry::Here { slot, used, .. } if *used < shown => Some((*used, *k, *slot)),
                _ => None,
            })
            .min_by_key(|(used, ..)| *used)
            .map(|(_, k, s)| (k, s))?;
        self.entries.remove(&key);
        Some(slot)
    }

    pub fn show(&mut self, key: TileKey) -> Option<u32> {
        match self.entries.get_mut(&key) {
            Some(Entry::Here { slot, used, .. }) => {
                *used = self.frame;
                Some(*slot)
            }
            _ => None,
        }
    }

    pub fn should_load(&self, key: &TileKey) -> bool {
        const REST: u64 = 120;
        if self.full.is_some_and(|f| self.frame - f < REST) {
            return false;
        }
        match self.entries.get(key) {
            None => true,
            Some(Entry::Here { stale, .. }) => *stale,
            Some(Entry::Missing(at)) => at.elapsed() > RETRY_MISSING,
            Some(Entry::Failed(at)) => at.elapsed() > RETRY_FAILED,
        }
    }

    pub fn is_missing(&self, key: &TileKey) -> bool {
        matches!(self.entries.get(key), Some(Entry::Missing(_)))
    }
}
