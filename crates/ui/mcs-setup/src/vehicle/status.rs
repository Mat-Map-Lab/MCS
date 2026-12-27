//! What the page list says about each page at a glance, from the parameters
//! (src/vehicle/setupStatus.ts), and what the pages share about them.

use mcs_pages::setup_screen::Level;
use mcs_ui::tr;

/// A parameter's value; None: the vehicle doesn't have it, or it isn't read.
pub type Get<'a> = &'a dyn Fn(&str) -> Option<f64>;
pub type Status = Option<(Level, String)>;

/// Offsets larger than this (milligauss, any axis) suggest metal or wiring near the compass.
pub const LARGE_OFFSET: f64 = 600.0;

/// An accelerometer the parameters describe.
#[derive(Debug, PartialEq)]
pub struct Imu {
    /// 1 to 3.
    pub n: u8,
    /// Offsets and scales are not all at their defaults (0 and 1).
    pub calibrated: bool,
    pub offsets: [f64; 3],
}

pub fn imus(get: Get) -> Vec<Imu> {
    let one = |n: u8| {
        let p = if n == 1 { "INS_ACC".into() } else { format!("INS_ACC{n}") };
        let axes = |what: &str| ["X", "Y", "Z"].map(|a| get(&format!("{p}{what}_{a}")));
        let [Some(x), Some(y), Some(z)] = axes("OFFS") else { return None };
        // 0: no such IMU on this board.
        if get(&format!("{p}_ID")) == Some(0.0) {
            return None;
        }
        let offsets = [x, y, z];
        let scaled = axes("SCAL").into_iter().flatten().any(|v| v != 0.0 && v != 1.0);
        Some(Imu {
            n,
            calibrated: scaled || offsets.iter().any(|v| *v != 0.0),
            offsets,
        })
    };
    (1..=3).filter_map(one).collect()
}

/// A compass, by priority.
pub struct Compass {
    /// Priority slot, 1 to 3 (the calibration's compass number is one less).
    pub n: u8,
    pub dev_id: u32,
    /// The parameter of its priority (ArduPilot 4.1 and later; before: by detection order).
    pub priority: Option<String>,
    /// Found at start; None: not known.
    pub detected: Option<bool>,
    pub used: String,
    pub external: String,
    pub orientation: String,
    pub offsets: [String; 3],
}

/// "COMPASS_USE" for the first, "COMPASS_USE2" for the second.
fn numbered(base: &str, n: u8) -> String {
    if n == 1 { base.into() } else { format!("{base}{n}") }
}

/// The compasses the vehicle found at start.
pub fn compass_ids(get: Get) -> Vec<u32> {
    let ids = (1..=8).filter_map(|n| get(&numbered("COMPASS_DEV_ID", n)));
    ids.map(|v| v as u32).filter(|v| *v != 0).collect()
}

/// In priority order; empty slots are left out.
pub fn compasses(get: Get) -> Vec<Compass> {
    let found = compass_ids(get);
    let has_priorities = get("COMPASS_PRIO1_ID").is_some();
    let one = |n: u8| {
        let priority = has_priorities.then(|| format!("COMPASS_PRIO{n}_ID"));
        let of = priority.clone().unwrap_or_else(|| numbered("COMPASS_DEV_ID", n));
        let dev_id = get(&of).map(|v| v as u32).filter(|v| *v != 0)?;
        Some(Compass {
            n,
            dev_id,
            detected: priority.is_some().then(|| found.contains(&dev_id)),
            priority,
            used: numbered("COMPASS_USE", n),
            external: if n == 1 { "COMPASS_EXTERNAL".into() } else { format!("COMPASS_EXTERN{n}") },
            orientation: numbered("COMPASS_ORIENT", n),
            offsets: ["X", "Y", "Z"].map(|a| format!("{}_{a}", numbered("COMPASS_OFS", n))),
        })
    };
    (1..=3).filter_map(one).collect()
}

/// The channels of roll, pitch, throttle and yaw.
pub fn rc_map(get: Get) -> [u8; 4] {
    let ch = |name, normal| get(name).filter(|v| (1.0..=16.0).contains(v)).map_or(normal, |v| v as u8);
    [ch("RCMAP_ROLL", 1), ch("RCMAP_PITCH", 2), ch("RCMAP_THROTTLE", 3), ch("RCMAP_YAW", 4)]
}

/// Copter: the ESC calibration set for its next start.
pub fn esc_calibration(get: Get) -> Option<f64> {
    // 0: none; 9: disabled.
    get("ESC_CALIBRATION").filter(|v| *v != 0.0 && *v != 9.0)
}

/// QuadPlane: motors follow the stick or run at full in QSTABILIZE, armed.
pub fn quad_calibration(get: Get) -> Option<f64> {
    get("Q_ESC_CAL").filter(|v| *v != 0.0)
}

pub fn accel(get: Get) -> Status {
    let all = imus(get);
    if all.is_empty() {
        return None;
    }
    let not: Vec<_> = all.iter().filter(|i| !i.calibrated).map(|i| i.n.to_string()).collect();
    Some(if not.is_empty() {
        (Level::Ok, tr!("Calibrated").into())
    } else {
        (Level::Warn, tr!("Not calibrated: IMU {list}", list = not.join(", ")))
    })
}

pub fn compass(get: Get) -> Status {
    if get("COMPASS_ENABLE") == Some(0.0) {
        return Some((Level::Off, tr!("Compasses off").into()));
    }
    let used: Vec<_> = compasses(get).into_iter().filter(|c| get(&c.used) != Some(0.0)).collect();
    if used.is_empty() {
        return None;
    }
    let any = |f: &dyn Fn([f64; 3]) -> bool| used.iter().any(|c| f(c.offsets.each_ref().map(|n| get(n).unwrap_or(0.0))));
    Some(if any(&|o| o == [0.0; 3]) {
        (Level::Warn, tr!("Not calibrated").into())
    } else if any(&|o| o.iter().any(|v| v.abs() > LARGE_OFFSET)) {
        (Level::Warn, tr!("Large offsets").into())
    } else {
        (Level::Ok, tr!("Calibrated").into())
    })
}

/// ArduPilot's own RCn_MIN / TRIM / MAX still on every stick: never calibrated.
pub fn radio(get: Get) -> Status {
    let mut untouched = true;
    for ch in rc_map(get) {
        let min = get(&format!("RC{ch}_MIN"))?;
        let rest = ["MAX", "TRIM"].map(|n| get(&format!("RC{ch}_{n}")));
        untouched &= min == 1100.0 && rest == [Some(1900.0), Some(1500.0)];
    }
    Some(if untouched {
        (Level::Warn, tr!("Not calibrated (defaults)").into())
    } else {
        (Level::Ok, tr!("Calibrated").into())
    })
}

/// Only a calibration left on: whether the ESCs were calibrated isn't in any parameter.
pub fn esc(get: Get) -> Status {
    if esc_calibration(get).is_some() {
        return Some((Level::Warn, tr!("Calibrates at next start").into()));
    }
    quad_calibration(get).map(|_| (Level::Warn, tr!("Calibration left on").into()))
}

pub fn battery(get: Get) -> Status {
    get("BATT_MONITOR").map(|v| match v {
        0.0 => (Level::Off, tr!("Monitor off").into()),
        _ => (Level::Ok, tr!("Monitor on").into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(values: &[(&str, f64)], f: fn(Get) -> Status) -> Status {
        f(&|n| values.iter().find(|v| v.0 == n).map(|v| v.1))
    }

    #[test]
    fn an_accelerometer_not_fitted_is_left_out() {
        let two = [("X", 0.0), ("Y", 0.0), ("Z", 0.0)];
        let names: Vec<String> = two.iter().map(|a| format!("INS_ACC2OFFS_{}", a.0)).collect();
        let mut v = vec![("INS_ACCOFFS_X", 0.1), ("INS_ACCOFFS_Y", 0.0), ("INS_ACCOFFS_Z", 0.0)];
        assert_eq!(of(&[], accel), None);
        assert_eq!(of(&v, accel), Some((Level::Ok, "Calibrated".into())));
        v.extend(names.iter().map(|n| (n.as_str(), 0.0)));
        assert_eq!(of(&v, accel), Some((Level::Warn, "Not calibrated: IMU 2".into())));
        v.push(("INS_ACC2_ID", 0.0));
        assert_eq!(of(&v, accel), Some((Level::Ok, "Calibrated".into())));
    }

    #[test]
    fn a_compass_by_its_offsets() {
        let mut v = vec![("COMPASS_PRIO1_ID", 97539.0), ("COMPASS_DEV_ID", 97539.0)];
        assert_eq!(of(&v, compass).unwrap().1, "Not calibrated");
        v.push(("COMPASS_OFS_Y", -601.0));
        assert_eq!(of(&v, compass).unwrap().1, "Large offsets");
        v.push(("COMPASS_USE", 0.0));
        assert_eq!(of(&v, compass), None);
    }

    #[test]
    fn a_radio_never_calibrated() {
        let names: Vec<_> = (1..=4)
            .flat_map(|n| [("MIN", 1100.0), ("MAX", 1900.0), ("TRIM", 1500.0)].map(|(p, v)| (format!("RC{n}_{p}"), v)))
            .collect();
        let mut v: Vec<_> = names.iter().map(|(n, v)| (n.as_str(), *v)).collect();
        assert_eq!(of(&v, radio).unwrap().0, Level::Warn);
        v[0].1 = 1000.0;
        assert_eq!(of(&v, radio).unwrap().0, Level::Ok);
        assert_eq!(of(&v[1..], radio), None);
    }
}
