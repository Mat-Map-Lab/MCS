//! Measuring a search's drift: where a thing was seen, where it was seen again, and the time between.
//! Search crews do it with a marker in the water (docs/search-patterns.md). Worked with while the
//! survey's settings are open: not in the file, and no undo step until the drift is set from it.

use mcs_geo::{bearing_deg, distance_m};

use super::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sightings {
    /// The survey it is for.
    pub survey: u32,
    pub places: [Option<LatLon>; 2],
    /// Between them, s.
    pub seconds: Option<f64>,
}

impl Sightings {
    /// How fast it drifted (m/s), and toward where (degrees true). None: something is missing, or it
    /// didn't move.
    pub fn drift(&self) -> Option<(f64, f64)> {
        let ([Some(a), Some(b)], Some(t)) = (self.places, self.seconds) else {
            return None;
        };
        let m = distance_m(a, b);
        (t > 0.0 && m > 0.0).then(|| (m / t, bearing_deg(a, b)))
    }
}

impl Plan {
    /// Those for this survey.
    pub fn sightings(&self, survey: u32) -> Option<&Sightings> {
        self.sightings.as_ref().filter(|s| s.survey == survey)
    }

    /// Start measuring: the next two clicks on a map are the places.
    pub fn measure_drift(&mut self, survey: u32) {
        self.sightings = Some(Sightings { survey, ..Default::default() });
        self.pick_up_once(Tool::Sighting(survey, 0));
    }

    pub fn stop_measuring(&mut self) {
        self.sightings = None;
        if matches!(self.tool(), Some(Tool::Sighting(..))) {
            self.put_down();
        }
    }

    /// The first place (0) or the second, clicked or typed.
    pub fn set_sighting(&mut self, survey: u32, which: usize, at: LatLon) {
        if let Some(p) = self.sightings.as_mut().filter(|s| s.survey == survey).and_then(|s| s.places.get_mut(which)) {
            *p = Some(at);
        }
    }

    /// A click on the map with the tool for it: the first one goes on to the second.
    pub fn sighting_click(&mut self, survey: u32, which: usize, at: LatLon) {
        self.set_sighting(survey, which, at);
        self.used_tool();
        if which == 0 && self.sightings(survey).is_some_and(|s| s.places[1].is_none()) {
            self.pick_up_once(Tool::Sighting(survey, 1));
        }
    }

    pub fn set_time_between(&mut self, survey: u32, seconds: Option<f64>) {
        if let Some(s) = self.sightings.as_mut().filter(|s| s.survey == survey) {
            s.seconds = seconds;
        }
    }

    /// The survey drifts as measured, in one undo step. Along a line the line gives the direction.
    pub fn use_sightings(&mut self, survey: u32) {
        let Some((speed, toward)) = self.sightings(survey).and_then(Sightings::drift) else {
            return;
        };
        self.edit_survey(survey, None, |v| {
            v.settings.drift_speed = speed;
            if v.line.is_none() {
                v.settings.drift_dir = toward;
            }
        });
        self.seen_again = self.sightings(survey).and_then(|s| s.places[1]).map(|at| (survey, at));
        self.stop_measuring();
    }
}

#[cfg(test)]
mod tests {
    use mcs_geo::destination;

    use super::*;
    use crate::survey::first_leg;
    use crate::survey_rows::new_circle_survey;

    #[test]
    fn two_places_and_the_time_are_a_drift() {
        let mut p = Plan::default();
        let mut v = new_circle_survey(&[], [41.86, -87.6], 100.0, 3);
        v.settings.speed = 10.0;
        let id = v.id;
        p.edit_surveys(None, |all| all.push(v));
        let before = p.revision;
        p.measure_drift(id);
        let a = (41.85, -87.61);
        assert_eq!(p.tool(), Some(Tool::Sighting(id, 0)));
        p.sighting_click(id, 0, a);
        assert_eq!(p.tool(), Some(Tool::Sighting(id, 1)));
        p.sighting_click(id, 1, destination(a, 75.0, 180.0));
        assert_eq!(p.tool(), None);
        assert!(p.sightings(id).unwrap().drift().is_none(), "no time yet");
        p.use_sightings(id);
        assert_eq!(p.revision, before, "nothing of the plan has changed");
        p.set_time_between(id, Some(600.0));
        p.use_sightings(id);
        let s = &p.surveys()[0].settings;
        assert!((s.drift_speed - 0.3).abs() < 1e-3 && (s.drift_dir - 75.0).abs() < 0.1, "{s:?}");
        assert!((first_leg(&p.surveys()[0]) - 75.0).abs() < 0.1);
        assert!(p.sightings(id).is_none());
        p.undo();
        assert_eq!(p.surveys()[0].settings.drift_speed, 0.0);
    }

    #[test]
    fn it_ends_with_its_survey() {
        let mut p = Plan::default();
        let v = new_circle_survey(&[], [41.86, -87.6], 100.0, 3);
        let id = v.id;
        p.edit_surveys(None, |all| all.push(v));
        p.measure_drift(id);
        p.remove_survey(id);
        assert!(p.sightings(id).is_none() && p.tool().is_none());
    }

    /// The next survey can have the id of one that is gone, also in another file.
    #[test]
    fn another_survey_doesnt_get_its_places() {
        let search = || new_circle_survey(&[], [41.86, -87.6], 100.0, 3);
        for opened in [false, true] {
            let mut p = Plan::default();
            let id = search().id;
            p.edit_surveys(None, |all| all.push(search()));
            p.edit_survey(id, None, |v| v.settings.speed = 10.0);
            p.measure_drift(id);
            p.sighting_click(id, 0, (41.85, -87.61));
            p.sighting_click(id, 1, (41.85, -87.6));
            p.set_time_between(id, Some(600.0));
            p.use_sightings(id);
            p.from_last_seen(id);
            assert!(p.last_seen(id).unwrap().place.is_some());
            if opened {
                let file = p.file();
                p.open(file, None);
                assert!(p.last_seen(id).is_none());
            } else {
                p.remove_survey(id);
                p.edit_surveys(None, |all| all.push(search()));
            }
            assert!(p.survey_of(id).is_some());
            p.from_last_seen(id);
            assert_eq!(p.last_seen(id).unwrap().place, None, "opened: {opened}");
        }
    }
}
