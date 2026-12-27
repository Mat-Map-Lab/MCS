//! Where each motor of an ArduPilot multicopter sits, which way it spins and when the motor test
//! runs it, from FRAME_CLASS / FRAME_TYPE (QuadPlane: Q_FRAME_CLASS / Q_FRAME_TYPE), for the Motor
//! Test page's diagram. The app's table (src/vehicle/motorLayout.ts), row for row: motors in MOTn
//! order, by angle from the nose or by roll / pitch factor. A frame not listed (V-tail, single,
//! coax, heli, scripted) gets no diagram: the page still tests by letter.

use mcs_ui::tr;
pub type Get<'a> = &'a dyn Fn(&str) -> Option<f64>;

/// Which way the propeller turns, seen from above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spin {
    Cw,
    Ccw,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motor {
    /// MOTn (1-based): the output set to "Motor n".
    pub n: u8,
    /// Right (+) / left (-), front (+) / back (-), up to about 1.
    pub x: f32,
    pub y: f32,
    /// None: the frame doesn't care (no yaw from the motors).
    pub spin: Option<Spin>,
    /// The motor test's number for it (1 = A): what MAV_CMD_DO_MOTOR_TEST names.
    pub order: u8,
}

pub struct Layout {
    pub name: &'static str,
    pub motors: Vec<Motor>,
    /// Under the diagram.
    pub note: &'static str,
}

const CW: Option<Spin> = Some(Spin::Cw);
const CCW: Option<Spin> = Some(Spin::Ccw);
const ANY: Option<Spin> = None;
const NONE: &str = "";

/// By degrees clockwise from the nose.
fn angle(name: &'static str, note: &'static str, rows: &[(f32, Option<Spin>, u8)]) -> Layout {
    let at = |(i, &(a, spin, order)): (usize, &(f32, Option<Spin>, u8))| Motor {
        n: i as u8 + 1,
        x: a.to_radians().sin(),
        y: a.to_radians().cos(),
        spin,
        order,
    };
    let motors = rows.iter().enumerate().map(at).collect();
    Layout { name, motors, note }
}

/// By roll / pitch factor, scaled so that the farthest is 1 from the center.
fn factor(name: &'static str, note: &'static str, rows: &[(f32, f32, Option<Spin>, u8)]) -> Layout {
    let far = rows.iter().map(|r| r.0.hypot(r.1)).fold(f32::MIN_POSITIVE, f32::max);
    let at = |(i, &(roll, pitch, spin, order)): (usize, &(f32, f32, Option<Spin>, u8))| Motor {
        n: i as u8 + 1,
        x: -roll / far,
        y: pitch / far,
        spin,
        order,
    };
    let motors = rows.iter().enumerate().map(at).collect();
    Layout { name, motors, note }
}

/// The layout for a FRAME_CLASS / FRAME_TYPE; None: there's no diagram for it.
#[rustfmt::skip]
pub fn layout(class: Option<f64>, kind: Option<f64>) -> Option<Layout> {
    let coax = tr!("Two motors at one place are a coaxial pair (one above the other).");
    let whole = |v: f64| (v.fract() == 0.0).then_some(v as i32);
    let kind = kind.map_or(Some(1), whole)?;
    Some(match (whole(class?)?, kind) {
        (1, 0) => angle("Quad +", NONE, &[(90.0, CCW, 2), (-90.0, CCW, 4), (0.0, CW, 1), (180.0, CW, 3)]),
        (1, 1) => angle("Quad X", NONE, &[(45.0, CCW, 1), (-135.0, CCW, 3), (-45.0, CW, 4), (135.0, CW, 2)]),
        (1, 2) => angle("Quad V", NONE, &[(45.0, CCW, 1), (-135.0, CCW, 3), (-45.0, CW, 4), (135.0, CW, 2)]),
        (1, 3) => angle("Quad H", NONE, &[(45.0, CW, 1), (-135.0, CW, 3), (-45.0, CCW, 4), (135.0, CCW, 2)]),
        (1, 6) => angle(tr!("Quad + (reversed)"), NONE, &[(90.0, CW, 2), (-90.0, CW, 4), (0.0, CCW, 1), (180.0, CCW, 3)]),
        (1, 12) => angle("Quad X (Betaflight)", NONE, &[(135.0, CW, 2), (45.0, CCW, 1), (-135.0, CCW, 3), (-45.0, CW, 4)]),
        (1, 13) => angle("Quad X (DJI)", NONE, &[(45.0, CCW, 1), (-45.0, CW, 4), (-135.0, CCW, 3), (135.0, CW, 2)]),
        (1, 14) => angle(tr!("Quad X (clockwise)"), NONE, &[(45.0, CCW, 1), (135.0, CW, 2), (-135.0, CCW, 3), (-45.0, CW, 4)]),
        (1, 16) => angle(tr!("Quad + (no yaw torque)"), NONE, &[(90.0, ANY, 2), (-90.0, ANY, 4), (0.0, ANY, 1), (180.0, ANY, 3)]),
        (1, 17) => angle(tr!("Quad X (no yaw torque)"), NONE, &[(45.0, ANY, 1), (-135.0, ANY, 3), (-45.0, ANY, 4), (135.0, ANY, 2)]),
        (1, 18) => angle(tr!("Quad X (Betaflight, reversed)"), NONE, &[(135.0, CCW, 2), (45.0, CW, 1), (-135.0, CW, 3), (-45.0, CCW, 4)]),
        (1, 19) => factor("Quad Y4", coax, &[(-1.0, 1.0, CCW, 1), (0.0, -1.0, CW, 2), (0.0, -1.0, CCW, 3), (1.0, 1.0, CW, 4)]),
        (2, 0) => angle("Hexa +", NONE, &[(0.0, CW, 1), (180.0, CCW, 4), (-120.0, CW, 5), (60.0, CCW, 2), (-60.0, CCW, 6), (120.0, CW, 3)]),
        (2, 1) => angle("Hexa X", NONE, &[(90.0, CW, 2), (-90.0, CCW, 5), (-30.0, CW, 6), (150.0, CCW, 3), (30.0, CCW, 1), (-150.0, CW, 4)]),
        (2, 3) => factor("Hexa H", NONE, &[(-1.0, 0.0, CW, 2), (1.0, 0.0, CCW, 5), (1.0, 1.0, CW, 6), (-1.0, -1.0, CCW, 3), (-1.0, 1.0, CCW, 1), (1.0, -1.0, CW, 4)]),
        (2, 13) => angle("Hexa X (DJI)", NONE, &[(30.0, CCW, 1), (-30.0, CW, 6), (-90.0, CCW, 5), (-150.0, CW, 4), (150.0, CCW, 3), (90.0, CW, 2)]),
        (2, 14) => angle(tr!("Hexa X (clockwise)"), NONE, &[(30.0, CCW, 1), (90.0, CW, 2), (150.0, CCW, 3), (-150.0, CW, 4), (-90.0, CCW, 5), (-30.0, CW, 6)]),
        (3, 0) => angle("Octa +", NONE, &[(0.0, CW, 1), (180.0, CW, 5), (45.0, CCW, 2), (135.0, CCW, 4), (-45.0, CCW, 8), (-135.0, CCW, 6), (-90.0, CW, 7), (90.0, CW, 3)]),
        (3, 1) => angle("Octa X", NONE, &[(22.5, CW, 1), (-157.5, CW, 5), (67.5, CCW, 2), (157.5, CCW, 4), (-22.5, CCW, 8), (-112.5, CCW, 6), (-67.5, CW, 7), (112.5, CW, 3)]),
        (3, 2) => factor("Octa V", NONE, &[(0.83, 0.34, CW, 7), (-0.67, -0.32, CW, 3), (0.67, -0.32, CCW, 6), (-0.5, -1.0, CCW, 4), (1.0, 1.0, CCW, 8), (-0.83, 0.34, CCW, 2), (-1.0, 1.0, CW, 1), (0.5, -1.0, CW, 5)]),
        (3, 3) => factor("Octa H", NONE, &[(-1.0, 1.0, CW, 1), (1.0, -1.0, CW, 5), (-1.0, 0.333, CCW, 2), (-1.0, -1.0, CCW, 4), (1.0, 1.0, CCW, 8), (1.0, -0.333, CCW, 6), (1.0, 0.333, CW, 7), (-1.0, -0.333, CW, 3)]),
        (3, 13) => angle("Octa X (DJI)", NONE, &[(22.5, CCW, 1), (-22.5, CW, 8), (-67.5, CCW, 7), (-112.5, CW, 6), (-157.5, CCW, 5), (157.5, CW, 4), (112.5, CCW, 3), (67.5, CW, 2)]),
        (3, 14) => angle(tr!("Octa X (clockwise)"), NONE, &[(22.5, CCW, 1), (67.5, CW, 2), (112.5, CCW, 3), (157.5, CW, 4), (-157.5, CCW, 5), (-112.5, CW, 6), (-67.5, CCW, 7), (-22.5, CW, 8)]),
        (3, 15) => factor("Octa I", NONE, &[(0.333, -1.0, CW, 5), (-0.333, 1.0, CW, 1), (1.0, -1.0, CCW, 6), (0.333, 1.0, CCW, 8), (-0.333, -1.0, CCW, 4), (-1.0, 1.0, CCW, 2), (-1.0, -1.0, CW, 3), (1.0, 1.0, CW, 7)]),
        (4, 0) => angle("OctaQuad +", coax, &[(0.0, CCW, 1), (-90.0, CW, 7), (180.0, CCW, 5), (90.0, CW, 3), (-90.0, CCW, 8), (0.0, CW, 2), (90.0, CCW, 4), (180.0, CW, 6)]),
        (4, 1) => angle("OctaQuad X", coax, &[(45.0, CCW, 1), (-45.0, CW, 7), (-135.0, CCW, 5), (135.0, CW, 3), (-45.0, CCW, 8), (45.0, CW, 2), (135.0, CCW, 4), (-135.0, CW, 6)]),
        (4, 2) => angle("OctaQuad V", coax, &[(45.0, CCW, 1), (-45.0, CW, 7), (-135.0, CCW, 5), (135.0, CW, 3), (-45.0, CCW, 8), (45.0, CW, 2), (135.0, CCW, 4), (-135.0, CW, 6)]),
        (4, 3) => angle("OctaQuad H", coax, &[(45.0, CW, 1), (-45.0, CCW, 7), (-135.0, CW, 5), (135.0, CCW, 3), (-45.0, CW, 8), (45.0, CCW, 2), (135.0, CW, 4), (-135.0, CCW, 6)]),
        (4, 12) => angle("OctaQuad X (Betaflight)", coax, &[(135.0, CW, 3), (45.0, CCW, 1), (-135.0, CCW, 5), (-45.0, CW, 7), (135.0, CCW, 4), (45.0, CW, 2), (-135.0, CW, 6), (-45.0, CCW, 8)]),
        (4, 14) => angle(tr!("OctaQuad X (clockwise)"), coax, &[(45.0, CCW, 1), (45.0, CW, 2), (135.0, CW, 3), (135.0, CCW, 4), (-135.0, CCW, 5), (-135.0, CW, 6), (-45.0, CW, 7), (-45.0, CCW, 8)]),
        (4, 18) => angle(tr!("OctaQuad X (Betaflight, reversed)"), coax, &[(135.0, CCW, 3), (45.0, CW, 1), (-135.0, CW, 5), (-45.0, CCW, 7), (135.0, CW, 4), (45.0, CCW, 2), (-135.0, CCW, 6), (-45.0, CW, 8)]),
        (5, 10) => factor("Y6B", coax, &[(-1.0, 0.5, CW, 1), (-1.0, 0.5, CCW, 2), (0.0, -1.0, CW, 3), (0.0, -1.0, CCW, 4), (1.0, 0.5, CW, 5), (1.0, 0.5, CCW, 6)]),
        (5, 11) => factor("Y6F", coax, &[(0.0, -1.0, CCW, 3), (-1.0, 0.5, CCW, 1), (1.0, 0.5, CCW, 5), (0.0, -1.0, CW, 4), (-1.0, 0.5, CW, 2), (1.0, 0.5, CW, 6)]),
        (12, 0) => angle("DodecaHexa +", coax, &[(0.0, CCW, 1), (0.0, CW, 2), (60.0, CW, 3), (60.0, CCW, 4), (120.0, CCW, 5), (120.0, CW, 6), (180.0, CW, 7), (180.0, CCW, 8), (-120.0, CCW, 9), (-120.0, CW, 10), (-60.0, CW, 11), (-60.0, CCW, 12)]),
        (12, 1) => angle("DodecaHexa X", coax, &[(30.0, CCW, 1), (30.0, CW, 2), (90.0, CW, 3), (90.0, CCW, 4), (150.0, CCW, 5), (150.0, CW, 6), (-150.0, CW, 7), (-150.0, CCW, 8), (-90.0, CCW, 9), (-90.0, CW, 10), (-30.0, CW, 11), (-30.0, CCW, 12)]),
        (14, 0) => angle("Deca +", NONE, &[(0.0, CCW, 1), (36.0, CW, 2), (72.0, CCW, 3), (108.0, CW, 4), (144.0, CCW, 5), (180.0, CW, 6), (-144.0, CCW, 7), (-108.0, CW, 8), (-72.0, CCW, 9), (-36.0, CW, 10)]),
        (5, _) => factor("Y6", coax, &[(-1.0, 0.666, CCW, 2), (1.0, 0.666, CW, 5), (1.0, 0.666, CCW, 6), (0.0, -1.333, CW, 4), (-1.0, 0.666, CW, 1), (0.0, -1.333, CCW, 3)]),
        (14, 1 | 14) => angle(if kind == 1 { "Deca X" } else { tr!("Deca X (clockwise)") }, NONE, &[(18.0, CCW, 1), (54.0, CW, 2), (90.0, CCW, 3), (126.0, CW, 4), (162.0, CCW, 5), (-162.0, CW, 6), (-126.0, CCW, 7), (-90.0, CW, 8), (-54.0, CCW, 9), (-18.0, CW, 10)]),
        // MOT1 front right, MOT2 front left, MOT4 at the back. Spin directions aren't fixed by the
        // frame (the tail servo yaws). Type 6, reversed, has the single motor in front: not drawn.
        (7, k) if k != 6 => Layout {
            name: "Tri",
            motors: [(1, 0.866, 0.5, 1), (2, -0.866, 0.5, 4), (4, 0.0, -1.0, 2)]
                .map(|(n, x, y, order)| Motor { n, x, y, spin: ANY, order })
                .into(),
            note: tr!("Test C moves the tail servo, not a motor."),
        },
        _ => return None,
    })
}

/// FRAME_CLASS names (ArduPilot's numbering), for the heading when there's no diagram.
pub fn class_name(class: f64) -> String {
    const NAMES: [&str; 18] = [
        "Undefined",
        "Quad",
        "Hexa",
        "Octa",
        "OctaQuad",
        "Y6",
        "Heli",
        "Tri",
        "Single",
        "Coax",
        "Tailsitter",
        "Heli Dual",
        "DodecaHexa",
        "Heli Quad",
        "Deca",
        "Scripting Matrix",
        "6DoF Scripting",
        "Dynamic Scripting Matrix",
    ];
    let i = (class >= 0.0 && class.fract() == 0.0).then_some(class as usize);
    i.and_then(|i| NAMES.get(i)).map_or_else(|| tr!("class {cls}", cls = class), |n| (*n).into())
}

/// Test order number → letter (1 = A).
pub fn letter(order: u8) -> char {
    char::from(b'A' + order.saturating_sub(1).min(25))
}

/// Which parameters say the frame: Copter's, or a QuadPlane's Q_ ones. None: not a multicopter the
/// motor test knows (a plane without Q_ENABLE, a rover, PX4).
pub fn frame_params(get: Get) -> Option<[&'static str; 2]> {
    if get("FRAME_CLASS").is_some() {
        return Some(["FRAME_CLASS", "FRAME_TYPE"]);
    }
    let quad = get("Q_ENABLE").is_some_and(|v| v != 0.0) && get("Q_FRAME_CLASS").is_some();
    quad.then_some(["Q_FRAME_CLASS", "Q_FRAME_TYPE"])
}

/// How many motors to offer test buttons for: the layout's, else the outputs set to a motor
/// (SERVOn_FUNCTION 33-40 = Motor 1-8, 82-85 = Motor 9-12).
pub fn motor_count(layout: Option<&Layout>, get: Get) -> u8 {
    if let Some(l) = layout {
        return l.motors.iter().map(|m| m.order).max().unwrap_or(0);
    }
    let motor = |f: f64| (33.0..=40.0).contains(&f) || (82.0..=85.0).contains(&f);
    (1..=32).filter(|i| get(&format!("SERVO{i}_FUNCTION")).is_some_and(motor)).count() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_and_output_is_there_once() {
        for class in 0..20 {
            for kind in 0..20 {
                let Some(l) = layout(Some(class.into()), Some(kind.into())) else {
                    continue;
                };
                let mut orders: Vec<_> = l.motors.iter().map(|m| m.order).collect();
                orders.sort();
                let all: Vec<u8> = if class == 7 { vec![1, 2, 4] } else { (1..=l.motors.len() as u8).collect() };
                assert_eq!(orders, all, "{}", l.name);
                assert!(l.motors.iter().all(|m| m.x.hypot(m.y) < 1.01), "{}", l.name);
            }
        }
    }

    #[test]
    fn quad_x_and_the_frames_without_a_diagram() {
        let l = layout(Some(1.0), None).unwrap();
        assert_eq!(l.name, "Quad X");
        let m = l.motors[0];
        assert!((m.n, m.order, m.spin) == (1, 1, Some(Spin::Ccw)) && m.x > 0.7 && m.y > 0.7);
        assert_eq!(layout(Some(5.0), Some(3.0)).unwrap().name, "Y6");
        for none in [(Some(1.0), Some(4.0)), (Some(7.0), Some(6.0)), (Some(6.0), None), (None, None)] {
            assert!(layout(none.0, none.1).is_none());
        }
        let servos = |n: &str| match n {
            "SERVO1_FUNCTION" => Some(33.0),
            "SERVO9_FUNCTION" => Some(82.0),
            "SERVO2_FUNCTION" => Some(4.0),
            _ => None,
        };
        assert_eq!(motor_count(None, &servos), 2);
        assert_eq!((class_name(6.0), class_name(99.0)), ("Heli".into(), "class 99".into()));
    }
}
