//! Where a search goes, not only how: its center worked out from where the thing was last seen, and a
//! second sector search after one that found nothing. What crews do and why: docs/search-patterns.md.

use mcs_geo::{bearing_deg, destination, distance_m};
use mcs_mission::missionfile::{RingTurn, SurveyPattern};

use super::*;
use crate::geo::wrap_lon;
use crate::survey::{drift_end, first_leg, search_center, set_first_leg};

/// Worked with while the survey's settings are open, as `Sightings` are: not in the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LastSeen {
    /// The survey it is for.
    pub survey: u32,
    pub place: Option<LatLon>,
    /// From then until the search starts, s.
    pub seconds: Option<f64>,
}

impl LastSeen {
    /// Where it will be when the search starts (the datum), as the survey is set to drift. None:
    /// something is missing.
    pub fn datum(&self, v: &Survey) -> Option<LatLon> {
        let (at, t, s) = (self.place?, self.seconds?, &v.settings);
        let (lat, lon) = destination(at, s.drift_dir, s.drift_speed * t);
        Some((lat, wrap_lon(lon)))
    }
}

/// A search whose center can be put somewhere: along a line it starts where the line does.
pub fn has_center(v: &Survey) -> bool {
    v.line.is_none() && search_center(v).is_some()
}

/// Where a search's center has drifted to so much later (s). None: it doesn't drift, or has no center.
pub fn later(v: &Survey, seconds: f64) -> Option<LatLon> {
    let [lat, lon] = search_center(v).filter(|_| v.line.is_none())?;
    let m = v.settings.drift_speed * seconds;
    let (lat, lon) = destination((lat, lon), v.settings.drift_dir, m);
    (m > 0.0 && m.is_finite()).then(|| (lat, wrap_lon(lon)))
}

/// Move a search as it is, its center to a place.
fn move_center(v: &mut Survey, to: LatLon) {
    let Some([lat, lon]) = search_center(v).filter(|_| v.line.is_none()) else {
        return;
    };
    if survey_rows::set_circle(v, |c| (c.lat, c.lon) = to) {
        return;
    }
    let from = (lat, lon);
    for p in &mut v.area {
        let at = (p[0], p[1]);
        let (lat, lon) = destination(to, bearing_deg(from, at), distance_m(from, at));
        *p = [lat, wrap_lon(lon)];
    }
}

/// The sector search to fly after this one, unnamed: from where the drift has taken the center by
/// then, turned so that its passes lie halfway between the first one's. For the standard three that
/// is 30° to the right of the last course, as crews fly it: the last course is always the first
/// leg's. (Left turns: to the left.) None: not a sector search over an area, or it has no path.
fn second_search(v: &Survey) -> Option<Survey> {
    let s = &v.settings;
    if s.pattern != SurveyPattern::Sector || !has_center(v) || (s.drift_speed > 0.0 && s.speed <= 0.0) {
        return None;
    }
    let path = survey_rows::kept_path(v, None);
    if path.passes == 0 || path.problem.is_some() {
        return None;
    }
    let mut next = v.clone();
    let turn = 90.0 / path.passes as f64;
    set_first_leg(&mut next, first_leg(v) + if s.turn == RingTurn::Ccw { -turn } else { turn });
    if let Some(([lat, lon], _)) = drift_end(v, &path) {
        move_center(&mut next, (lat, wrap_lon(lon)));
    }
    Some(next)
}

impl Plan {
    pub fn last_seen(&self, survey: u32) -> Option<&LastSeen> {
        self.last_seen.as_ref().filter(|s| s.survey == survey)
    }

    /// Start working out the center. If the drift was measured, the thing was last seen at the second
    /// place; else the next click on a map is where.
    pub fn from_last_seen(&mut self, survey: u32) {
        let measured = self.sightings(survey).and_then(|s| s.places[1]);
        let place = measured.or_else(|| self.seen_again.filter(|s| s.0 == survey).map(|s| s.1));
        self.last_seen = Some(LastSeen { survey, place, seconds: None });
        if place.is_none() {
            self.pick_up_once(Tool::LastSeen(survey));
        }
    }

    pub fn stop_last_seen(&mut self) {
        self.last_seen = None;
        if matches!(self.tool(), Some(Tool::LastSeen(_))) {
            self.put_down();
        }
    }

    /// Clicked or typed.
    pub fn set_last_seen(&mut self, survey: u32, at: LatLon) {
        if let Some(s) = self.last_seen.as_mut().filter(|s| s.survey == survey) {
            s.place = Some(at);
        }
    }

    pub fn set_time_until(&mut self, survey: u32, seconds: Option<f64>) {
        if let Some(s) = self.last_seen.as_mut().filter(|s| s.survey == survey) {
            s.seconds = seconds;
        }
    }

    /// The search is moved to where the thing will be, in one undo step.
    pub fn use_last_seen(&mut self, survey: u32) {
        let v = self.survey_of(survey).filter(|v| has_center(v));
        let Some(to) = v.and_then(|v| self.last_seen(survey)?.datum(v)) else { return };
        self.edit_survey(survey, None, |v| move_center(v, to));
        self.stop_last_seen();
    }

    /// The vehicle starts this much later than the search was worked out for: it goes on to where the
    /// drift has taken things by then, in one undo step.
    pub fn start_late(&mut self, survey: u32, seconds: f64) {
        let Some(to) = self.survey_of(survey).and_then(|v| later(v, seconds)) else {
            return;
        };
        self.edit_survey(survey, None, |v| move_center(v, to));
    }

    /// Whether `search_again` can do something.
    pub fn can_search_again(&self, survey: u32) -> bool {
        self.survey_of(survey).is_some_and(|v| second_search(v).is_some())
    }

    /// A second sector search right after this one in the mission, selected. It is a survey of its own:
    /// changing the first one later doesn't change it.
    pub fn search_again(&mut self, survey: u32) {
        let Some(next) = self.survey_of(survey).and_then(second_search) else { return };
        let v = Survey {
            id: survey_rows::new_id(self.surveys()),
            name: survey_rows::new_name(self.surveys()),
            hidden: false,
            ..next
        };
        let id = v.id;
        // It goes in after the selected row.
        if let Some(row) = self.rows().iter().rev().find(|r| r.survey == Some(survey)).map(|r| r.uid) {
            self.select_only(MissionKind::Mission, row);
        }
        self.edit_surveys(None, |all| all.push(v));
        self.select_element(Some(Element::Survey(id)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::survey::{Point, SECTOR_PASSES, path_for};
    use crate::survey_rows::{new_circle_survey, new_line_survey, new_survey};

    const CENTER: Point = [41.86, -87.6];

    fn ll(p: Point) -> LatLon {
        (p[0], p[1])
    }

    fn sector() -> Survey {
        let mut v = new_circle_survey(&[], CENTER, 100.0, 3);
        (v.settings.speed, v.settings.drift_speed, v.settings.drift_dir) = (10.0, 0.5, 75.0);
        v
    }

    fn plan(v: Survey) -> (Plan, u32) {
        let (mut p, id) = (Plan::default(), v.id);
        p.edit_surveys(None, |all| all.push(v));
        (p, id)
    }

    fn center(p: &Plan, id: u32) -> LatLon {
        ll(search_center(p.survey_of(id).unwrap()).unwrap())
    }

    #[test]
    fn a_late_start_moves_the_search_with_the_drift() {
        let (mut p, id) = plan(sector());
        p.start_late(id, 600.0);
        let c = center(&p, id);
        assert!((distance_m(ll(CENTER), c) - 300.0).abs() < 0.5 && (bearing_deg(ll(CENTER), c) - 75.0).abs() < 0.1);
        p.undo();
        assert!(distance_m(ll(CENTER), center(&p, id)) < 1e-3);
        let mut still = sector();
        still.settings.drift_speed = 0.0;
        assert!(later(&still, 600.0).is_none() && later(&sector(), 0.0).is_none());
    }

    #[test]
    fn the_center_goes_where_the_drift_takes_it() {
        let (mut p, id) = plan(sector());
        let before = p.revision;
        p.from_last_seen(id);
        assert_eq!(p.tool(), Some(Tool::LastSeen(id)));
        let seen = (41.85, -87.61);
        p.set_last_seen(id, seen);
        p.use_last_seen(id);
        assert_eq!(p.revision, before, "no time yet");
        p.set_time_until(id, Some(1200.0));
        p.use_last_seen(id);
        let c = center(&p, id);
        assert!((distance_m(seen, c) - 600.0).abs() < 1.0 && (bearing_deg(seen, c) - 75.0).abs() < 0.1);
        assert!(p.last_seen(id).is_none() && p.tool().is_none());
        p.undo();
        assert!(distance_m(center(&p, id), ll(CENTER)) < 0.01);
    }

    /// The second sighting is where it was last seen, during the measuring and after it.
    #[test]
    fn it_goes_on_from_the_measured_drift() {
        let (mut p, id) = plan(sector());
        let again = (41.851, -87.6);
        p.measure_drift(id);
        p.sighting_click(id, 0, (41.85, -87.6));
        p.sighting_click(id, 1, again);
        p.from_last_seen(id);
        assert_eq!((p.last_seen(id).unwrap().place, p.tool()), (Some(again), None));
        p.stop_last_seen();
        p.set_time_between(id, Some(300.0));
        p.use_sightings(id);
        p.from_last_seen(id);
        assert_eq!(p.last_seen(id).unwrap().place, Some(again));
        p.remove_survey(id);
        assert!(p.last_seen(id).is_none());
    }

    #[test]
    fn an_area_keeps_its_shape_and_a_line_stays() {
        let area = vec![[41.85, -87.61], [41.85, -87.6], [41.86, -87.6], [41.862, -87.612]];
        let mut v = new_survey(&[], area.clone(), 100.0, 3);
        v.settings.pattern = SurveyPattern::Square;
        let to = (41.9, -87.5);
        move_center(&mut v, to);
        assert!(distance_m(ll(search_center(&v).unwrap()), to) < 2.0);
        for (i, j) in [(0, 1), (1, 2), (0, 2), (2, 3)] {
            let side = |a: &[Point]| distance_m(ll(a[i]), ll(a[j]));
            assert!((side(&area) - side(&v.area)).abs() < 1.0);
        }
        let mut line = new_line_survey(&[], vec![[41.85, -87.6], [41.86, -87.6]], 100.0, 3);
        line.settings.pattern = SurveyPattern::Sector;
        let before = line.clone();
        move_center(&mut line, to);
        assert!(line == before && !has_center(&line) && second_search(&line).is_none());
    }

    #[test]
    fn a_second_search_starts_where_the_first_one_ends() {
        let (mut p, id) = plan(sector());
        // Something after it: the second search goes between.
        p.add_waypoint(41.9, -87.6, true);
        let path = path_for(p.survey_of(id).unwrap(), None);
        p.search_again(id);
        let [first, second] = p.surveys() else { panic!("two searches") };
        assert_eq!(p.element(), Some(Element::Survey(second.id)));
        let (end, start) = (ll(*path.points.last().unwrap()), center(&p, second.id));
        assert!(distance_m(end, start) < 1.0, "{end:?} {start:?}");
        assert!((first_leg(second) - 105.0).abs() < 1e-6 && !second.settings.angle_follows_drift);
        assert_eq!((second.settings.drift_speed, second.settings.drift_dir), (0.5, 75.0));
        let order: Vec<_> = p.rows().iter().map(|r| r.survey).collect();
        let at = |id| order.iter().position(|s| *s == id).unwrap();
        assert!(at(Some(first.id)) < at(Some(second.id)) && at(Some(second.id)) < at(None), "{order:?}");
        p.undo();
        assert_eq!(p.surveys().len(), 1);
    }

    /// The manual's 30° are from the last course; here it is taken from the first leg.
    #[test]
    fn the_last_course_is_the_first_one() {
        for (passes, turn) in SECTOR_PASSES.into_iter().flat_map(|n| [(n, RingTurn::Cw), (n, RingTurn::Ccw)]) {
            let mut v = sector();
            (v.settings.drift_speed, v.settings.angle) = (0.0, 40.0);
            (v.settings.sectors, v.settings.turn) = (passes, turn);
            let points = path_for(&v, None).points;
            let [.., a, b] = points.as_slice() else { panic!() };
            assert!((bearing_deg(ll(*a), ll(*b)) - 40.0).abs() < 0.2, "{passes}");
            let turned = first_leg(&second_search(&v).unwrap()) - 40.0;
            let side = if turn == RingTurn::Ccw { -90.0 } else { 90.0 };
            assert!((turned - side / f64::from(passes)).abs() < 1e-9);
        }
    }

    #[test]
    fn only_a_sector_search_with_a_path_is_flown_again() {
        let mut v = sector();
        assert!(second_search(&v).is_some());
        v.settings.speed = 0.0;
        assert!(second_search(&v).is_none(), "nothing says how far it drifts");
        v = sector();
        v.settings.pattern = SurveyPattern::Square;
        assert!(second_search(&v).is_none());
    }
}
