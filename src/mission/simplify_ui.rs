//! Simplify: fewer corners for an overlay's shape or a survey's area or line, chosen with a slider. The
//! change is made as the slider moves, so the maps show what comes of it; it is one step to undo, and
//! Cancel leaves none.

use std::sync::Arc;

use eframe::egui::{self, Slider, Ui};
use mcs_mission::kml::Shape;
use mcs_mission::missionfile::Survey;
use mcs_ui::tr;

use super::survey::survey_handles;
use super::survey_rows;
use crate::plan::drawn::{corners, simplified};
use crate::plan::{Plan, ShapeKey};
use crate::units::{self, Quantity};

/// How far a line may be off, m (our choice): from less than a GPS receiver is, to a coast's outline.
const LEAST: f64 = 0.1;
const MOST: f64 = 1000.0;
/// What a GPS receiver is off by anyway.
const FIRST: f64 = 2.0;

/// What is simplified.
#[derive(Clone, Copy, PartialEq, Debug, Hash)]
pub enum Target {
    Shape(ShapeKey),
    Survey(u32),
}

#[derive(Clone, PartialEq)]
enum Of {
    Shape(Shape),
    Survey(Box<Survey>),
}

impl Of {
    fn get(plan: &Plan, t: Target) -> Option<Self> {
        match t {
            Target::Shape(k) => plan.shape_of(k).cloned().map(Self::Shape),
            Target::Survey(id) => plan.survey_of(id).cloned().map(|v| Self::Survey(Box::new(v))),
        }
    }

    fn corners(&self) -> usize {
        match self {
            Self::Shape(s) => corners(s),
            Self::Survey(v) => survey_handles(v).len(),
        }
    }

    fn within(&self, m: f64) -> Self {
        match self {
            Self::Shape(s) => Self::Shape(simplified(s, m)),
            Self::Survey(v) => Self::Survey(Box::new(survey_rows::simplified(v, m))),
        }
    }

    /// The same corners, whatever else was made from them.
    fn same(&self, plan: &Plan, t: Target) -> bool {
        match (self, t) {
            (Self::Shape(s), Target::Shape(k)) => plan.shape_of(k) == Some(s),
            (Self::Survey(v), Target::Survey(id)) => plan.survey_of(id).is_some_and(|now| survey_handles(now) == survey_handles(v)),
            _ => false,
        }
    }

    fn put(&self, plan: &mut Plan, t: Target, live: u64) {
        match (self.clone(), t) {
            (Self::Shape(s), Target::Shape(k)) => _ = plan.edit_shape(k, Some(live), |x| *x = s),
            // Only the corners: its settings, a line's width too, may have been changed meanwhile.
            (Self::Survey(v), Target::Survey(id)) => plan.edit_survey(id, Some(live), |x| match v.line {
                Some(l) => _ = survey_rows::set_line(x, |own| own.points = l.points),
                None => x.area = v.area,
            }),
            _ => {}
        }
    }
}

/// Going on: what it was, what it is now, and how far off that may be.
#[derive(Clone)]
struct Open {
    target: Target,
    was: Arc<Of>,
    now: Arc<Of>,
    m: f64,
    live: u64,
}

/// The button, or the slider once it is pressed. `least`: fewest corners it can have.
pub(super) fn ui(ui: &mut Ui, plan: &mut Plan, target: Target, least: usize) {
    let id = ui.scope_id().with(("simplify", target));
    let open: Option<Open> = ui.data(|d| d.get_temp(id));
    // Undone, dragged or drawn on meanwhile: what it was is something else now.
    let open = open.filter(|o| o.target == target && o.now.same(plan, target));
    let Some(mut open) = open else {
        ui.data_mut(|d| d.remove::<Open>(id));
        let n = Of::get(plan, target).map_or(0, |o| o.corners());
        let hint = tr!("Leave out the corners it can do without: you choose how far its lines may move");
        let button = ui.add_enabled(n > least, egui::Button::new(tr!("Simplify…")));
        let button = button.on_hover_text(hint).on_disabled_hover_text(tr!("It has no corners to spare"));
        if button.clicked()
            && let Some(was) = Of::get(plan, target)
        {
            plan.finish_drawing();
            // One step of its own each time.
            let live = id.with(ui.input(|i| i.time.to_bits())).value();
            plan.begin_live(live);
            let now = was.within(FIRST);
            now.put(plan, target, live);
            let open = Open {
                target,
                was: Arc::new(was),
                now: Arc::new(now),
                m: FIRST,
                live,
            };
            ui.data_mut(|d| d.insert_temp(id, open));
            ui.ctx().request_repaint();
        }
        return;
    };
    let units = units::of(ui.ctx());
    let mut close = false;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.weak(tr!("simplify a line: how far it may move" => "Within"));
            let slider = Slider::new(&mut open.m, LEAST..=MOST)
                .logarithmic(true)
                .custom_formatter(move |m, _| units.format(Quantity::Short, m, 1))
                .custom_parser(move |s| units.parse(Quantity::Short, s));
            let r = ui.add(slider).on_hover_text(tr!("No corner left out is farther than this from the new lines"));
            if r.changed() {
                let now = open.was.within(open.m);
                if now != *open.now {
                    now.put(plan, target, open.live);
                    open.now = Arc::new(now);
                }
            }
        });
        ui.horizontal(|ui| {
            let (from, to) = (open.was.corners(), open.now.corners());
            ui.label(if least == 2 {
                tr!("{from} → {to} points", from, to)
            } else {
                tr!("{from} → {to} corners", from, to)
            });
            if ui.button(tr!("Done")).clicked() {
                // Back at what it was: no step for that.
                if open.now == open.was {
                    plan.cancel_live(open.live);
                }
                plan.end_live();
                close = true;
            }
            if ui.button(tr!("Cancel")).clicked() {
                plan.cancel_live(open.live);
                // Something else was a step since: this is one more.
                if !open.was.same(plan, target) {
                    open.was.put(plan, target, open.live);
                }
                plan.end_live();
                close = true;
            }
        });
    });
    ui.data_mut(|d| {
        if close {
            d.remove::<Open>(id);
        } else {
            d.insert_temp(id, open);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::overlay_ui::tests::Hand;
    use super::*;

    #[test]
    fn a_shape_is_simplified_cancelled_and_kept() {
        let mut plan = Plan::default();
        let points: Vec<[f64; 2]> = (0..50).map(|i| [41.0 + f64::from(i) * 0.001, -87.0 + f64::from(i % 2) * 1e-6]).collect();
        let line = Shape::Line {
            name: "Road".into(),
            points,
            alts: Vec::new(),
            altitude_mode: Default::default(),
        };
        let overlay = plan.add_overlay("Roads".into(), "roads.kml".into(), vec![line.clone()]);
        let k = ShapeKey { overlay, shape: 0 };
        let mut h = Hand::new(plan);
        let draw = &mut |u: &mut Ui, p: &mut Plan| ui(u, p, Target::Shape(k), 2);
        h.idle(draw);
        let steps = h.plan.steps().1;
        h.click("Simplify…", draw);
        assert!(h.shows("50 → 2 points"));
        assert_eq!(corners(h.plan.shape_of(k).unwrap()), 2);
        h.click("Cancel", draw);
        assert_eq!((h.plan.shape_of(k), h.plan.steps().1), (Some(&line), steps));
        h.click("Simplify…", draw);
        h.click("Done", draw);
        assert_eq!((corners(h.plan.shape_of(k).unwrap()), h.plan.steps().1), (2, steps + 1));
        h.plan.undo();
        h.idle(draw);
        // Undone while it is open: it closes.
        h.click("Simplify…", draw);
        h.plan.undo();
        h.idle(draw);
        assert!(h.shows("Simplify…") && !h.shows("Cancel"));
        assert_eq!(h.plan.shape_of(k), Some(&line));
    }

    /// What the slider and Cancel put back is the points: a width changed meanwhile stays.
    #[test]
    fn a_survey_line_comes_back_whole() {
        let mut plan = Plan::default();
        let points = [[41.0, -87.0], [41.00001, -86.995], [41.0, -86.99], [41.002, -86.985], [41.0, -86.98]];
        plan.edit_surveys(None, |all| {
            let mut v = survey_rows::new_survey(all, points.to_vec(), 100.0, 3);
            v.line = Some(mcs_mission::missionfile::SurveyLine {
                points: points.to_vec(),
                width: 50.0,
            });
            all.push(v);
        });
        let id = plan.surveys()[0].id;
        let mut h = Hand::new(plan);
        let draw = &mut |u: &mut Ui, p: &mut Plan| ui(u, p, Target::Survey(id), 2);
        let line = |h: &Hand| h.plan.survey_of(id).unwrap().line.clone().unwrap();
        h.idle(draw);
        h.click("Simplify…", draw);
        assert_eq!(line(&h).points.len(), 4);
        h.plan.edit_survey(id, None, |v| _ = survey_rows::set_line(v, |l| l.width = 80.0));
        // The slider again.
        let less = Of::get(&h.plan, Target::Survey(id)).unwrap().within(1000.0);
        less.put(&mut h.plan, Target::Survey(id), 1);
        assert_eq!((line(&h).points.len(), line(&h).width), (2, 80.0));
        Of::Survey(Box::new(Survey {
            line: Some(mcs_mission::missionfile::SurveyLine {
                points: points.to_vec(),
                width: 50.0,
            }),
            ..h.plan.survey_of(id).unwrap().clone()
        }))
        .put(&mut h.plan, Target::Survey(id), 1);
        let v = h.plan.survey_of(id).unwrap();
        assert_eq!((line(&h).points, line(&h).width), (points.to_vec(), 80.0));
        let mut same = v.clone();
        survey_rows::set_line(&mut same, |_| {});
        assert_eq!(v.area, same.area, "its area is as wide as it is");
    }

    #[test]
    fn a_survey_keeps_its_settings() {
        let mut plan = Plan::default();
        let area = vec![[41.0, -87.0], [41.0, -86.995], [41.0, -86.99], [41.01, -86.99]];
        let v = survey_rows::new_survey(plan.surveys(), area, 100.0, 3);
        let id = v.id;
        plan.edit_surveys(None, |all| all.push(v));
        let mut h = Hand::new(plan);
        let draw = &mut |u: &mut Ui, p: &mut Plan| ui(u, p, Target::Survey(id), 3);
        h.idle(draw);
        h.click("Simplify…", draw);
        assert_eq!(h.plan.survey_of(id).unwrap().area.len(), 3);
        h.plan.edit_survey(id, None, |v| v.settings.spacing = 33.0);
        h.idle(draw);
        h.click("Cancel", draw);
        let v = h.plan.survey_of(id).unwrap();
        assert_eq!((v.area.len(), v.settings.spacing), (4, 33.0));
    }
}
