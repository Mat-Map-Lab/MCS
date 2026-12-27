//! The maps that are open: one [`MapView`] for each Flight Map and Mission Map panel, on whatever
//! screen or in a window of its own, over one [`MapWorld`].

use std::collections::{BTreeMap, BTreeSet};

use eframe::egui;

use crate::camera::Camera;
use crate::dock::{Dock, Pane, Panel, Screen};
use crate::map_view::MapView;
use crate::map_world::MapWorld;
use crate::mission::geo::LatLon;
use crate::mission::layers::Role;

/// A screen's copy of a map: the first copies on two screens are two maps.
pub type MapId = (Screen, Pane);

/// What the settings of a map end in (`settings::Key::at`): its own; and those which a Flight Map, a
/// Mission Map and a Log Map have by the same names. First copies are maps of their own on each screen.
pub fn copies_of(screen: Screen, pane: &Pane) -> [String; 2] {
    if !pane.copy.is_empty() {
        return [pane.copy.clone(), pane.copy.clone()];
    }
    let [own, plan, log] = first_copies(screen);
    let at = |home| if screen == home { String::new() } else { own.clone() };
    match pane.panel {
        Panel::LogMap => [log.clone(), log],
        Panel::PlanMap => [at(Screen::Mission), plan],
        _ => [at(Screen::Flight), at(Screen::Flight)],
    }
}

/// All that the first maps on a screen have of their own there.
pub fn first_copies(screen: Screen) -> [String; 3] {
    let s = String::from(screen);
    [s.clone(), format!("{s}.plan"), format!("{s}.log")]
}

/// What the command line says of the maps.
#[derive(Clone, Default)]
pub struct Start {
    pub camera: Option<Camera>,
    pub map_type: Option<String>,
    /// Bearing, tilt.
    pub three_d: Option<(f64, f64)>,
}

pub struct Maps {
    pub world: MapWorld,
    views: BTreeMap<MapId, MapView>,
    /// Drawn this frame.
    drawn: BTreeSet<MapId>,
    /// The one the mouse was on last.
    last: Option<MapId>,
    start: Start,
}

pub fn is_map(p: Panel) -> bool {
    matches!(p, Panel::Map | Panel::PlanMap)
}

impl Maps {
    pub fn new(world: MapWorld, start: Start) -> Self {
        Self {
            world,
            views: BTreeMap::new(),
            drawn: BTreeSet::new(),
            last: None,
            start,
        }
    }

    /// Before a frame: closed maps go, one just opened starts as the one it was opened beside.
    pub fn begin(&mut self, ctx: &egui::Context, dock: &mut Dock) {
        self.world.begin(ctx);
        for (new, beside) in std::mem::take(&mut dock.opened) {
            let Some(from) = beside.filter(|b| self.views.contains_key(b)) else {
                continue;
            };
            let mut map = MapView::new(&self.world, (new.0, &new.1), None, None);
            if let Some(from) = self.views.get(&from) {
                map.start_as(from);
            }
            self.views.insert(new, map);
        }
        // Not before: one dragged to another screen's window is closed on its own.
        self.views.retain(|id, _| dock.holds_on(id.0, &id.1));
        self.drawn.clear();
    }

    /// The map to draw in a panel, made when it is first seen.
    pub fn get(&mut self, screen: Screen, pane: &Pane, ctx: &egui::Context) -> (&mut MapWorld, &mut MapView) {
        let id = (screen, pane.clone());
        self.drawn.insert(id.clone());
        let (world, s) = (&mut self.world, &self.start);
        let map = self.views.entry(id).or_insert_with(|| {
            if pane.panel == Panel::Hud {
                return MapView::synthetic(world, &pane.copy);
            }
            let mut map = MapView::new(world, (screen, pane), s.camera, s.map_type.clone());
            if let Some((bearing, tilt)) = s.three_d {
                map.size_px = [1600.0, 850.0];
                map.seat = Some(crate::map_ui::view_3d::Seat::Orbit);
                map.set_three_d(true, world, ctx);
                if let Some(t) = &mut map.three_d {
                    (t.orbit.bearing, t.orbit.tilt) = (bearing, tilt);
                }
            }
            map
        });
        (world, map)
    }

    /// The mouse is on this one.
    pub fn used(&mut self, screen: Screen, pane: &Pane) {
        if self.last.as_ref().is_none_or(|l| l.0 != screen || l.1 != *pane) {
            self.last = Some((screen, pane.clone()));
        }
    }

    /// A map that broke is made anew when it is opened again.
    pub fn forget(&mut self, screen: Screen, pane: &Pane) {
        self.views.remove(&(screen, pane.clone()));
    }

    /// Each is made anew from what is saved.
    pub fn forget_all(&mut self) {
        self.views.clear();
        self.last = None;
    }

    /// After all of a frame's maps are drawn.
    pub fn end(&mut self) {
        self.world.cache.load_wanted();
        for (id, map) in &mut self.views {
            if !self.drawn.contains(id) {
                map.hide();
            }
        }
    }

    /// The plan is being edited on a Flight Map in view.
    pub fn planning(&self) -> bool {
        self.views.iter().any(|(id, m)| m.planning() && self.drawn.contains(id))
    }

    /// Show these points of the plan on every map it is edited on. False: none is in view.
    pub fn fit_plan(&mut self, points: &[LatLon]) -> bool {
        let mut done = false;
        for (id, map) in &mut self.views {
            if self.drawn.contains(id) && map.role() == Role::Plan {
                map.show_all(points);
                done = true;
            }
        }
        done
    }

    pub fn save(&self) {
        self.views.iter().filter(|(id, _)| self.drawn.contains(*id)).for_each(|(_, m)| m.save());
    }

    /// The map in view the status bar speaks of.
    pub fn shown(&self) -> Option<&MapView> {
        let last = self.last.as_ref().filter(|l| self.drawn.contains(*l));
        self.views.get(last.or_else(|| self.drawn.iter().find(|id| is_map(id.1.panel)))?)
    }

    /// Where the map used last looks, and its map type.
    pub fn look(&self) -> Option<(Camera, String)> {
        let last = self.last.as_ref().and_then(|l| self.views.get(l));
        last.or_else(|| self.views.values().find(|m| !m.synthetic))
            .map(|m| (m.shown_view(), m.map_type().into()))
    }

    pub fn tiles_pending(&self) -> usize {
        self.world.cache.loader.pending() + self.views.values().map(MapView::heights_pending).sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No two maps have a setting in common, whatever their kinds and screens.
    #[test]
    fn every_map_has_settings_of_its_own() {
        let mut seen = BTreeSet::new();
        for screen in [Screen::Flight, Screen::Mission, Screen::Review, Screen::User(5)] {
            for panel in [Panel::Map, Panel::PlanMap, Panel::LogMap] {
                let [_, shared] = copies_of(screen, &panel.into());
                assert!(seen.insert(shared.clone()), "{panel:?} on {screen:?}: {shared:?}");
            }
        }
        let copy = Pane {
            panel: Panel::PlanMap,
            copy: "x".into(),
        };
        assert_eq!(copies_of(Screen::Flight, &copy), ["x", "x"]);
        // A screen deleted takes all of its own with it.
        let own = first_copies(Screen::User(5));
        assert!(own.iter().all(|c| seen.contains(c)));
    }
}
