//! Is it ready to fly: the pre-arm checks that fail, the EKF and the vibration (HudPopups.tsx,
//! prearmFixes.ts, clipping.ts, terrainNote.ts). For the HUD's panels and VEHICLE > Preflight.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, RichText, Sense, Ui, vec2};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::terrain::TerrainGap;
use mcs_vehicle::vehicle::VehicleState;

use mcs_pages::messages::Messages;
use mcs_ui::theme::{self, Theme};

/// The autopilot is asked to run its checks this often while they are looked at.
const RECHECK: Duration = Duration::from_secs(5);
/// A failure shows this long after it was last reported: one still failing is reported again well
/// within it.
const REPORTED: Duration = Duration::from_secs(15);
const RECENT: Duration = Duration::from_secs(10);

/// The VEHICLE page where a pre-arm failure (without its "PreArm:") is fixed. The messages and
/// their fixes are from ArduPilot's documentation,
/// <https://ardupilot.org/copter/docs/common-prearm-safety-checks.html>. One whose fix isn't a
/// setting (wait for GPS, turn the transmitter on, reboot, replace hardware) has no page.
pub fn page_fixing(failure: &str) -> Option<&'static str> {
    let f = failure.to_lowercase();
    let starts = |of: &[&str]| of.iter().any(|s| f.starts_with(s));
    // "SERVO3_FUNCTION", "RC7_MIN": the name of a parameter.
    let word = failure.split(|c: char| c.is_whitespace() || c == ':').next().unwrap_or_default();
    let ends = |of: &[&str]| of.iter().any(|s| word.ends_with(s));
    let limits = ["_MIN", "_MAX", "_TRIM"];
    let stick = ["roll", "pitch", "yaw", "throttle"].iter().any(|s| {
        let rest = f.strip_prefix(s).and_then(|r| r.strip_prefix(' '));
        rest.is_some_and(|r| r.starts_with("radio") || r.starts_with("(rc"))
    });
    let accel = f.strip_prefix("3d ").unwrap_or(&f);
    let accel = accel.strip_prefix("accels").or(accel.strip_prefix("accel"));
    let page = if f.contains("requires reboot") || starts(&["accel not healthy", "accels not healthy"]) {
        return None;
    } else if accel.is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_')) {
        "accel"
    } else if starts(&["compass", "check mag field", "ekf compass variance"]) {
        "compass"
    } else if failure.contains("SERVO") && failure.contains("_FUNCTION") || word.starts_with("SERVO") && ends(&limits) {
        "servo"
    } else if stick || starts(&["rc not calibrated", "rc calibrating", "mode channel and rc", "duplicate aux"]) || word.starts_with("RC") && ends(&limits) {
        "radio"
    } else if starts(&["radio failsafe", "gcs failsafe", "throttle below failsafe", "fences enabled"]) || f.contains("fence_") {
        "failsafes"
    } else if starts(&["battery"]) {
        "battery"
    } else if starts(&["dronecan"]) {
        "dronecan"
    } else if starts(&["bad parameter", "motors: mot_", "motors: check ", "invalid multicopter"]) {
        "params"
    } else {
        return None;
    };
    Some(page)
}

/// Messages that differ only in measured values ("heater temp low (33.8 < 40)") are one. Small
/// whole numbers stay: they say which one ("Compass 2", "IMU3").
fn kind(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, tail)) = rest.find(|c: char| c.is_ascii_digit()).and_then(|at| rest.split_at_checked(at)) {
        out.push_str(before);
        rest = tail;
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let Some((number, after)) = rest.split_at_checked(end) else { break };
        if number.len() > 1 {
            out = out.trim_end_matches('-').into();
            out.push('#');
        } else {
            out.push_str(number);
        }
        rest = after;
    }
    out + rest
}

/// "PreArm: …" without its start, each kind once: the first of `texts` (the newest) wins.
fn failures<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = Vec::new();
    let failure = |t: &'a str| {
        let (_, text) = t.split_at_checked(6).filter(|(start, _)| start.eq_ignore_ascii_case("prearm"))?;
        let text = text.trim_start_matches(':').trim_start();
        let kind = kind(text);
        (!seen.contains(&kind)).then(|| {
            seen.push(kind);
            text
        })
    };
    texts.filter_map(failure).collect()
}

/// Why a vehicle may be "waiting for terrain data": its own database, and what MCS sent it.
fn terrain_note(v: &VehicleState) -> Vec<String> {
    let mut out = Vec::new();
    let supply = v.terrain_supply.as_ref();
    let names = |gap: TerrainGap| {
        let areas = supply.map_or(&[][..], |s| &s.areas).iter().filter(|a| a.gap == gap);
        let names: Vec<&str> = areas.map(|a| a.name.as_str()).collect();
        (!names.is_empty()).then(|| names.join(", "))
    };
    if let Some(a) = names(TerrainGap::Offline) {
        out.push(tr!("MCS can't send terrain for {areaNames}: it isn't in the terrain folder, and MCS can't download it (MCS is offline, ArduPilot terrain is off in SETTINGS > Online services, or there is no internet).", areaNames = a));
    }
    if let Some(a) = names(TerrainGap::Downloading) {
        out.push(tr!(
            "Downloading terrain for {areaNames}; MCS sends it to the vehicle when it arrives.",
            areaNames = a
        ));
    }
    if let Some(a) = names(TerrainGap::NoData) {
        out.push(tr!("The terrain data has no height in {areaNames}.", areaNames = a));
    }
    let Some(report) = &v.terrain else { return out };
    let (n, loaded) = (report.pending, report.loaded);
    out.push(match supply.filter(|s| s.requested) {
        Some(s) => tr!(
            "The vehicle lacks {n} terrain block and holds {loaded}; MCS has sent {sent}."
                | "The vehicle lacks {n} terrain blocks and holds {loaded}; MCS has sent {sent}." % n,
            loaded,
            sent = s.blocks_sent
        ),
        None => tr!(
            "The vehicle lacks {n} terrain block and holds {loaded}." | "The vehicle lacks {n} terrain blocks and holds {loaded}." % n,
            loaded
        ),
    });
    // The check also wants the ground's height under the vehicle and under home.
    if n == 0 && (!v.has_position || v.home.is_none()) {
        out.push(tr!("It has all the blocks it asked for. The autopilot also needs its own position and home (a GPS fix) before this check passes.").into());
    } else if n == 0 && report.terrain_height.is_none() {
        out.push(tr!("It has no terrain under its position yet: it will ask for it.").into());
    }
    out
}

fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(11.0).color(theme::of(ui.ctx()).text_muted));
}

/// The app's colors for good and bad, darker on a light theme.
fn on(t: &Theme, rgb: [u8; 3]) -> Color32 {
    let c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    if t.light { c.lerp_to_gamma(Color32::BLACK, 0.45) } else { c }
}

/// What stops the vehicle arming.
#[derive(Default)]
pub struct Prearm {
    /// The vehicle last asked, and when.
    asked: Option<(u8, Instant)>,
}

impl Prearm {
    /// `pages`: the ids of VEHICLE's pages. The one to open, when a "Fix" was clicked.
    pub fn ui(&mut self, ui: &mut Ui, v: Option<&VehicleState>, messages: &Messages, hub: &Arc<Hub>, pages: &[&str]) -> Option<&'static str> {
        let t = theme::of(ui.ctx());
        let mut open = None;
        let Some(v) = v else {
            ui.weak(tr!("No vehicle connected."));
            return None;
        };
        if !v.connected {
            ui.weak(tr!("No data from the vehicle: whether it is ready to arm isn't known."));
            return None;
        }
        if v.armed {
            ui.weak(tr!("The vehicle is armed."));
            return None;
        }
        ui.horizontal_wrapped(|ui| {
            let b = ui.button(tr!("Re-check")).on_hover_text(tr!("Ask the autopilot to run its checks now"));
            let due = self.asked.is_none_or(|(id, at)| id != v.sysid || at.elapsed() >= RECHECK);
            if b.clicked() || due {
                self.asked = Some((v.sysid, Instant::now()));
                let (hub, id) = (hub.clone(), v.sysid);
                let ask = move || hub.run_prearm_checks(id).unwrap_or_else(|e| log::debug!("pre-arm checks: {e}"));
                // A link that writes slowly doesn't hold up the window.
                if let Err(e) = mcs_platform::spawn("prearm", ask) {
                    log::error!("prearm thread could not start: {e}");
                }
            }
            small(ui, tr!("Re-checks every {recheckSeconds} s while open", recheckSeconds = RECHECK.as_secs()));
        });
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        ui.add_space(4.0);
        let since = Instant::now().checked_sub(REPORTED).unwrap_or_else(Instant::now);
        let failing = failures(messages.since(Some(v.sysid), since).map(|m| m.text.as_str()));
        for f in &failing {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("•  {f}")).color(on(&t, [0xff, 0x8a, 0x80])));
                let page = page_fixing(f).filter(|p| pages.contains(p));
                if page.is_some()
                    && ui
                        .small_button(tr!("button: open the page that fixes a pre-arm failure" => "Fix ›"))
                        .on_hover_text(tr!("Open the VEHICLE page for this"))
                        .clicked()
                {
                    open = page;
                }
            });
        }
        if !failing.is_empty() {
            if failing.iter().any(|f| f.to_lowercase().contains("terrain")) {
                terrain_note(v).into_iter().for_each(|line| small(ui, line));
            }
            return open;
        }
        match (v.prearm_ok, v.prearm_enabled) {
            (None, _) => ui.weak(tr!("Waiting for the vehicle's pre-arm state…")),
            (_, Some(false)) => ui.weak(tr!("The vehicle isn't running pre-arm checks, so nothing here says it is ready.")),
            (Some(true), _) => ui.colored_label(on(&t, [0x6f, 0xdc, 0x6f]), tr!("All pre-arm checks pass.")),
            _ => ui.weak(tr!("Pre-arm checks are failing. Waiting for the reasons from the vehicle…")),
        };
        open
    }
}

/// `value` of `max`, colored by whether it is past `caution` and `bad`.
fn level(ui: &mut Ui, label: &str, value: f32, [caution, bad, max]: [f32; 3], digits: usize) {
    const LABEL: f32 = 128.0;
    const VALUE: f32 = 52.0;
    let t = theme::of(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter_at(r);
    let font = FontId::proportional(t.font_size);
    p.text(r.left_center(), Align2::LEFT_CENTER, label, font.clone(), t.text);
    p.text(r.right_center(), Align2::RIGHT_CENTER, format!("{value:.digits$}"), font, t.text);
    let mut track = r.shrink2(vec2(0.0, 6.0));
    (track.min.x, track.max.x) = (r.left() + LABEL, (r.right() - VALUE).max(r.left() + LABEL));
    p.rect_filled(track, 5.0, t.bg_input);
    let color = match value {
        v if v < caution => Color32::from_rgb(0x27, 0xa3, 0x3a),
        v if v < bad => Color32::from_rgb(0xd9, 0xa4, 0x00),
        _ => Color32::from_rgb(0xc8, 0x22, 0x1a),
    };
    let x = |v: f32| track.left() + (v / max).clamp(0.0, 1.0) * track.width();
    let mut fill = track;
    fill.max.x = x(value);
    p.rect_filled(fill, 5.0, color);
    for v in [caution, bad] {
        p.vline(x(v), track.y_range(), (1.0, t.text_muted.gamma_multiply(0.7)));
    }
}

/// ArduPilot's EKF_STATUS_FLAGS: what the estimator provides now, by bit.
const PROVIDES: [Msg; 10] = [
    msg!("Attitude"),
    msg!("Horizontal velocity"),
    msg!("Vertical velocity"),
    msg!("Horizontal position (relative)"),
    msg!("Horizontal position (absolute)"),
    msg!("Vertical position (absolute)"),
    msg!("Vertical position (above ground)"),
    msg!("Constant position mode"),
    msg!("Predicted horizontal position (relative)"),
    msg!("Predicted horizontal position (absolute)"),
];
const UNINITIALIZED: u16 = 1024;
const GPS_GLITCHING: u16 = 32768;

pub fn ekf(ui: &mut Ui, v: Option<&VehicleState>) {
    let t = theme::of(ui.ctx());
    let Some((v, e)) = v.and_then(|v| Some((v, v.ekf.as_ref()?))) else {
        ui.weak(tr!("No EKF status received from the vehicle yet."));
        return;
    };
    let ratios = [
        (tr!("Velocity"), e.velocity),
        (tr!("Position (horiz)"), e.pos_horiz),
        (tr!("Position (vert)"), e.pos_vert),
        (tr!("Compass"), e.compass),
        (tr!("Terrain alt"), e.terrain),
    ];
    for (label, value) in ratios {
        level(ui, label, value, [0.5, 0.8, 1.2], 2);
    }
    // PX4's flags mean other things.
    if v.firmware == Firmware::Px4 {
        return;
    }
    ui.add_space(8.0);
    for (bit, text) in [(UNINITIALIZED, tr!("EKF not initialized")), (GPS_GLITCHING, tr!("GPS glitching"))] {
        if e.flags & bit != 0 {
            ui.colored_label(on(&t, [0xff, 0x6b, 0x6b]), text);
        }
    }
    for (i, name) in PROVIDES.iter().enumerate() {
        let (mark, color) = if e.flags >> i & 1 == 1 {
            ("✔", on(&t, [0x9b, 0xe2, 0x9b]))
        } else {
            ("✖", t.text_muted)
        };
        ui.label(RichText::new(format!("{mark} {}", name.tr())).size(12.0).color(color));
    }
}

/// How much each IMU's clipping count rose lately. The vehicle's counts only go up from its start,
/// so an old total looks the same as clipping now.
#[derive(Default)]
struct Clips {
    sysid: Option<u8>,
    /// Each change of the counts, oldest first.
    changes: VecDeque<(Instant, [u32; 3])>,
}

impl Clips {
    fn record(&mut self, sysid: u8, now: Instant, counts: [u32; 3]) {
        let last = self.changes.back().map(|c| c.1);
        // Another vehicle, or it was restarted.
        if self.sysid != Some(sysid) || last.is_some_and(|l| counts.iter().zip(&l).any(|(now, was)| now < was)) {
            self.sysid = Some(sysid);
            self.changes.clear();
        }
        if self.changes.back().map(|c| c.1) != Some(counts) {
            self.changes.push_back((now, counts));
        }
        // The newest from before then has the counts it began with.
        while self.changes.get(1).is_some_and(|c| now.duration_since(c.0) >= RECENT) {
            self.changes.pop_front();
        }
    }
}

#[derive(Default)]
pub struct Vibe {
    clips: Clips,
    since: Option<Instant>,
}

impl Vibe {
    pub fn ui(&mut self, ui: &mut Ui, v: Option<&VehicleState>) {
        let t = theme::of(ui.ctx());
        let Some((v, b)) = v.and_then(|v| Some((v, v.vibration.as_ref()?))) else {
            ui.weak(tr!("No vibration data received from the vehicle yet."));
            return;
        };
        for (axis, value) in [("X", b.x), ("Y", b.y), ("Z", b.z)] {
            level(ui, axis, value, [30.0, 60.0, 90.0], 1);
        }
        let (now, counts) = (Instant::now(), [b.clip0, b.clip1, b.clip2]);
        if self.clips.sysid != Some(v.sysid) {
            self.since = Some(now);
        }
        self.clips.record(v.sysid, now, counts);
        let watched = self.since.map_or(RECENT, |s| now.duration_since(s).min(RECENT));
        let seconds = (watched.as_secs_f32().round() as u32).max(1);
        let from = self.clips.changes.front().map_or(counts, |c| c.1);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.label(tr!("Clipping"));
            for (imu, (n, was)) in (1..).zip(counts.into_iter().zip(from)) {
                let rise = n - was;
                let more = if rise > 0 {
                    tr!("+{rise} in {seconds} s", rise, seconds)
                } else {
                    String::new()
                };
                let mut text = RichText::new(format!("IMU{imu} {n}  {more}").trim_end());
                if n > 0 {
                    text = text.color(on(&t, [0xff, 0x6b, 0x6b]));
                }
                ui.label(text).on_hover_text(tr!(
                    "IMU{imu}: clipped {n} time since the vehicle started, {rise} in the last {seconds} s"
                        | "IMU{imu}: clipped {n} times since the vehicle started, {rise} in the last {seconds} s" % n,
                    imu,
                    rise,
                    seconds
                ));
            }
        });
        // "+N in 10 s" goes once clipping stops, even with no new data.
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        ui.add_space(4.0);
        small(
            ui,
            tr!(
                "Below 30 is good, above 60 is a problem. Clipping counts are since the vehicle started and should stay at 0; +N in {recentSeconds} s means that IMU is clipping now.",
                recentSeconds = RECENT.as_secs()
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_opens_the_page_that_fixes_it() {
        let pages = [
            ("3D Accel calibration needed", Some("accel")),
            ("Accels inconsistent", Some("accel")),
            ("Accels not healthy", None),
            ("Accels calibrated requires reboot", None),
            ("Compass not calibrated", Some("compass")),
            ("Check mag field (xy diff:120>100)", Some("compass")),
            ("SERVO3_FUNCTION on disabled channel", Some("servo")),
            ("Throttle radio min > 1300", Some("radio")),
            ("Roll (RC1) is not neutral", Some("radio")),
            ("RC7_MIN is greater than trim", Some("radio")),
            ("Pitch gyros inconsistent", None),
            ("Throttle below Failsafe", Some("failsafes")),
            ("Battery 1 below minimum arming voltage", Some("battery")),
            ("Motors: MOT_PWM_MIN/MAX", Some("params")),
            ("Need Position Estimate", None),
        ];
        for (text, page) in pages {
            assert_eq!(page_fixing(text), page, "{text}");
        }
    }

    #[test]
    fn a_failure_shows_once_with_its_newest_numbers() {
        let said = [
            "PreArm: heater temp low (34.1 < 40)",
            "Mission: 1 WP",
            "PreArm: heater temp low (33.8 < 40)",
            "PreArm: Compass 2 not healthy",
            "PreArm: Compass 1 not healthy",
            "é",
        ];
        assert_eq!(
            failures(said.into_iter()),
            ["heater temp low (34.1 < 40)", "Compass 2 not healthy", "Compass 1 not healthy"]
        );
    }

    #[test]
    fn only_clipping_of_the_last_seconds_is_recent() {
        let (mut c, start) = (Clips::default(), Instant::now());
        let at = |s| start + Duration::from_secs(s);
        c.record(1, at(0), [5, 0, 0]);
        c.record(1, at(3), [9, 0, 0]);
        assert_eq!(c.changes[0].1, [5, 0, 0]);
        c.record(1, at(14), [9, 0, 0]);
        assert_eq!(c.changes[0].1, [9, 0, 0], "none in the last 10 s");
        c.record(1, at(15), [1, 0, 0]);
        assert_eq!((c.changes.len(), c.changes[0].1), (1, [1, 0, 0]), "it was restarted");
    }
}
