//! What is laid over a map's pictures (src/panels/map/overlaySetting.ts): nothing, or one of the
//! chart, weather radar, the ground's colors or the user's overlay servers, each see-through by
//! its own amount.

use mcs_ui::tr;
use std::borrow::Cow;
use std::collections::BTreeMap;

use mcs_map::frame_loop::LoopSource;
use mcs_map::radar;
use serde::{Deserialize, Serialize};

use super::servers::{Server, ServerKind};
use super::sources::CHART;
use crate::platform;
use crate::settings::Key;
use crate::tiles::{MapLayer, Part};

pub const NONE: &str = "none";
const LEAST: f32 = 0.1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// "none", or an [`Overlay`]'s.
    pub id: String,
    /// Of each overlay ever changed.
    pub opacity: BTreeMap<String, f32>,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            id: NONE.into(),
            opacity: BTreeMap::new(),
        }
    }
}

/// What a 2D map shows until it is given its own (`map_view::Keys`): once one for them all.
pub const FLAT: Key<Choice> = Key::new("map.overlay", || from_before(&BEFORE.get()));

/// The sectional overlay's own setting, from before there were others.
const BEFORE: Key<serde_json::Value> = Key::new("map.sectional", || serde_json::Value::Null);

fn from_before(old: &serde_json::Value) -> Choice {
    let mut c = Choice::default();
    if old["overlay"] == true {
        c.id = SECTIONAL.into();
    }
    if let Some(v) = old["opacity"].as_f64() {
        c.opacity.insert(SECTIONAL.into(), v as f32);
    }
    c
}

impl Choice {
    pub fn opacity_of(&self, o: &Overlay) -> f32 {
        let saved = self.opacity.get(&*o.id).copied().filter(|v| v.is_finite());
        saved.unwrap_or(o.opacity).clamp(LEAST, 1.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    pub source: LoopSource,
    /// Its frames' layers are `<base>@<unix seconds>`.
    pub base: Cow<'static, str>,
    pub max_zoom: u8,
    pub attribution: Cow<'static, [Part]>,
    /// Its frames not shown are loaded only while it plays: looking at the radar costs one frame.
    pub ahead_only_playing: bool,
    /// Its age turns into a caution.
    pub radar: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Tiles(MapLayer),
    Loop(Loop),
    /// The ground colored by its height.
    Terrain,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Overlay {
    pub id: Cow<'static, str>,
    pub label: Cow<'static, str>,
    pub about: Cow<'static, str>,
    pub what: What,
    /// Until the user changes it.
    pub opacity: f32,
}

pub const SECTIONAL: &str = "sectional";

const IEM: &[Part] = &[
    (Cow::Borrowed("NEXRAD mosaic: "), ""),
    (Cow::Borrowed("Iowa Environmental Mesonet"), "https://mesonet.agron.iastate.edu/"),
    (Cow::Borrowed(", Iowa State University (NWS radars)"), ""),
];
const NOAA: &[Part] = &[
    (Cow::Borrowed("Radar: "), ""),
    (Cow::Borrowed("NOAA, National Weather Service"), "https://www.weather.gov/"),
    (Cow::Borrowed(" (MRMS)"), ""),
];

fn built_in() -> [Overlay; 4] {
    let radar = |id, label, about, source, base, attribution| Overlay {
        id: Cow::Borrowed(id),
        label: Cow::Borrowed(label),
        about: Cow::Borrowed(about),
        what: What::Loop(Loop {
            source,
            base: Cow::Borrowed(base),
            // NOAA's are 512 px of a level less, the same detail: `tiles::MapTiles` quarters them.
            max_zoom: radar::RADAR_MAX_ZOOM as u8,
            attribution: Cow::Borrowed(attribution),
            ahead_only_playing: true,
            radar: true,
        }),
        opacity: 0.7,
    };
    [
        Overlay {
            id: Cow::Borrowed(SECTIONAL),
            label: Cow::Borrowed(tr!("map overlay: FAA VFR sectional chart" => "Sectional")),
            about: Cow::Borrowed(tr!("The FAA VFR sectional chart (US only; zoom level 8 and closer)")),
            what: What::Tiles(CHART),
            opacity: 0.6,
        },
        radar(
            "iem",
            tr!("IEM Radar"),
            tr!(
                "NEXRAD radar mosaic of the continental US by the Iowa Environmental Mesonet, a frame every 5 minutes. For situational awareness only, not \
             a weather briefing."
            ),
            LoopSource::Iem,
            radar::IEM_BASE,
            IEM,
        ),
        radar(
            "noaa",
            tr!("NOAA Radar"),
            tr!(
                "The National Weather Service's quality-controlled radar (MRMS) of the continental US, Alaska, Hawaii, the Caribbean and Guam, a frame every \
             6-8 minutes. For situational awareness only, not a weather briefing."
            ),
            LoopSource::Noaa,
            radar::NOAA_BASE,
            NOAA,
        ),
        Overlay {
            id: Cow::Borrowed("terrain"),
            label: Cow::Borrowed(tr!("map overlay: ground colored by elevation" => "Terrain")),
            about: Cow::Owned(tr!(
                "The ground colored from the lowest (purple) to the highest (red) point in view, with hill shading, from the {source} terrain data (zoom level \
                 9 and closer; missing terrain downloads while Online). Not for terrain clearance.",
                source = crate::data_dir::mission_ground()
            )),
            what: What::Terrain,
            opacity: 0.6,
        },
    ]
}

/// The menu's: the built-in ones, then the user's servers that are overlays.
pub fn offered(servers: &[Server]) -> Vec<Overlay> {
    let mine = servers.iter().filter_map(|s| {
        let layer = s.layer();
        let what = match (s.kind, &s.frame_loop) {
            (ServerKind::Overlay, _) => What::Tiles(layer),
            (ServerKind::OverlayLoop, Some(_)) => What::Loop(Loop {
                source: LoopSource::Custom { id: s.id.clone() },
                base: layer.name,
                max_zoom: layer.max_zoom,
                attribution: layer.attribution,
                ahead_only_playing: false,
                radar: false,
            }),
            _ => return None,
        };
        Some(Overlay {
            id: format!("custom:{}", s.id).into(),
            label: s.name.clone().into(),
            about: tr!("Your tile server: {url}", url = s.url).into(),
            what,
            opacity: 0.7,
        })
    });
    // Radar servers answer programs, not other sites' pages.
    let here = |o: &Overlay| platform::DESKTOP || !matches!(o.what, What::Loop(_));
    built_in().into_iter().chain(mine).filter(here).collect()
}

impl Overlay {
    pub fn is_mine(&self) -> bool {
        self.id.starts_with("custom:")
    }
}

/// The one chosen, if it is offered. The sectional map has the chart already: not once more on it.
pub fn of<'a>(choice: &Choice, all: &'a [Overlay], on_chart: bool) -> Option<&'a Overlay> {
    all.iter().find(|o| o.id == choice.id).filter(|o| !(on_chart && o.id == SECTIONAL))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_over_the_map_with_its_own_opacity() {
        let mut wx = Server::new("wx", "WX", ServerKind::OverlayLoop, "https://a/{time}/{z}/{x}/{y}");
        wx.frame_loop = Some(super::super::servers::DEFAULT_LOOP);
        let all = offered(&[wx, Server::new("m", "Map", ServerKind::Street, "u")]);
        assert_eq!(
            all.iter().map(|o| &*o.id).collect::<Vec<_>>(),
            ["sectional", "iem", "noaa", "terrain", "custom:wx"]
        );
        let c: Choice = serde_json::from_str(r#"{"id":"sectional","opacity":{"sectional":0.01,"iem":0.4}}"#).unwrap();
        assert!(of(&c, &all, true).is_none(), "the sectional map has it");
        assert_eq!(c.opacity_of(of(&c, &all, false).unwrap()), LEAST);
        assert_eq!((c.opacity_of(&all[1]), c.opacity_of(&all[2])), (0.4, 0.7));
        let old = from_before(&serde_json::json!({ "overlay": true, "opacity": 0.5 }));
        assert_eq!((&*old.id, old.opacity_of(&all[0])), (SECTIONAL, 0.5));
        assert_eq!(from_before(&serde_json::Value::Null), Choice::default());
        let gone = Choice { id: "custom:gone".into(), ..c };
        assert!(of(&gone, &all, false).is_none());
    }
}
