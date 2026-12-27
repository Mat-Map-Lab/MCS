//! The user's own tile servers (src/panels/map/customTiles.ts, setting `map.customServers.v1`):
//! each a map type or an overlay. `mcs-map` checks, fetches and caches them. They are added and
//! removed, never edited: another address is another id, so tiles cached from the old one are never
//! shown as the new one's.

use mcs_ui::tr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mcs_map::frame_loop::{LoopSpec, TimeFormat};
use mcs_map::tiles::{CustomTileServer, TileStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::sources::Kind;
use crate::settings::Key;
use crate::tiles::MapLayer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServerKind {
    Satellite,
    Hybrid,
    Street,
    Topo,
    Sectional,
    #[default]
    Custom,
    /// In the overlay menu.
    Overlay,
    /// In it too, its frames looped like the radar.
    OverlayLoop,
}

impl ServerKind {
    pub const ALL: [Self; 8] = [
        Self::Satellite,
        Self::Hybrid,
        Self::Street,
        Self::Topo,
        Self::Sectional,
        Self::Custom,
        Self::Overlay,
        Self::OverlayLoop,
    ];

    /// The kind of map it is, unless it is an overlay.
    pub fn map(self) -> Option<Kind> {
        Some(match self {
            Self::Satellite => Kind::Satellite,
            Self::Hybrid => Kind::Hybrid,
            Self::Street => Kind::Street,
            Self::Topo => Kind::Topo,
            Self::Sectional => Kind::Sectional,
            Self::Custom => Kind::Custom,
            Self::Overlay | Self::OverlayLoop => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Overlay => tr!("Overlay (static)"),
            Self::OverlayLoop => tr!("Overlay (loop)"),
            _ => self.map().map_or("", Kind::label),
        }
    }
}

pub const DEFAULT_LOOP: LoopSpec = LoopSpec {
    time_format: TimeFormat::Iso,
    step_minutes: 5,
    frames: 13,
    delay_minutes: 10,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    /// Letters, digits and '-': its layer is `Custom-<id>`.
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: ServerKind,
    pub url: String,
    #[serde(default, rename = "loop", skip_serializing_if = "Option::is_none")]
    pub frame_loop: Option<LoopSpec>,
    #[serde(default = "eighteen")]
    pub max_zoom: u32,
    #[serde(default)]
    pub attribution: String,
    /// Drawn over the open imagery instead of alone.
    #[serde(default)]
    pub overlay: bool,
}

fn eighteen() -> u32 {
    18
}

impl Server {
    pub fn new(id: &str, name: &str, kind: ServerKind, url: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            url: url.into(),
            frame_loop: None,
            max_zoom: eighteen(),
            attribution: String::new(),
            overlay: false,
        }
    }

    /// A saved one; what is missing or unknown in it at its default.
    fn read(v: &Value) -> Option<Self> {
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
        let part = |k: &str| v.get(k).cloned().unwrap_or(Value::Null);
        let id = text("id")?;
        let kind = serde_json::from_value(part("kind")).unwrap_or_default();
        Some(Self {
            name: text("name").filter(|n| !n.trim().is_empty()).unwrap_or_else(|| id.clone()),
            kind,
            url: text("url")?,
            frame_loop: (kind == ServerKind::OverlayLoop).then(|| serde_json::from_value(part("loop")).unwrap_or(DEFAULT_LOOP)),
            max_zoom: v.get("maxZoom").and_then(Value::as_u64).map_or(eighteen(), |z| z.min(99) as u32),
            attribution: text("attribution").unwrap_or_default(),
            overlay: v.get("overlay") == Some(&Value::Bool(true)),
            id,
        })
    }

    pub fn layer(&self) -> MapLayer {
        MapLayer {
            name: format!("{}{}", mcs_map::tiles::CUSTOM_PREFIX, self.id).into(),
            min_zoom: 0,
            max_zoom: self.max_zoom.min(22) as u8,
            attribution: if self.attribution.is_empty() {
                Vec::new().into()
            } else {
                vec![(self.attribution.clone().into(), "")].into()
            },
        }
    }

    fn for_store(&self) -> CustomTileServer {
        CustomTileServer {
            id: self.id.clone(),
            url: self.url.trim().into(),
            max_zoom: self.max_zoom,
            frame_loop: self.frame_loop.filter(|_| self.kind == ServerKind::OverlayLoop),
        }
    }
}

const SAVED: Key<Vec<Value>> = Key::new("map.customServers.v1", Vec::new);
/// The ones accepted, which the maps show.
static IN_USE: Mutex<Option<Arc<Vec<Server>>>> = Mutex::new(None);
static CHANGES: AtomicU64 = AtomicU64::new(0);

pub fn changes() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

pub fn in_use() -> Arc<Vec<Server>> {
    IN_USE.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default()
}

fn hand_over(store: &TileStore, servers: &[Server]) -> Result<(), String> {
    store.set_custom_servers(servers.iter().map(Server::for_store).collect())
}

fn use_now(servers: Vec<Server>) {
    *IN_USE.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(servers));
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// The saved ones, before the first map. One no longer accepted is left out, not all of them.
pub fn start(store: &TileStore) {
    let mut usable: Vec<Server> = Vec::new();
    for s in SAVED.get().iter().filter_map(Server::read) {
        usable.push(s);
        if let Err(e) = hand_over(store, &usable) {
            let out = usable.pop().map(|s| s.name).unwrap_or_default();
            log::warn!("tile server \"{out}\" left out: {e}");
        }
    }
    if let Err(e) = hand_over(store, &usable) {
        log::warn!("tile servers: {e}");
    }
    use_now(usable);
}

/// Use and save these from now on; or why one of them can't be used, and nothing changes.
pub fn save(store: &TileStore, servers: Vec<Server>) -> Result<(), String> {
    hand_over(store, &servers)?;
    SAVED.set(&servers.iter().filter_map(|s| serde_json::to_value(s).ok()).collect());
    use_now(servers);
    Ok(())
}

/// "Org Imagery": "org-imagery", or that with "-2", "-3" …
pub fn new_id(name: &str, taken: &[Server]) -> String {
    let mut base = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    base.truncate(32);
    let base = match base.trim_end_matches('-') {
        "" => "server",
        b => b,
    };
    let free = |id: &String| taken.iter().all(|s| s.id != *id);
    let more = (2..).map(|n| format!("{base}-{n}"));
    std::iter::once(base.to_string()).chain(more).find(free).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_from_names() {
        let taken = [
            Server::new("org-imagery", "", ServerKind::Custom, ""),
            Server::new("org-imagery-2", "", ServerKind::Custom, ""),
        ];
        assert_eq!(new_id(" Org Imagery! ", &[]), "org-imagery");
        assert_eq!(new_id("Org  Imagery", &taken), "org-imagery-3");
        assert_eq!(new_id("地図", &[]), "server");
        assert!(new_id(&"x".repeat(80), &[]).len() <= 40);
    }

    #[test]
    fn reads_what_the_app_saved() {
        let v = serde_json::json!({"id": "wx", "name": "WX", "kind": "overlayLoop", "url": "https://a/{time}/{z}/{x}/{y}", "maxZoom": 9,
            "attribution": "WX Co", "overlay": false, "loop": {"timeFormat": "unixMs", "stepMinutes": 6, "frames": 4, "delayMinutes": 0}});
        let s = Server::read(&v).unwrap();
        assert_eq!(s.frame_loop.unwrap().time_format, TimeFormat::UnixMs);
        assert!(s.for_store().check().is_ok());
        assert_eq!(serde_json::to_value(&s).unwrap(), v, "and saves it the same");
        let s = Server::read(&serde_json::json!({"id": "a", "url": "u", "kind": "new kind"})).unwrap();
        assert_eq!((s.kind, s.name.as_str(), s.max_zoom), (ServerKind::Custom, "a", 18));
        assert!(Server::read(&serde_json::json!({"id": "a"})).is_none());
    }

    #[test]
    fn one_bad_server_changes_nothing() {
        let store = TileStore::new(std::env::temp_dir().join("mcs-no-such-cache"), "en");
        let bad = Server::new("a", "A", ServerKind::Street, "ftp://x");
        assert!(save(&store, vec![bad]).unwrap_err().contains("https://"));
        assert_eq!(changes(), 0);
    }
}
