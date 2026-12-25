//! What plugins draw on the maps (src/plugins/pluginServices.ts, the shapes of
//! src/panels/map/pluginOverlay.ts): the map asks for it when [`Drawings::revision`] changed, and
//! says where the user dropped a marker. Only services with the `map` permission get here.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use eframe::egui::Color32;
use serde_json::Value;

/// A point, a line or a filled ring of a plugin's GeoJSON. Colors not given: the theme's accent.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub form: Form,
    pub title: String,
    pub stroke: Option<Color32>,
    pub stroke_width: f32,
    pub stroke_opacity: f32,
    pub fill: Option<Color32>,
    pub fill_opacity: f32,
    pub marker_color: Option<Color32>,
}

/// Positions as (lat, lon), degrees.
#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    Point((f64, f64)),
    Line(Vec<(f64, f64)>),
    /// The outside, then its holes.
    Polygon(Vec<Vec<(f64, f64)>>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub lat: f64,
    pub lon: f64,
    pub label: String,
    pub draggable: bool,
}

/// What one plugin draws. The map's attribution names it: "Plugin: <name>".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    pub name: String,
    pub overlays: BTreeMap<String, Arc<Vec<Shape>>>,
    pub markers: BTreeMap<String, Marker>,
}

/// A marker the user dropped somewhere else.
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub plugin: String,
    pub marker: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Default)]
pub struct Drawings {
    by_plugin: Mutex<BTreeMap<String, Drawing>>,
    moved: Mutex<Vec<Moved>>,
    revision: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drawings {
    /// Goes up with every change.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Everything drawn now, by plugin id.
    pub fn all(&self) -> BTreeMap<String, Drawing> {
        lock(&self.by_plugin).clone()
    }

    /// The user dropped a marker here: it stays there, and its plugin is told.
    pub fn marker_moved(&self, plugin: &str, marker: &str, lat: f64, lon: f64) {
        let mut all = lock(&self.by_plugin);
        let Some(m) = all.get_mut(plugin).and_then(|d| d.markers.get_mut(marker)).filter(|m| m.draggable) else {
            return;
        };
        (m.lat, m.lon) = (lat, lon);
        drop(all);
        self.revision.fetch_add(1, Ordering::Release);
        lock(&self.moved).push(Moved {
            plugin: plugin.into(),
            marker: marker.into(),
            lat,
            lon,
        });
    }

    pub(super) fn take_moved(&self) -> Vec<Moved> {
        std::mem::take(&mut lock(&self.moved))
    }

    pub(super) fn change(&self, plugin: &str, name: &str, f: impl FnOnce(&mut Drawing)) {
        let mut all = lock(&self.by_plugin);
        let d = all.entry(plugin.into()).or_default();
        d.name = name.into();
        f(d);
        drop(all);
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub(super) fn clear(&self, plugin: &str) {
        if lock(&self.by_plugin).remove(plugin).is_some() {
            self.revision.fetch_add(1, Ordering::Release);
        }
    }
}

/// The shapes of a FeatureCollection, a Feature or a geometry; what isn't understood is left out.
pub fn shapes(geojson: &Value) -> Vec<Shape> {
    let mut out = Vec::new();
    add(geojson, &Value::Null, &mut out);
    out
}

fn add(v: &Value, props: &Value, out: &mut Vec<Shape>) {
    let list = |key: &str| v[key].as_array().map_or(&[][..], Vec::as_slice);
    let c = &v["coordinates"];
    let parts = c.as_array().map_or(&[][..], Vec::as_slice);
    let mut push = |form: Option<Form>| out.extend(form.map(|f| shape(f, props)));
    match v["type"].as_str().unwrap_or_default() {
        "FeatureCollection" => list("features").iter().for_each(|f| add(f, props, out)),
        "Feature" => add(&v["geometry"], &v["properties"], out),
        "GeometryCollection" => list("geometries").iter().for_each(|g| add(g, props, out)),
        "Point" => push(position(c).map(Form::Point)),
        "MultiPoint" => parts.iter().for_each(|p| push(position(p).map(Form::Point))),
        "LineString" => push(line(c)),
        "MultiLineString" => parts.iter().for_each(|l| push(line(l))),
        "Polygon" => push(polygon(c)),
        "MultiPolygon" => parts.iter().for_each(|p| push(polygon(p))),
        _ => {}
    }
}

/// GeoJSON has the longitude first.
fn position(v: &Value) -> Option<(f64, f64)> {
    let (lon, lat) = (v.get(0)?.as_f64()?, v.get(1)?.as_f64()?);
    (lat.abs() <= 90.0 && lon.abs() <= 360.0).then_some((lat, lon))
}

fn positions(v: &Value) -> Vec<(f64, f64)> {
    v.as_array().map_or(&[][..], Vec::as_slice).iter().filter_map(position).collect()
}

fn line(v: &Value) -> Option<Form> {
    Some(positions(v)).filter(|p| p.len() >= 2).map(Form::Line)
}

fn polygon(v: &Value) -> Option<Form> {
    let mut rings = v.as_array()?.iter().map(positions);
    let outside = rings.next().filter(|r| r.len() >= 3)?;
    let rings = std::iter::once(outside).chain(rings.filter(|r| r.len() >= 3)).collect();
    Some(Form::Polygon(rings))
}

/// Styled by simplestyle properties, else as the app's defaults.
fn shape(form: Form, props: &Value) -> Shape {
    let color = |key: &str| Color32::from_hex(props[key].as_str()?.trim()).ok();
    let number = |key: &str, default: f64, most: f64| props[key].as_f64().unwrap_or(default).clamp(0.0, most) as f32;
    Shape {
        form,
        title: props["title"].as_str().unwrap_or_default().into(),
        stroke: color("stroke"),
        stroke_width: number("stroke-width", 2.0, 20.0),
        stroke_opacity: number("stroke-opacity", 0.9, 1.0),
        fill: color("fill"),
        fill_opacity: number("fill-opacity", 0.2, 1.0),
        marker_color: color("marker-color"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn geojson_becomes_shapes_and_nonsense_nothing() {
        let v = json!({ "type": "FeatureCollection", "features": [
            { "type": "Feature", "properties": { "stroke": "#ff8800", "stroke-width": 99, "title": "Path" },
              "geometry": { "type": "LineString", "coordinates": [[-87.61, 41.86], [-87.60, 41.87, 120]] } },
            { "type": "Feature", "properties": { "fill": 7 },
              "geometry": { "type": "Polygon", "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 0]], [[0, 0]]] } },
            { "type": "Feature", "properties": null, "geometry": { "type": "Point", "coordinates": ["x", 1] } },
            { "type": "Feature", "geometry": null },
            7
        ]});
        let s = shapes(&v);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].form, Form::Line(vec![(41.86, -87.61), (41.87, -87.60)]));
        assert_eq!((s[0].stroke, s[0].stroke_width), (Some(Color32::from_rgb(0xff, 0x88, 0)), 20.0));
        assert!(matches!(&s[1].form, Form::Polygon(r) if r.len() == 1 && r[0].len() == 4));
        assert_eq!((s[1].fill, s[1].fill_opacity), (None, 0.2));
        assert!(shapes(&json!("no")).is_empty());
    }

    #[test]
    fn a_dropped_marker_stays_and_is_reported_once() {
        let d = Drawings::default();
        let marker = |draggable| Marker {
            lat: 1.0,
            lon: 2.0,
            label: "Home".into(),
            draggable,
        };
        d.change("los", "Antenna LOS", |d| {
            d.markers.insert("home".into(), marker(true));
            d.markers.insert("fixed".into(), marker(false));
        });
        let before = d.revision();
        d.marker_moved("los", "fixed", 5.0, 6.0);
        d.marker_moved("los", "gone", 5.0, 6.0);
        assert_eq!(d.revision(), before);
        d.marker_moved("los", "home", 30.0, 40.0);
        let m = &d.all()["los"].markers["home"];
        assert_eq!((m.lat, m.lon, m.label.as_str()), (30.0, 40.0, "Home"));
        assert_eq!((d.take_moved().len(), d.take_moved().len()), (1, 0));
        d.clear("los");
        assert!(d.all().is_empty());
    }
}
