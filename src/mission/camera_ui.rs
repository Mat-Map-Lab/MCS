//! Working out a survey's altitude, spacing and photo distance from the camera, the ground resolution
//! and the overlap, in the survey's settings (`survey_ui`). The camera and the overlap are the user's,
//! kept with the app's settings; the survey has only what comes of them, once the button is pressed.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};

use crate::settings::Key;
use eframe::egui::{self, RichText, Ui, vec2};
use mcs_mission::missionfile::{Survey, SurveyPattern};

use super::photos::{self, Camera, NoPhotos, Overlap, Photos};
use super::survey_ui::choice;
use crate::plan::{ABSOLUTE, AreaGround, Plan, RELATIVE, TERRAIN};
use crate::theme;
use crate::units::{self, Input, Quantity, Units};

const CAMERA: Key<Camera> = Key::new("plan.camera", Camera::default);
const OVERLAP: Key<Overlap> = Key::new("plan.photoOverlap", Overlap::default);

const MOUNTED: [(bool, Msg); 2] = [
    (true, msg!("camera: the image's width across the flight direction" => "Landscape")),
    (false, msg!("camera: the image's width along the flight direction" => "Portrait")),
];

/// The patterns with lines or rings side by side, `spacing` apart.
fn overlaps(p: SurveyPattern) -> bool {
    use SurveyPattern::{Concentric, Crosshatch, Lines, Spiral};
    matches!(p, Lines | Crosshatch | Concentric | Spiral)
}

/// The survey whose photos are being worked out, and the resolution typed (m) while its altitude was
/// this: with another, it is what that altitude gives.
#[derive(Clone, Copy, Default)]
struct Working {
    survey: Option<u32>,
    typed: Option<(f64, f64)>,
}

fn at() -> egui::Id {
    egui::Id::unique("survey photos")
}

/// The button that opens the rows, beside "Camera every".
pub(super) fn button(ui: &mut Ui, plan: &mut Plan, v: &Survey) {
    if !overlaps(v.settings.pattern) {
        return;
    }
    let open = ui.data(|d| d.get_temp::<Working>(at())).is_some_and(|w| w.survey == Some(v.id));
    let hint = tr!("For a map made of photos: work out the altitude, the spacing and the photo distance from the camera, the GSD and the overlap");
    if ui.selectable_label(open, tr!("From camera")).on_hover_text(hint).clicked() {
        plan.forget_area_ground();
        let survey = (!open).then_some(v.id);
        ui.data_mut(|d| d.insert_temp(at(), Working { survey, typed: None }));
    }
}

/// A number of the camera's, empty until it is known.
fn number(ui: &mut Ui, name: &str, value: &mut f64, decimals: usize, hint: &str) -> bool {
    let mut v = Some(*value).filter(|v| *v > 0.0);
    let r = Input::plain()
        .decimals(decimals)
        .width(62.0)
        .range(0.0, 1e6)
        .ui_or_empty(ui, ("photos", name), &mut v);
    let changed = r.changed();
    r.on_hover_text(hint);
    if changed {
        *value = v.unwrap_or(0.0);
    }
    changed
}

/// The lowest and highest ground from what the survey's altitudes are measured from; whether that is
/// only assumed. None: it can't be said.
fn ground(plan: &mut Plan, v: &Survey) -> Result<((f64, f64), bool), AreaGround> {
    if v.settings.frame == TERRAIN {
        return Ok(((0.0, 0.0), false));
    }
    let home = plan.home().map(|h| h.z);
    match (plan.area_ground(v.id), v.settings.frame, home) {
        (AreaGround::Waiting, ..) => Err(AreaGround::Waiting),
        (AreaGround::Between(low, high), ABSOLUTE, _) => Ok(((low, high), false)),
        (AreaGround::Between(low, high), RELATIVE, Some(home)) => Ok(((low - home, high - home), false)),
        (_, RELATIVE, _) => Ok(((0.0, 0.0), true)),
        _ => Err(AreaGround::Unknown),
    }
}

pub(super) fn rows(ui: &mut Ui, plan: &mut Plan, v: &Survey, right: f32) {
    let Some(mut w) = ui.data(|d| d.get_temp::<Working>(at())).filter(|w| w.survey == Some(v.id)) else {
        return;
    };
    if !overlaps(v.settings.pattern) {
        return;
    }
    let mut camera = CAMERA.get();
    ui.weak(tr!("Sensor width (mm)"));
    let hint = tr!("Width of the camera's sensor, from its data sheet: the side the image's width is on");
    let mut changed = number(ui, "sensor", &mut camera.sensor_width, 2, hint);
    ui.end_row();

    ui.weak(tr!("Focal length (mm)"));
    let hint = tr!("The lens's own focal length, not its 35 mm equivalent");
    changed |= number(ui, "focal", &mut camera.focal_length, 2, hint);
    ui.end_row();

    ui.weak(tr!("Image (px)"));
    ui.horizontal(|ui| {
        changed |= number(ui, "width", &mut camera.image_width, 0, tr!("Width of a photo in pixels"));
        ui.label("×");
        changed |= number(ui, "height", &mut camera.image_height, 0, tr!("Height of a photo in pixels"));
    });
    ui.end_row();
    if changed {
        CAMERA.set(&camera);
    }

    let mut overlap = OVERLAP.get();
    ui.weak(tr!("how the camera is mounted" => "Mounted"));
    let all = MOUNTED.map(|(wide, name)| (wide, name.tr().to_string()));
    let hint = tr!("Landscape: the image's width lies across the flight direction. Portrait: along it");
    if let Some(wide) = choice(ui, "mounted", overlap.wide_across, &all, right, hint) {
        overlap.wide_across = wide;
        OVERLAP.set(&overlap);
    }
    ui.end_row();

    ui.weak(tr!("Overlap (%)"));
    ui.horizontal(|ui| {
        let percent = |ui: &mut Ui, id: &str, share: &mut f64, hint: &str| {
            let mut v = *share * 100.0;
            let r = Input::plain().decimals(0).width(36.0).range(0.0, 95.0).ui(ui, ("photos", id), &mut v);
            if r.changed() {
                *share = v.clamp(0.0, 95.0) / 100.0;
            }
            r.on_hover_text(hint);
        };
        let was = overlap;
        ui.label(tr!("overlap of each photo with the next" => "front"));
        let hint = tr!("How much of each photo the next one shows too. Pix4D advises at least 75 for most maps, 85 over forest");
        percent(ui, "front", &mut overlap.front, hint);
        ui.label(tr!("overlap of each line with the one beside it" => "side"));
        let hint = tr!("How much of each line's photos the line beside it shows too. Pix4D advises at least 60 for most maps, 85 over forest");
        percent(ui, "side", &mut overlap.side, hint);
        if overlap != was {
            OVERLAP.set(&overlap);
        }
    });
    ui.end_row();

    let ground = ground(plan, v);
    let alt = v.settings.alt;
    let typed = w.typed.filter(|t| t.1 == alt).map(|t| t.0);
    // Of the lowest ground, which is seen the coarsest.
    let now = ground.ok().filter(|_| camera.is_complete()).map(|((low, _), _)| camera.gsd(alt - low));
    let gsd = typed.or(now).filter(|g| *g > 0.0);
    ui.weak(tr!("GSD (cm/px)"));
    let mut cm = gsd.map(|g| g * 100.0);
    let field = Input::plain().decimals(2).width(62.0).range(0.0, 1000.0);
    let r = field.ui_or_empty(ui, ("photos", "gsd"), &mut cm);
    if r.changed() {
        w.typed = cm.map(|cm| (cm / 100.0, alt));
        ui.data_mut(|d| d.insert_temp(at(), w));
    }
    r.on_hover_text(tr!("Ground sample distance: how much ground one pixel covers, where the ground is lowest. Less is sharper, and flown lower. Until you type one: what the survey's altitude gives"));
    ui.end_row();

    ui.label("");
    ui.vertical(|ui| {
        ui.set_max_width((right - ui.cursor().left()).max(80.0));
        let made = match &ground {
            Err(AreaGround::Waiting) if camera.is_complete() => Err(tr!("Reading the terrain data…").to_string()),
            Err(AreaGround::Unknown) if camera.is_complete() => {
                Err(tr!("No terrain data here: measure the altitude from home or from the ground instead").into())
            }
            _ => {
                let level = ground.map_or((0.0, 0.0), |g| g.0);
                photos::photos(&camera, &overlap, gsd.unwrap_or(0.0), level).map_err(|e| why(e).into())
            }
        };
        let hint = tr!("Set the survey's altitude, spacing and photo distance to these");
        let set = ui.add_enabled(made.is_ok(), egui::Button::new(tr!("Set altitude, spacing, camera")));
        if set.on_hover_text(hint).clicked()
            && let Ok(p) = &made
        {
            plan.edit_survey(v.id, None, |s| {
                (s.settings.alt, s.settings.spacing, s.settings.cam_dist) = (p.alt, p.spacing, p.every);
            });
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        match &made {
            Ok(p) => {
                for text in said(p, &units::of(ui.ctx())) {
                    ui.add(egui::Label::new(text).wrap());
                }
                if ground.is_ok_and(|g| g.1) {
                    let warn = tr!("No terrain data, or no home: taken as flat, at home's height. Higher ground gets less overlap");
                    ui.add(egui::Label::new(RichText::new(warn).color(theme::of(ui.ctx()).warn)).wrap());
                }
            }
            Err(e) => {
                ui.add(egui::Label::new(RichText::new(e).weak()).wrap());
            }
        }
        ui.allocate_space(vec2(0.0, 2.0));
    });
    ui.end_row();
}

fn why(e: NoPhotos) -> &'static str {
    match e {
        NoPhotos::Incomplete => tr!("Needs the camera's numbers and a GSD"),
        NoPhotos::IntoGround => {
            tr!("The highest ground is as high as the flight: use a larger GSD, measure the altitude from the ground (Terrain), or split the area")
        }
        NoPhotos::TooClose => tr!("The lines would be too close together: use a larger GSD or less overlap"),
    }
}

fn said(p: &Photos, units: &Units) -> [String; 2] {
    let far = |m: f64| units.format(Quantity::Short, m, 1);
    let high = |m: f64| units.format(Quantity::Alt, m, 0);
    let flat = (p.above.1 - p.above.0).abs() < 0.5;
    let above = if flat {
        tr!("{height} above the ground", height = high(p.above.0))
    } else {
        tr!(
            "{lowest} to {highest} above the ground, {finest} to {coarsest} cm/px",
            lowest = high(p.above.0),
            highest = high(p.above.1),
            finest = format!("{:.1}", p.gsd.0 * 100.0),
            coarsest = format!("{:.1}", p.gsd.1 * 100.0)
        )
    };
    let set = tr!(
        "Altitude {alt}, spacing {spacing}, a photo every {every}",
        alt = high(p.alt),
        spacing = far(p.spacing),
        every = far(p.every)
    );
    [set, above]
}

#[cfg(test)]
mod tests {
    use super::super::elements_ui::{self, ElementsPanel};
    use super::super::overlay_ui::tests::Hand;
    use super::super::tools::add_survey;
    use super::*;

    /// Pix4D's example camera over hills from 20 m under home to 60 m above it.
    #[test]
    fn the_camera_sets_altitude_spacing_and_photo_distance() {
        CAMERA.set(&Camera {
            sensor_width: 6.17,
            focal_length: 5.0,
            image_width: 4000.0,
            image_height: 3000.0,
        });
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, Some(200.0), None);
        let area = vec![[41.0, -87.0], [41.0, -86.98], [41.02, -86.98], [41.02, -87.0]];
        let id = add_survey(&mut plan, area.clone(), false);
        plan.edit_survey(id, None, |s| s.settings.frame = RELATIVE);
        let before = plan.surveys()[0].settings.clone();
        let mut h = Hand::new(plan);
        let mut panel = ElementsPanel::default();
        let draw = &mut |ui: &mut Ui, p: &mut Plan| elements_ui::tests::draw(&mut panel, ui, p);
        h.idle(draw);
        h.click("From camera", draw);
        h.idle(draw);
        assert!(h.shows("Reading the terrain data"));
        h.plan.set_area_ground(&area, None);
        h.idle(draw);
        assert!(h.shows("No terrain data, or no home"));
        h.plan.set_area_ground(&area, Some((180.0, 260.0)));
        h.idle(draw);
        // 120 m above the lowest ground: 3.70 cm.
        h.retype("3.7", "5", draw);
        h.enter(draw);
        assert!(h.shows("82 m to 162 m above the ground"));
        assert_eq!(h.plan.surveys()[0].settings, before, "nothing changes before the button");
        h.click("Set altitude, spacing, camera", draw);
        let s = h.plan.surveys()[0].settings.clone();
        assert!(
            (s.alt - 142.07).abs() < 0.01 && (s.spacing - 40.5).abs() < 0.1 && (s.cam_dist - 19.0).abs() < 0.1,
            "{s:?}"
        );
        h.idle(draw);
        assert!(h.shows("82 m to 162 m above the ground"), "it says the same of the altitude set");
        h.plan.undo();
        assert_eq!(h.plan.surveys()[0].settings, before, "one undo step");
        // Not where nothing lies side by side.
        h.plan.edit_survey(id, None, |s| s.settings.pattern = SurveyPattern::Sector);
        h.idle(draw);
        assert!(!h.shows("From camera") && !h.shows("Focal length"));
    }
}
