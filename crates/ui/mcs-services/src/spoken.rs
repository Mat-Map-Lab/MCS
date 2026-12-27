//! Spoken alerts (src/core/spokenAlerts.ts): what changes on each vehicle, read out as Mission
//! Planner's speech does. Nothing is said for what a vehicle already was when first heard (except a
//! low battery), nor while a log plays. Logic functions' "Speak" is apart, in the same voice.

use mcs_ui::{i18n, tr};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_vehicle::hub::{Hub, StatusText};
use mcs_vehicle::readouts::{Quantity, ReadoutValue};
use mcs_vehicle::vehicle::VehicleState;
use serde::{Deserialize, Serialize};

use crate::speech::{self, Source, Voice};
use mcs_platform::settings::Key;
use mcs_ui::units::{self, Units};

pub const ALERTS: Key<Alerts> = Key::new("speech.alerts.v1", Alerts::default);
pub const VOICE: Key<Saved> = Key::new("speech.voice.v1", Saved::default);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Alerts {
    pub enabled: bool,
    pub armed: bool,
    pub mode: bool,
    /// Vehicle messages of this MAV_SEVERITY or worse; -1 none.
    pub messages: i8,
    pub failsafe: bool,
    pub battery: bool,
    /// Low at or below this many percent, or volts; 0: not by it.
    pub battery_percent: f64,
    pub battery_voltage: f64,
    pub waypoint: bool,
    pub link: bool,
    /// The joystick turned off by itself.
    pub joystick: bool,
    /// Altitude above home, and distance from it, said every this many m while armed; 0: off.
    pub alt_step: f64,
    pub dist_step: f64,
}

impl Default for Alerts {
    fn default() -> Self {
        Self {
            enabled: false,
            armed: true,
            mode: true,
            messages: 2,
            failsafe: true,
            battery: true,
            battery_percent: 20.0,
            battery_voltage: 0.0,
            waypoint: false,
            link: true,
            joystick: true,
            alt_step: 0.0,
            dist_step: 0.0,
        }
    }
}

/// The voice, as the app saves it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// "": Windows' default voice.
    pub voice: String,
    /// 0.5 to 2; 1 = normal.
    pub rate: f32,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            voice: String::new(),
            rate: 1.0,
        }
    }
}

/// Speak in the saved voice from now on.
pub fn use_voice() {
    let v = VOICE.get();
    speech::set_voice(Voice {
        name: v.voice,
        rate: v.rate.clamp(0.5, 2.0),
    });
}

/// A low battery is said again this often while armed; the same vehicle message once in this time.
const REPEAT: Duration = Duration::from_secs(60);
/// A callout is said within this part of a step around its mark.
const NEAR: f64 = 0.2;
const CRITICAL: u8 = 5;
const EMERGENCY: u8 = 6;

/// What the alerts look at of a vehicle.
#[derive(Debug, Clone, Default)]
struct Now {
    armed: bool,
    mode: String,
    connected: bool,
    /// MAV_STATE.
    status: u8,
    fence: bool,
    percent: f64,
    volts: f64,
    wp: Option<u16>,
    alt: f64,
    from_home: Option<f64>,
}

impl Now {
    fn of(v: &VehicleState) -> Self {
        let from_home = match v.readouts.get("distHome") {
            Some(ReadoutValue::Number(d)) if v.home.is_some() => Some(*d),
            _ => None,
        };
        Self {
            armed: v.armed,
            mode: v.mode_name.clone(),
            connected: v.connected,
            status: v.system_status,
            fence: v.fence_breached == Some(true),
            percent: f64::from(v.battery_remaining),
            volts: f64::from(v.battery_voltage),
            wp: v.last_wp_reached,
            alt: f64::from(v.alt_rel),
            from_home,
        }
    }
}

/// What is remembered of a vehicle.
struct Track {
    last: Now,
    low: bool,
    low_said: Instant,
    alt_mark: Option<u32>,
    dist_mark: Option<u32>,
}

/// The mark (a whole number of steps) this is near.
fn near_mark(value: f64, step: f64) -> Option<u32> {
    if step <= 0.0 || !value.is_finite() || !step.is_finite() {
        return None;
    }
    let mark = (value / step).round();
    (mark >= 1.0 && (value - mark * step).abs() <= step * NEAR).then_some(mark as u32)
}

/// Back to normal only clearly above the line (5 %, 0.2 V): one at the line isn't said over and over.
fn is_low(v: &Now, s: &Alerts, was: bool) -> bool {
    let (percent, volts) = if was { (5.0, 0.2) } else { (0.0, 0.0) };
    let by_percent = s.battery_percent > 0.0 && v.percent >= 0.0 && v.percent <= s.battery_percent + percent;
    let by_volts = s.battery_voltage > 0.0 && v.volts > 0.5 && v.volts <= s.battery_voltage + volts;
    s.battery && (by_percent || by_volts)
}

fn battery_line(v: &Now, s: &Alerts) -> String {
    if s.battery_percent > 0.0 && v.percent >= 0.0 && v.percent <= s.battery_percent + 5.0 {
        tr!("Battery low, {percent} percent", percent = format!("{:.0}", v.percent))
    } else {
        tr!("Battery low, {volts} volts", volts = format!("{:.1}", v.volts))
    }
}

/// "400 feet": a mark, rounded as its step is.
fn spoken_length(q: Quantity, si: f64, step: f64, u: &Units) -> String {
    let decimals = match u.convert(q, step) {
        s if s >= 1.0 => 0,
        s if s >= 0.1 => 1,
        _ => 2,
    };
    let length = units::trimmed(u.convert(q, si), decimals);
    match (u.label(q), length.parse::<u64>()) {
        ("m", Ok(n)) => tr!("{n} meter" | "{n} meters" % n),
        ("ft", Ok(n)) => tr!("{n} foot" | "{n} feet" % n),
        ("mi", Ok(n)) => tr!("{n} mile" | "{n} miles" % n),
        ("nm", Ok(n)) => tr!("{n} nautical mile" | "{n} nautical miles" % n),
        ("m", _) => tr!("spoken: not a whole number" => "{length} meters", length),
        ("ft", _) => tr!("spoken: not a whole number" => "{length} feet", length),
        ("mi", _) => tr!("spoken: not a whole number" => "{length} miles", length),
        ("nm", _) => tr!("spoken: not a whole number" => "{length} nautical miles", length),
        (unit, _) => format!("{length} {unit}"),
    }
}

/// What to say of a vehicle since it was last looked at; `track` None: first heard.
fn changes(track: &mut Option<Track>, v: Now, s: &Alerts, now: Instant, u: &Units) -> Vec<String> {
    let Some(t) = track else {
        let low = is_low(&v, s, false);
        let say = if low { vec![battery_line(&v, s)] } else { Vec::new() };
        *track = Some(Track {
            low,
            low_said: now,
            alt_mark: near_mark(v.alt, s.alt_step).filter(|_| v.armed),
            dist_mark: near_mark(v.from_home.unwrap_or(f64::NAN), s.dist_step).filter(|_| v.armed),
            last: v,
        });
        return say;
    };
    let mut say = Vec::new();
    if s.link && t.last.connected != v.connected {
        say.push(if v.connected { tr!("Link regained") } else { tr!("Link lost") }.to_string());
    }
    if !v.connected {
        // What it was before the loss is compared with when it is back.
        t.last.connected = false;
        return say;
    }
    if s.armed && t.last.armed != v.armed {
        say.push(
            if v.armed {
                tr!("spoken alert" => "Armed")
            } else {
                tr!("spoken alert" => "Disarmed")
            }
            .into(),
        );
    }
    if s.mode && t.last.mode != v.mode && !v.mode.is_empty() {
        say.push(tr!("spoken alert: the new flight mode" => "Mode {mode}", mode = v.mode));
    }
    if s.failsafe {
        let bad = |s| s == CRITICAL || s == EMERGENCY;
        if v.status == EMERGENCY && t.last.status != EMERGENCY {
            say.push(tr!("spoken alert" => "Emergency").into());
        } else if bad(v.status) && !bad(t.last.status) {
            say.push(tr!("Failsafe").into());
        }
        if v.fence && !t.last.fence {
            say.push(tr!("Fence breached").into());
        }
    }
    let low = is_low(&v, s, t.low);
    if low && (!t.low || (v.armed && now.duration_since(t.low_said) >= REPEAT)) {
        say.push(battery_line(&v, s));
        t.low_said = now;
    }
    t.low = low;
    if let Some(wp) = v.wp.filter(|wp| s.waypoint && t.last.wp != Some(*wp)) {
        say.push(tr!("spoken alert: waypoint reached" => "Waypoint {wp}", wp));
    }
    let dist = v.from_home.unwrap_or(f64::NAN);
    let callouts = [
        (true, Quantity::Alt, v.alt, s.alt_step, &mut t.alt_mark),
        (false, Quantity::Dist, dist, s.dist_step, &mut t.dist_mark),
    ];
    for (up, q, value, step, said) in callouts {
        if !v.armed {
            *said = None;
        } else if let Some(mark) = near_mark(value, step)
            && said.replace(mark) != Some(mark)
        {
            let length = spoken_length(q, f64::from(mark) * step, step, u);
            say.push(if up {
                tr!("spoken alert: altitude above home callout" => "Altitude {length}", length)
            } else {
                tr!("spoken alert: distance from home callout" => "Distance {length}", length)
            });
        }
    }
    t.last = v;
    say
}

/// Severe enough, or about a failsafe.
fn says_message(severity: u8, text: &str, s: &Alerts) -> bool {
    let t = text.to_lowercase();
    !t.trim().is_empty() && (i16::from(severity) <= i16::from(s.messages) || (s.failsafe && (t.contains("failsafe") || t.contains("fail safe"))))
}

/// Messages of the vehicles not looked at yet, from the link's threads.
static HEARD: Mutex<Vec<StatusText>> = Mutex::new(Vec::new());

/// A vehicle said something. Never waits.
pub fn heard(m: &StatusText) {
    let mut all = HEARD.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() < 100 {
        all.push(m.clone());
    }
}

/// The joystick turned off by itself.
pub fn joystick(text: &str, english: &str) {
    let s = ALERTS.get();
    if s.enabled && s.joystick {
        speech::say_translated(text, english, Source::Alert);
    }
}

/// Watch on a thread of its own: a minimized window draws no frames. Ends with the hub.
pub fn start(hub: &Arc<Hub>) {
    use_voice();
    let hub = Arc::downgrade(hub);
    let spawned = std::thread::Builder::new().name("spoken-alerts".into()).spawn(move || {
        let mut tracks: HashMap<u8, Option<Track>> = HashMap::new();
        let mut said: HashMap<(u8, String), Instant> = HashMap::new();
        let mut was_quiet = true;
        while let Some(h) = hub.upgrade() {
            i18n::remember_english();
            let s = ALERTS.get();
            let quiet = !s.enabled || h.link_status().playback;
            if quiet && !was_quiet {
                speech::stop(Source::Alert);
            }
            was_quiet = quiet;
            let snapshot = h.snapshot();
            drop(h);
            let now = Instant::now();
            let many = snapshot.vehicles.len() > 1;
            let say = |sysid: u8, line: &str| {
                if !quiet {
                    let line = if many { tr!("Vehicle {sysid}, {line}", sysid, line) } else { line.into() };
                    speech::say_translated(&line, &i18n::english(&line), Source::Alert);
                }
            };
            tracks.retain(|id, _| snapshot.vehicles.iter().any(|v| v.sysid == *id));
            let u = units::saved();
            for v in &snapshot.vehicles {
                let lines = changes(tracks.entry(v.sysid).or_default(), Now::of(v), &s, now, &u);
                lines.iter().for_each(|l| say(v.sysid, l));
            }
            let new = std::mem::take(&mut *HEARD.lock().unwrap_or_else(|e| e.into_inner()));
            said.retain(|_, at| now.duration_since(*at) < REPEAT);
            for m in new {
                if !quiet && says_message(m.severity, &m.text, &s) && !said.contains_key(&(m.sysid, m.text.clone())) {
                    say(m.sysid, &m.text);
                    said.insert((m.sysid, m.text), now);
                }
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    if let Err(e) = spawned {
        log::error!("no spoken alerts: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vehicle() -> Now {
        Now {
            mode: "Auto".into(),
            connected: true,
            status: 4,
            percent: 80.0,
            volts: 12.0,
            ..Default::default()
        }
    }

    /// What is said at each of these states, `step` seconds apart.
    fn run(s: &Alerts, u: &Units, step: u64, states: Vec<Now>) -> Vec<String> {
        let (mut track, start) = (None, Instant::now());
        let at = |i: usize| start + Duration::from_secs(step * i as u64);
        states
            .into_iter()
            .enumerate()
            .map(|(i, v)| changes(&mut track, v, s, at(i), u).join("; "))
            .collect()
    }

    macro_rules! states {
        ($({$($f:ident: $v:expr),*}),*) => { vec![$(Now { $($f: $v,)* ..vehicle() }),*] };
    }

    #[test]
    fn says_what_changes() {
        let s = Alerts {
            waypoint: true,
            ..Default::default()
        };
        let first = states![{armed: true, mode: "RTL".into(), status: 5, fence: true}];
        assert_eq!(run(&s, &units::METRIC, 1, first), [""], "not what it was when first heard");
        let v = states![{}, {armed: true}, {armed: true, mode: "Loiter".into(), wp: Some(3)}, {mode: "Loiter".into(), wp: Some(3)}];
        assert_eq!(run(&s, &units::METRIC, 1, v), ["", "Armed", "Mode Loiter; Waypoint 3", "Disarmed"]);
        let v = states![{}, {status: 5}, {status: 5}, {status: 6}, {fence: true}];
        assert_eq!(run(&s, &units::METRIC, 1, v), ["", "Failsafe", "", "Emergency", "Fence breached"]);
        let v = states![{armed: true}, {connected: false}, {armed: true}];
        assert_eq!(run(&s, &units::METRIC, 1, v), ["", "Link lost", "Link regained"]);
    }

    #[test]
    fn a_low_battery_is_not_said_over_and_over() {
        let mut s = Alerts::default();
        let v = states![{percent: 30.0}, {percent: 20.0}, {percent: 21.0}, {percent: 20.0}, {percent: 19.0, armed: true}, {percent: 26.0}, {percent: 18.0}];
        let said = [
            "",
            "Battery low, 20 percent",
            "",
            "",
            "Armed; Battery low, 19 percent",
            "Disarmed",
            "Battery low, 18 percent",
        ];
        assert_eq!(run(&s, &units::METRIC, 30, v), said);
        (s.battery_percent, s.battery_voltage) = (0.0, 10.5);
        let v = states![{volts: 11.1, percent: -1.0}, {volts: 10.4, percent: -1.0}];
        assert_eq!(run(&s, &units::METRIC, 1, v), ["", "Battery low, 10.4 volts"]);
    }

    #[test]
    fn callouts_once_per_mark_in_the_chosen_unit() {
        let ft = |n: f64| n * 0.3048;
        let mut s = Alerts {
            armed: false,
            alt_step: ft(100.0),
            ..Default::default()
        };
        let u = units::METRIC.with(Quantity::Alt, "ft");
        let v = [0.0, 98.0, 105.0, 150.0, 199.0, 101.0].map(|h| Now {
            armed: true,
            alt: ft(h),
            ..vehicle()
        });
        assert_eq!(
            run(&s, &u, 1, v.into()),
            ["", "Altitude 100 feet", "", "", "Altitude 200 feet", "Altitude 100 feet"]
        );
        assert_eq!(run(&s, &u, 1, states![{}, {alt: ft(100.0)}]), ["", ""], "not while disarmed");
        (s.alt_step, s.dist_step) = (0.0, 500.0);
        let v = [10.0, 490.0, 1010.0].map(|d| Now {
            armed: true,
            from_home: Some(d),
            ..vehicle()
        });
        assert_eq!(run(&s, &u, 1, v.into()), ["", "Distance 500 meters", "Distance 1000 meters"]);
    }

    #[test]
    fn messages_by_severity_or_failsafe() {
        let mut s = Alerts::default();
        assert!(says_message(2, "PreArm: Throttle", &s) && !says_message(4, "Low airspeed", &s));
        assert!(says_message(4, "Radio Failsafe - Continuing Auto", &s));
        (s.failsafe, s.messages) = (false, -1);
        assert!(!says_message(4, "Radio Failsafe", &s) && !says_message(0, "Crash", &s));
        // What an older setting lacks is the default.
        assert_eq!(serde_json::from_str::<Alerts>(r#"{"enabled":true}"#).unwrap().battery_percent, 20.0);
    }
}
