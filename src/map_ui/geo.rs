//! Distances, bearings and great circles on the map (src/mission/greatCircle.ts, core/fields.ts).

pub const M_PER_DEG: f64 = 111_320.0;
const EARTH_R: f64 = 6_371_000.0;

pub fn wrap180(deg: f64) -> f64 {
    (deg + 540.0).rem_euclid(360.0) - 180.0
}

pub fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dlat, dlon) = ((b.0 - a.0).to_radians(), (b.1 - a.1).to_radians());
    let h = (dlat / 2.0).sin().powi(2) + a.0.to_radians().cos() * b.0.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_R * h.sqrt().min(1.0).asin()
}

/// Degrees clockwise from north, 0 to 360.
pub fn bearing_deg(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la, lb, dlon) = (a.0.to_radians(), b.0.to_radians(), (b.1 - a.1).to_radians());
    let y = dlon.sin() * lb.cos();
    let x = la.cos() * lb.sin() - la.sin() * lb.cos() * dlon.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// The point this far away on this bearing (near: a flat piece of the Earth).
pub fn offset(from: (f64, f64), bearing_deg: f64, m: f64) -> (f64, f64) {
    let (s, c) = bearing_deg.to_radians().sin_cos();
    (
        from.0 + m * c / M_PER_DEG,
        wrap180(from.1 + m * s / (M_PER_DEG * from.0.to_radians().cos().max(1e-6))),
    )
}

/// A closed circle of points, drawn the way it is flown.
pub fn ring(center: (f64, f64), radius_m: f64, clockwise: bool) -> Vec<(f64, f64)> {
    const STEPS: usize = 360;
    (0..=STEPS)
        .map(|i| {
            let a = 360.0 * i as f64 / STEPS as f64;
            offset(center, if clockwise { a } else { -a }, radius_m)
        })
        .collect()
}

fn vector(p: (f64, f64)) -> [f64; 3] {
    let ((sa, ca), (so, co)) = (p.0.to_radians().sin_cos(), p.1.to_radians().sin_cos());
    [ca * co, ca * so, sa]
}

/// The way from `a` to `b` along the Earth, `a` left out, with a point every 0.1°.
pub fn great_circle(a: (f64, f64), b: (f64, f64)) -> impl Iterator<Item = (f64, f64)> {
    let d = distance_m(a, b) / EARTH_R;
    let steps = ((d.to_degrees() / 0.1).ceil() as usize).clamp(1, 512);
    (1..=steps).map(move |i| if i == steps { b } else { between(a, b, i as f64 / steps as f64) })
}

/// A share `t` of the way from `a` to `b`.
pub fn between(a: (f64, f64), b: (f64, f64), t: f64) -> (f64, f64) {
    let (va, vb) = (vector(a), vector(b));
    let d = distance_m(a, b) / EARTH_R;
    if d < 1e-12 {
        return a;
    }
    // Opposite points: any way is as short; the straight one through the middle has no direction.
    let s = d.sin().max(1e-9);
    let (wa, wb) = (((1.0 - t) * d).sin() / s, (t * d).sin() / s);
    let [x, y, z]: [f64; 3] = std::array::from_fn(|i| wa * va[i] + wb * vb[i]);
    (z.atan2(x.hypot(y)).to_degrees(), y.atan2(x).to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_and_goes_back() {
        let a = (41.85, -87.6);
        let b = offset(a, 60.0, 1000.0);
        assert!((distance_m(a, b) - 1000.0).abs() < 2.0 && (bearing_deg(a, b) - 60.0).abs() < 0.1);
        assert!(distance_m((0.0, 179.9), (0.0, -179.9)) < 23_000.0);
        assert!((bearing_deg((0.0, 179.9), (0.0, -179.9)) - 90.0).abs() < 1e-6);
        // Over the top, not along the parallel.
        let m = between((50.0, -60.0), (50.0, 60.0), 0.5);
        assert!(m.0 > 60.0 && m.1.abs() < 1e-6, "{m:?}");
        assert_eq!(great_circle(a, b).last(), Some(b));
    }
}
