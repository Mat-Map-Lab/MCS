//! The map types offered (src/panels/map/mapTypes.ts): the kind of map, then whose it is. The open
//! ones come first in each kind and download freely; Google and Bing are offered only while the
//! cache has their tiles or their downloads are on. The user's own tile servers join their kind, or
//! the overlays (overlays.rs).

use mcs_ui::tr;
use std::borrow::Cow;
use std::collections::BTreeMap;

use super::servers::Server;
use crate::platform;
use crate::settings::Key;
use crate::tiles::{MapLayer, Part};

/// What a map shows, in the menu's order; named as settings have it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Satellite,
    Hybrid,
    Street,
    Topo,
    Sectional,
    /// The user's own servers of no other kind.
    Custom,
}

impl Kind {
    pub const ALL: [Self; 6] = [Self::Satellite, Self::Hybrid, Self::Street, Self::Topo, Self::Sectional, Self::Custom];

    pub fn id(self) -> &'static str {
        match self {
            Self::Satellite => "satellite",
            Self::Hybrid => "hybrid",
            Self::Street => "street",
            Self::Topo => "topo",
            Self::Sectional => "sectional",
            Self::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Satellite => tr!("map kind" => "Satellite"),
            Self::Hybrid => tr!("map kind: satellite with labels" => "Hybrid"),
            Self::Street => tr!("Street map"),
            Self::Topo => tr!("map kind" => "Topographic"),
            Self::Sectional => tr!("FAA VFR Sectional"),
            Self::Custom => tr!("map kind: the user's own tile servers" => "Other"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MapType {
    /// What settings save: kept as they are.
    pub id: Cow<'static, str>,
    pub kind: Kind,
    /// Who provides it.
    pub source: Cow<'static, str>,
    /// Bottom first.
    pub layers: Vec<MapLayer>,
    /// Google / Bing: downloaded only when allowed; cached tiles always show.
    pub commercial: bool,
}

pub const DEFAULT: &str = "open-sat";
pub const SECTIONAL: &str = "faa-sectional";
/// Of the app before, one for all its maps: where a map without a choice of its own starts.
pub const SAVED: Key<String> = Key::new("map.type", || DEFAULT.into());

const fn text(s: &'static str) -> Part {
    (Cow::Borrowed(s), "")
}

const fn layer(name: &'static str, min_zoom: u8, max_zoom: u8, attribution: &'static [Part]) -> MapLayer {
    MapLayer {
        name: Cow::Borrowed(name),
        min_zoom,
        max_zoom,
        attribution: Cow::Borrowed(attribution),
    }
}

// Each provider's own wording (EOX's WMTS capabilities, the USGS MapServer's copyrightText).
const EOX_CREDIT: &[Part] = &[
    text("EOxCloudless "),
    (Cow::Borrowed("https://cloudless.eox.at"), "https://cloudless.eox.at"),
    text(" by EOX IT Services GmbH (Contains modified Copernicus Sentinel data 2016), "),
    (Cow::Borrowed("CC BY 4.0"), "https://creativecommons.org/licenses/by/4.0/"),
];
const EOX: MapLayer = layer("EoxS2Cloudless", 0, 15, EOX_CREDIT);
const USGS_CREDIT: &[Part] = &[text("USDA, USGS The National Map: Orthoimagery")];
const USGS: MapLayer = layer("UsgsImagery", 0, 16, USGS_CREDIT);
const TOPO_CREDIT: &[Part] = &[text("USGS The National Map")];
const TOPO: MapLayer = layer("UsgsTopo", 0, 16, TOPO_CREDIT);
const OSM_CREDIT: &[Part] = &[
    text("© "),
    (Cow::Borrowed("OpenStreetMap"), "https://www.openstreetmap.org/copyright"),
    text(" contributors"),
];
const OSM: MapLayer = layer("OpenStreetMap", 0, 19, OSM_CREDIT);
const FAA: &[Part] = &[text("FAA Aeronautical Information Services")];
/// The chart's service has levels 8 to 12 only.
pub const CHART: MapLayer = layer("FaaVfrSectional", 8, 12, FAA);
const GOOGLE: &[Part] = &[text("© Google")];
const MICROSOFT: &[Part] = &[text("© Microsoft")];

const fn google(name: &'static str) -> MapLayer {
    layer(name, 0, 21, GOOGLE)
}

const fn bing(name: &'static str) -> MapLayer {
    layer(name, 1, 20, MICROSOFT)
}

/// Google's labels: over every other picture, the overlays too.
pub const LABELS: &str = "GoogleHybridMap";

fn built_in() -> Vec<MapType> {
    let one = |id, kind, source, layers: &[MapLayer], commercial| MapType {
        id: Cow::Borrowed(id),
        kind,
        source: Cow::Borrowed(source),
        layers: layers.to_vec(),
        commercial,
    };
    let (google_sat, labels) = (google("GoogleSatelliteMap"), google(LABELS));
    vec![
        one(
            DEFAULT,
            Kind::Satellite,
            tr!("map source: open data" => "Open (Sentinel-2, USGS)"),
            &[EOX, USGS],
            false,
        ),
        one("google-sat", Kind::Satellite, "Google", std::slice::from_ref(&google_sat), true),
        one("bing-sat", Kind::Satellite, "Bing", &[bing("BingSatelliteMap")], true),
        one("google-hybrid", Kind::Hybrid, "Google", &[google_sat.clone(), labels], true),
        one("bing-hybrid", Kind::Hybrid, "Bing", &[bing("BingHybridMap")], true),
        one("osm", Kind::Street, "OpenStreetMap", &[OSM], false),
        one("google-map", Kind::Street, "Google", &[google("GoogleMap")], true),
        // USGS's covers the US only: OpenStreetMap shows elsewhere.
        one("usgs-topo", Kind::Topo, "USGS (US)", &[OSM, TOPO], false),
        // The imagery shows outside the US, and further out than the chart goes.
        one(SECTIONAL, Kind::Sectional, "FAA", &[EOX, USGS, CHART], false),
    ]
}

/// The built-in ones, then the user's servers that are maps.
fn all(servers: &[Server]) -> Vec<MapType> {
    let mut types = built_in();
    types.extend(servers.iter().filter_map(|s| {
        let mut layers = if s.overlay { vec![EOX, USGS] } else { Vec::new() };
        layers.push(s.layer());
        Some(MapType {
            id: format!("custom:{}", s.id).into(),
            kind: s.kind.map()?,
            source: s.name.clone().into(),
            layers,
            commercial: false,
        })
    }));
    types
}

/// What the menus offer: not a Google / Bing source with nothing in the cache while its downloads
/// are off, which would only show an empty map, and none of them in a web page. `cached`: the layers
/// with tiles.
pub fn offered(servers: &[Server], downloads: bool, cached: &[String]) -> Vec<MapType> {
    let mut types = all(servers);
    types.retain(|t| !t.commercial || (platform::DESKTOP && downloads) || t.layers.iter().all(|l| cached.iter().any(|c| *c == l.name)));
    types
}

/// The one saved, else the default: a server that was removed, or a source not offered now. The
/// setting stays, so the choice comes back with it.
pub fn of<'a>(id: &str, types: &'a [MapType]) -> Option<&'a MapType> {
    types.iter().find(|t| t.id == id).or_else(|| types.first())
}

pub fn kinds(types: &[MapType]) -> impl Iterator<Item = Kind> {
    Kind::ALL.into_iter().filter(|k| types.iter().any(|t| t.kind == *k))
}

/// The source last chosen for each kind: Satellite, Hybrid and back comes to the same one.
pub const KIND_SOURCE: Key<BTreeMap<String, String>> = Key::new("map.kindSource", BTreeMap::new);

/// What to show when another kind is chosen: its source of last time, else the same source as now,
/// else its first.
pub fn for_kind<'a>(kind: Kind, now: &MapType, types: &'a [MapType], last: &BTreeMap<String, String>) -> Option<&'a MapType> {
    let of_kind = || types.iter().filter(move |t| t.kind == kind);
    let last = last.get(kind.id());
    of_kind()
        .find(|t| last.is_some_and(|l| t.id == *l))
        .or_else(|| of_kind().find(|t| t.source == now.source))
        .or_else(|| of_kind().next())
}

#[cfg(test)]
mod tests {
    use super::super::servers::ServerKind;
    use super::*;

    fn ids(types: &[MapType]) -> Vec<&str> {
        types.iter().map(|t| &*t.id).collect()
    }

    #[test]
    fn layers_are_mcs_maps() {
        for t in built_in() {
            for l in &t.layers {
                let known = mcs_map::tiles::layer(&l.name).unwrap_or_else(|| panic!("{} is not a layer of mcs-map", l.name));
                assert_eq!(known.commercial, t.commercial, "{}", l.name);
                assert!(!l.attribution.is_empty());
            }
        }
        assert!(!built_in()[0].commercial, "the default is open");
    }

    #[test]
    fn google_and_bing_only_when_cached_or_allowed() {
        let open = ["open-sat", "osm", "usgs-topo", "faa-sectional"];
        assert_eq!(ids(&offered(&[], false, &[])), open);
        assert_eq!(offered(&[], true, &[]).len(), 9);
        // Hybrid needs imagery and labels both.
        let with = |l: &[&str]| offered(&[], false, &l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(!ids(&with(&["GoogleHybridMap"])).contains(&"google-hybrid"));
        let both = with(&["GoogleHybridMap", "GoogleSatelliteMap"]);
        assert!(ids(&both).contains(&"google-hybrid") && ids(&both).contains(&"google-sat"));
        // Saved but not offered: the default shows.
        assert_eq!(of("google-hybrid", &offered(&[], false, &[])).unwrap().id, DEFAULT);
    }

    #[test]
    fn another_kind_keeps_the_source() {
        let types = offered(&[], true, &[]);
        let google = of("google-sat", &types).unwrap();
        let mut last = BTreeMap::new();
        assert_eq!(for_kind(Kind::Hybrid, google, &types, &last).unwrap().id, "google-hybrid");
        assert_eq!(for_kind(Kind::Topo, google, &types, &last).unwrap().id, "usgs-topo");
        last.insert("satellite".into(), "bing-sat".into());
        assert_eq!(for_kind(Kind::Satellite, google, &types, &last).unwrap().id, "bing-sat");
    }

    #[test]
    fn the_users_servers_join_their_kind() {
        let mut s = Server::new("org", "Org", ServerKind::Topo, "https://a/{z}/{x}/{y}.png");
        let types = offered(std::slice::from_ref(&s), false, &[]);
        let t = of("custom:org", &types).unwrap();
        assert_eq!((t.kind, &*t.source, &*t.layers[0].name), (Kind::Topo, "Org", "Custom-org"));
        s.overlay = true;
        assert_eq!(of("custom:org", &offered(std::slice::from_ref(&s), false, &[])).unwrap().layers.len(), 3);
        s.kind = ServerKind::Overlay;
        assert_eq!(offered(&[s], false, &[]).len(), 4, "an overlay is no map type");
    }
}
