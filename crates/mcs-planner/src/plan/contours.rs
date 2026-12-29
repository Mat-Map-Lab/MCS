//! Contour searches in the plan: their paths come from the terrain, which is read off the UI thread
//! (`home_ground`), and go into the undo step that needed them.

use mcs_mission::missionfile::{SurveyContour, SurveyPattern};

use super::*;
use crate::survey::contour::{ContourOf, contour_of, is_worked_out};

/// Which survey, and what its path is worked out from.
pub type ContourAsked = (u32, ContourOf);

/// What belongs to one kind of survey only goes when the kind does.
pub(super) fn tidy(v: &mut Survey) {
    if v.settings.pattern == SurveyPattern::Contour {
        // Its altitude is above the ground, whatever else is chosen: above home a circuit could be
        // inside the mountain.
        v.settings.frame = TERRAIN;
    } else {
        v.contour = None;
    }
    // Lines along a road stay on it.
    v.settings.lines_drift &= v.line.is_none();
}

/// Where contour searches that wait for their path go. `before`: the plan before this edit; `now`:
/// after it, their rows not made yet.
pub(super) fn keep_places(places: &mut Vec<(u32, Option<Uid>)>, before: &State, now: &State, selected: Option<Uid>) {
    let waits = |id: u32| {
        let v = now.surveys.iter().find(|v| v.id == id);
        v.is_some_and(|v| contour_of(v).is_some()) && now.rows.iter().all(|r| r.survey != Some(id))
    };
    // One that wasn't there before is new, though its id may not be.
    places.retain(|(id, _)| before.surveys.iter().any(|v| v.id == *id) && waits(*id));
    for v in now.surveys.iter().filter(|v| waits(v.id)) {
        if places.iter().all(|(id, _)| *id != v.id) {
            places.push((v.id, selected));
        }
    }
}

impl Plan {
    /// Contour searches whose path isn't for what they say now.
    pub fn contours_asked(&self) -> Vec<ContourAsked> {
        let asked = |v: &Survey| {
            let of = contour_of(v)?;
            let done = v.contour.as_ref().is_some_and(|c| is_worked_out(c, &of));
            let failed = self.no_contours.iter().any(|(no, _)| *no == of);
            (!done && !failed).then_some((v.id, of))
        };
        self.surveys().iter().filter_map(asked).collect()
    }

    /// Worked out, or why not.
    pub fn set_contour(&mut self, (id, of): &ContourAsked, got: Result<SurveyContour, &'static str>) {
        let same = |v: &&mut Survey| v.id == *id && contour_of(v).as_ref() == Some(of);
        // Changed meanwhile: it is asked for again.
        let Some(v) = self.mission.state.surveys.iter_mut().find(same) else { return };
        match got {
            Ok(c) => {
                v.contour = Some(c);
                self.make_again();
                self.mission.changed();
                self.changed_file();
                self.revision += 1;
            }
            Err(why) => self.no_contours.push((of.clone(), why)),
        }
    }

    /// Why a contour search has no path, or one for something else than it says now.
    pub fn contour_problem(&self, v: &Survey) -> Option<&'static str> {
        let of = contour_of(v)?;
        self.no_contours.iter().find(|(no, _)| *no == of).map(|(_, why)| *why)
    }

    /// Whether its path is being worked out.
    pub fn contour_waits(&self, v: &Survey) -> bool {
        self.contours_asked().iter().any(|(id, _)| *id == v.id)
    }

    /// The terrain may be there now.
    pub fn retry_contours(&mut self) {
        self.no_contours.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::survey::contour::work_out;
    use crate::survey_rows::new_circle_survey;

    fn hill(p: [f64; 2]) -> Option<f64> {
        Some(900.0 - mcs_geo::distance_m((46.0, 8.0), (p[0], p[1])) / 2.0)
    }

    fn plan() -> (Plan, u32) {
        let mut p = Plan::default();
        let mut v = new_circle_survey(&[], [46.0, 8.0], 60.0, 3);
        v.settings.pattern = SurveyPattern::Contour;
        let id = v.id;
        p.edit_surveys(None, |all| all.push(v));
        (p, id)
    }

    fn work(p: &mut Plan) {
        for asked in p.contours_asked() {
            let got = work_out(&asked.1, hill);
            p.set_contour(&asked, got);
        }
    }

    #[test]
    fn its_rows_come_with_the_terrain_in_the_same_undo_step() {
        let (mut p, id) = plan();
        assert!(p.rows().is_empty() && p.contour_waits(p.survey_of(id).unwrap()));
        work(&mut p);
        assert!(p.contours_asked().is_empty());
        let rows = p.rows();
        assert!(rows.len() > 8 && rows.iter().all(|r| r.item.frame == ABSOLUTE && r.item.z < 960.0 && r.item.z > 800.0));
        assert_eq!(p.surveys()[0].settings.frame, TERRAIN);
        p.undo();
        assert!(p.surveys().is_empty() && !p.can_undo());
        p.redo();
        assert!(!p.rows().is_empty() && p.contours_asked().is_empty());
    }

    #[test]
    fn it_goes_where_it_was_put_whatever_is_selected_meanwhile() {
        for after in [Some(0), None] {
            let mut p = Plan::default();
            let rows = [41.0, 41.1, 41.2].map(|lat| p.add_waypoint(lat, 8.0, true));
            match after {
                Some(k) => p.select_only(MissionKind::Mission, rows[k]),
                None => p.unselect(MissionKind::Mission),
            }
            let mut v = new_circle_survey(&[], [46.0, 8.0], 60.0, 3);
            v.settings.pattern = SurveyPattern::Contour;
            p.edit_surveys(None, |all| all.push(v));
            p.select_only(MissionKind::Mission, rows[1]);
            // An edit of something else, meanwhile.
            p.set_home(41.0, 8.0, Some(0.0), None);
            work(&mut p);
            let at = p.rows().iter().position(|r| r.survey.is_some()).unwrap();
            assert_eq!(at, after.map_or(3, |k| k + 1), "{after:?}");
        }
    }

    /// The old path at a lower altitude could go through the ground.
    #[test]
    fn a_new_altitude_is_flown_once_it_is_worked_out() {
        let (mut p, id) = plan();
        work(&mut p);
        let heights = |p: &Plan| p.rows().iter().map(|r| r.item.z).collect::<Vec<_>>();
        let was = heights(&p);
        p.edit_survey(id, None, |v| v.settings.alt = 5.0);
        assert_eq!(heights(&p), was);
        let asked = p.contours_asked().remove(0);
        p.set_contour(&asked, Err("no terrain"));
        assert_eq!(heights(&p), was);
        p.retry_contours();
        work(&mut p);
        assert!((heights(&p)[0] - (was[0] - 55.0)).abs() < 1e-6);
    }

    #[test]
    fn a_change_is_worked_out_again_and_the_old_path_stays_until_then() {
        let (mut p, id) = plan();
        work(&mut p);
        let (rows, asked) = (p.rows().len(), p.contours_asked());
        p.edit_survey(id, None, |v| v.settings.spacing *= 2.0);
        assert!(p.rows().len() == rows && p.contours_asked() != asked);
        // An answer to an older question changes nothing.
        let (now, mut old) = (p.contours_asked().remove(0), p.contours_asked().remove(0));
        old.1.spacing = 1.0;
        p.set_contour(&old, Err("old"));
        assert_eq!(p.contours_asked(), std::slice::from_ref(&now));
        p.set_contour(&now, Err("no terrain"));
        assert_eq!(p.contour_problem(p.survey_of(id).unwrap()), Some("no terrain"));
        assert!(p.contours_asked().is_empty() && p.rows().len() == rows);
        p.retry_contours();
        work(&mut p);
        assert!(p.rows().len() < rows);
        p.edit_survey(id, None, |v| v.settings.pattern = SurveyPattern::Spiral);
        assert!(p.surveys()[0].contour.is_none());
    }
}
