//! The mission's elements: what shapes the lists or is there to look at, and is never sent to the
//! vehicle itself. Surveys, runways, ground stations and overlays; one of them is selected.

use super::*;

/// In the order they are listed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Element {
    Survey(u32),
    Runway(u32),
    /// The ground station at home: always there.
    Home,
    Station(u32),
    Overlay(u32),
}

/// One after those taken.
pub(super) fn free_id(taken: impl Iterator<Item = u32>) -> u32 {
    let taken: BTreeSet<u32> = taken.collect();
    let next = taken.last().map_or(Some(1), |l| l.checked_add(1));
    next.or_else(|| (1..).find(|i| !taken.contains(i))).unwrap_or(1)
}

impl Plan {
    pub fn elements(&self) -> Vec<Element> {
        let surveys = self.surveys().iter().map(|v| Element::Survey(v.id));
        let runways = self.runways().iter().map(|r| Element::Runway(r.id));
        let stations = self.gcs.points.iter().map(|p| Element::Station(p.id));
        let overlays = self.overlays.iter().map(|o| Element::Overlay(o.id));
        surveys.chain(runways).chain([Element::Home]).chain(stations).chain(overlays).collect()
    }

    pub fn overlays(&self) -> &[MapOverlay] {
        &self.overlays
    }

    /// Changes whenever one of them does, for what is made from them.
    pub fn overlays_revision(&self) -> u64 {
        self.overlays_changed
    }

    pub fn gcs(&self) -> &GroundStations {
        &self.gcs
    }

    pub fn station(&self, id: u32) -> Option<&GcsPoint> {
        self.gcs.points.iter().find(|p| p.id == id)
    }

    pub fn overlay(&self, id: u32) -> Option<&MapOverlay> {
        self.overlays.iter().find(|o| o.id == id)
    }

    /// Change the ground stations. `live`: as for `edit`. Whether something changed.
    pub fn edit_gcs(&mut self, live: Option<u64>, f: impl FnOnce(&mut GroundStations)) -> bool {
        let was = self.gcs.clone();
        f(&mut self.gcs);
        if self.gcs == was {
            return false;
        }
        let gcs = Some(was);
        self.record(live, Step { gcs, ..Step::default() });
        self.settle();
        true
    }

    pub fn edit_station(&mut self, id: u32, live: Option<u64>, f: impl FnOnce(&mut GcsPoint)) -> bool {
        self.edit_gcs(live, |g| {
            if let Some(p) = g.points.iter_mut().find(|p| p.id == id) {
                f(p);
                p.lon = wrap_lon(p.lon);
            }
        })
    }

    pub fn edit_overlays(&mut self, live: Option<u64>, f: impl FnOnce(&mut Vec<MapOverlay>)) -> bool {
        let was = self.overlays.clone();
        f(&mut self.overlays);
        if self.overlays == was {
            return false;
        }
        self.overlays_changed += 1;
        let overlays = Some(was);
        self.record(live, Step { overlays, ..Step::default() });
        self.settle();
        true
    }

    pub fn edit_overlay(&mut self, id: u32, live: Option<u64>, f: impl FnOnce(&mut MapOverlay)) -> bool {
        self.edit_overlays(live, |all| {
            if let Some(o) = all.iter_mut().find(|o| o.id == id) {
                f(o);
            }
        })
    }

    /// Drawn with the overlays of another plan (a flight log's map).
    pub fn show_overlays(&mut self, all: &[MapOverlay]) {
        self.overlays = all.to_vec();
        self.overlays_changed += 1;
        self.revision += 1;
    }

    pub fn element(&self) -> Option<Element> {
        self.element
    }

    pub fn select_element(&mut self, e: Option<Element>) {
        self.element = e.filter(|e| self.has_element(*e));
        self.picked_shape = self.shape();
    }

    pub fn has_element(&self, e: Element) -> bool {
        match e {
            Element::Survey(id) => self.survey_of(id).is_some(),
            Element::Runway(id) => self.runway_of(id).is_some(),
            Element::Home => true,
            Element::Station(id) => self.station(id).is_some(),
            Element::Overlay(id) => self.overlay(id).is_some(),
        }
    }

    /// The survey selected.
    pub fn survey(&self) -> Option<u32> {
        match self.element {
            Some(Element::Survey(id)) => Some(id),
            _ => None,
        }
    }

    /// Not drawn on the maps. What it does in the mission it still does.
    pub fn is_hidden(&self, e: Element) -> bool {
        match e {
            Element::Survey(id) => self.survey_of(id).is_some_and(|v| v.hidden),
            Element::Runway(id) => self.runway_of(id).is_some_and(|r| r.hidden),
            Element::Home => false,
            Element::Station(id) => self.station(id).is_some_and(|p| p.hidden),
            Element::Overlay(id) => self.overlay(id).is_some_and(|o| !o.visible),
        }
    }

    pub fn set_hidden(&mut self, e: Element, hidden: bool) {
        match e {
            Element::Survey(id) => self.edit_look(|s| {
                if let Some(v) = s.surveys.iter_mut().find(|v| v.id == id) {
                    v.hidden = hidden;
                }
            }),
            Element::Runway(id) => self.edit_runway_look(id, |r| r.hidden = hidden),
            Element::Home => {}
            Element::Station(id) => _ = self.edit_station(id, None, |p| p.hidden = hidden),
            Element::Overlay(id) => _ = self.edit_overlay(id, None, |o| o.visible = !hidden),
        }
    }

    /// Can't be changed on the maps. In its settings it still can.
    pub fn is_locked(&self, e: Element) -> bool {
        match e {
            Element::Survey(id) => self.survey_of(id).is_some_and(|v| v.locked),
            Element::Runway(id) => self.runway_of(id).is_some_and(|r| r.locked),
            Element::Home => self.home_locks().contains(&LockAttr::Pos),
            Element::Station(id) => self.station(id).is_some_and(|p| p.locked),
            Element::Overlay(id) => self.overlay(id).is_some_and(|o| o.locked),
        }
    }

    /// Whether a locked survey's waypoints are among those selected.
    pub fn selects_locked(&self) -> bool {
        let picked = self.rows().iter().filter(|r| self.selected().contains(&r.uid));
        picked.filter_map(|r| r.survey).any(|id| self.is_locked(Element::Survey(id)))
    }

    /// Nothing while there is no home to lock.
    pub fn set_locked(&mut self, e: Element, locked: bool) {
        if locked {
            self.let_go_of(e);
        }
        match e {
            Element::Survey(id) => self.edit_look(|s| {
                if let Some(v) = s.surveys.iter_mut().find(|v| v.id == id) {
                    v.locked = locked;
                }
            }),
            Element::Runway(id) => self.edit_runway_look(id, |r| r.locked = locked),
            Element::Home => self.edit_look(|s| {
                if let Some(h) = &mut s.home {
                    h.locks.retain(|l| *l != LockAttr::Pos);
                    if locked {
                        h.locks.push(LockAttr::Pos);
                    }
                }
            }),
            Element::Station(id) => _ = self.edit_station(id, None, |p| p.locked = locked),
            Element::Overlay(id) => _ = self.edit_overlay(id, None, |o| o.locked = locked),
        }
    }

    pub fn remove_element(&mut self, e: Element) {
        match e {
            Element::Survey(id) => self.remove_survey(id),
            Element::Runway(id) => self.remove_runway(id),
            Element::Home => {}
            Element::Station(id) => _ = self.edit_gcs(None, |g| g.points.retain(|p| p.id != id)),
            Element::Overlay(id) => _ = self.edit_overlays(None, |all| all.retain(|o| o.id != id)),
        }
    }

    /// What named something that is gone (deleted, undone) lets go of it.
    pub(super) fn settle(&mut self) {
        self.revision += 1;
        self.element = self.element.filter(|e| self.has_element(*e));
        self.picked_shape = self.shape();
        self.settle_hand();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locking_ends_what_clicks_would_add_to_it() {
        let mut p = Plan::default();
        let area = vec![[41.1, -87.0], [41.1, -87.002], [41.102, -87.002]];
        let v = survey_rows::new_survey(p.surveys(), area, 100.0, RELATIVE);
        p.edit_surveys(None, |all| all.push(v));
        p.draw(Drawing::Survey(1));
        p.set_locked(Element::Survey(1), true);
        assert_eq!((p.drawing(), p.tool()), (None, None));
        // Asked for in its settings, it still goes on.
        p.draw(Drawing::Survey(1));
        assert_eq!(p.drawing(), Some(Drawing::Survey(1)));
        p.put_down();

        let k = p.start_shape(ShapeKind::Line, (41.0, -87.0));
        p.add_shape_corner(k, None, (41.0, -87.1), None);
        p.set_locked(Element::Overlay(k.overlay), true);
        assert!(p.drawing().is_none() && p.is_locked(Element::Overlay(k.overlay)));

        let id = p.add_station(41.0, -87.0);
        p.pick_up_once(Tool::Place(id));
        p.set_locked(Element::Station(id), true);
        assert_eq!(p.tool(), None);
    }

    #[test]
    fn a_locked_element_is_saved_and_still_changed_by_its_settings() {
        let mut p = Plan::default();
        p.set_locked(Element::Home, true);
        assert!(!p.is_locked(Element::Home), "no home yet");
        p.set_home(41.0, -87.0, Some(180.0), None);
        let area = vec![[41.1, -87.0], [41.1, -87.002], [41.102, -87.002], [41.102, -87.0]];
        let v = survey_rows::new_survey(p.surveys(), area, 100.0, RELATIVE);
        p.edit_surveys(None, |all| all.push(v));
        p.runway_click((41.0, -87.0));
        p.runway_click((41.0, -86.99));
        let gcs = p.add_station(41.3, -87.0);
        let overlay = p.add_overlay("Roads".into(), String::new(), Vec::new());
        let rev = p.mission.revision;
        p.mark_saved(MissionKind::Mission, rev);
        for e in p.elements() {
            p.set_locked(e, true);
            assert!(p.is_locked(e));
            let what = p.steps().0.last().map(|s| s.to_string()).unwrap_or_default();
            assert!(what.starts_with("Lock "), "{what}");
        }
        assert!(!p.doc(MissionKind::Mission).dirty, "nothing new to write");
        let n = p.elements().len();
        for _ in 0..n {
            p.undo();
            assert!(!p.doc(MissionKind::Mission).dirty);
        }
        assert!(!p.elements().into_iter().any(|e| p.is_locked(e)));
        for _ in 0..n {
            p.redo();
            assert!(!p.doc(MissionKind::Mission).dirty);
        }

        let mut back = Plan::default();
        back.open(p.file(), None);
        assert!(back.elements().into_iter().all(|e| back.is_locked(e)));

        assert!(p.edit_point(None, Some(41.01), None, None, None));
        assert_eq!(p.home().map(|h| h.x), Some(41.01));
        assert!(p.edit_station(gcs, None, |s| s.lat = 41.4) && p.move_runway_end(1, 1, (41.0, -86.98), None));
        assert!(p.elements().into_iter().all(|e| p.is_locked(e)), "still locked");

        // What is drawn now goes into another overlay.
        p.select_element(Some(Element::Overlay(overlay)));
        assert_ne!(p.start_shape(ShapeKind::Point, (41.0, -87.0)).overlay, overlay);
        p.set_locked(Element::Overlay(overlay), false);
        p.select_element(Some(Element::Overlay(overlay)));
        assert_eq!(p.start_shape(ShapeKind::Point, (41.0, -87.0)).overlay, overlay);
    }

    #[test]
    fn a_hidden_element_does_what_it_did_and_deleting_it_can_be_undone() {
        let mut p = Plan::default();
        p.set_home(41.0, -87.0, Some(180.0), None);
        let area = vec![[41.1, -87.0], [41.1, -87.002], [41.102, -87.002], [41.102, -87.0]];
        let v = survey_rows::new_survey(p.surveys(), area, 100.0, RELATIVE);
        p.edit_surveys(None, |all| all.push(v));
        p.runway_click((41.0, -87.0));
        p.runway_click((41.0, -86.99));
        let gcs = p.add_station(41.3, -87.0);
        p.add_overlay("Roads".into(), "roads.kml".into(), Vec::new());
        let all = p.elements();
        assert_eq!(
            all,
            [
                Element::Survey(1),
                Element::Runway(1),
                Element::Home,
                Element::Station(gcs),
                Element::Overlay(1)
            ]
        );
        // As a file from another program may have it: not where MCS would put it.
        if let Some(r) = p.mission.state.rows.first_mut() {
            r.item.x += 0.001;
        }
        let rev = p.mission.revision;
        p.mark_saved(MissionKind::Mission, rev);
        let rows = p.rows().to_vec();
        for e in all {
            p.set_hidden(e, true);
            assert_eq!(p.is_hidden(e), e != Element::Home);
        }
        assert_eq!(p.rows(), rows, "the track stays");
        assert!(!p.doc(MissionKind::Mission).dirty, "nothing new to write");
        let file = p.file();
        assert!(file.surveys[0].hidden && file.runways[0].hidden && file.gcs.points[0].hidden && file.gcs.points[0].enabled);
        for e in p.elements() {
            p.select_element(Some(e));
            p.remove_element(e);
            assert_eq!(p.element(), (e == Element::Home).then_some(e));
        }
        assert_eq!(p.elements(), [Element::Home]);
        (0..4).for_each(|_| p.undo());
        assert_eq!((p.file(), p.rows().len()), (file, rows.len()));
    }
}
