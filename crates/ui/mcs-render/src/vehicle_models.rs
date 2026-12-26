//! Small low-poly vehicles for the 3D view, one for each class (src/panels/map3d/models3d.ts). Body
//! frame (x forward, y right, z down), about 1 long: the view draws them as large as they are to
//! be seen and turns them as the vehicle flies.

use std::f32::consts::{FRAC_PI_4, TAU};
use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use mcs_vehicle::vehicle::VehicleClass;

type V3 = [f32; 3];

/// Map colors: the same in every theme.
const BODY: V3 = [1.0, 0.82, 0.1];
const DARK: V3 = [0.25, 0.25, 0.28];
const RED: V3 = [0.9, 0.2, 0.15];

const CLASSES: [VehicleClass; 8] = [
    VehicleClass::Plane,
    VehicleClass::Vtol,
    VehicleClass::Copter,
    VehicleClass::Heli,
    VehicleClass::Rover,
    VehicleClass::Boat,
    VehicleClass::Sub,
    VehicleClass::Other,
];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Corner {
    pub at: V3,
    pub normal: V3,
    pub color: V3,
}

/// All of them, one after the other.
pub struct Models {
    pub corners: Vec<Corner>,
    ranges: [Range<u32>; 8],
}

impl Models {
    pub fn build() -> Self {
        let mut m = Mesh(Vec::new());
        let ranges = CLASSES.map(|class| {
            let from = m.0.len() as u32;
            m.add(class);
            from..m.0.len() as u32
        });
        Self { corners: m.0, ranges }
    }

    /// The corners of a class's triangles.
    pub fn of(&self, class: VehicleClass) -> Range<u32> {
        let own = CLASSES.iter().zip(&self.ranges).find(|(c, _)| **c == class);
        own.map_or(&self.ranges[0], |(_, r)| r).clone()
    }
}

/// Each corner's next one round.
fn next([a, b, c, d]: [V3; 4]) -> [V3; 4] {
    [b, c, d, a]
}

struct Mesh(Vec<Corner>);

impl Mesh {
    fn tri(&mut self, [a, b, c]: [V3; 3], color: V3) {
        let [u, w] = [b, c].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
        let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let long = n.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
        let normal = n.map(|x| x / long);
        self.0.extend([a, b, c].map(|at| Corner { at, normal, color }));
    }

    fn quad(&mut self, [a, b, c, d]: [V3; 4], color: V3) {
        self.tri([a, b, c], color);
        self.tri([a, c, d], color);
    }

    /// From its center and full sizes, turned by `yaw` (radians) about z.
    fn turned_box(&mut self, center: V3, size: V3, color: V3, yaw: f32) {
        let (s, c) = yaw.sin_cos();
        let v = |x: f32, y: f32, z: f32| {
            let (x, y) = (x * size[0] / 2.0, y * size[1] / 2.0);
            [center[0] + c * x - s * y, center[1] + s * x + c * y, center[2] + z * size[2] / 2.0]
        };
        let ring = |z| [v(-1.0, -1.0, z), v(1.0, -1.0, z), v(1.0, 1.0, z), v(-1.0, 1.0, z)];
        let (top, bottom) = (ring(-1.0), ring(1.0));
        self.quad(top, color);
        self.quad(bottom, color);
        let (above, below) = (top.into_iter().zip(next(top)), bottom.into_iter().zip(next(bottom)));
        for ((a, b), (d, c)) in above.zip(below) {
            self.quad([a, b, c, d], color);
        }
    }

    fn cuboid(&mut self, center: V3, size: V3, color: V3) {
        self.turned_box(center, size, color, 0.0);
    }

    /// A pyramid from a base at x = `from` (`wide`, `high`) to a tip at x = `to`.
    fn nose(&mut self, from: f32, to: f32, wide: f32, high: f32) {
        let (y, z) = (wide / 2.0, high / 2.0);
        let base = [[from, -y, -z], [from, y, -z], [from, y, z], [from, -y, z]];
        for (a, b) in base.into_iter().zip(next(base)) {
            self.tri([a, b, [to, 0.0, 0.0]], BODY);
        }
    }

    /// A rotor: a flat disc.
    fn disc(&mut self, [x, y, z]: V3, r: f32) {
        const N: u8 = 10;
        let rim = |i: u8| {
            let (s, c) = (f32::from(i) / f32::from(N) * TAU).sin_cos();
            [x + r * c, y + r * s, z]
        };
        for i in 0..N {
            self.tri([[x, y, z], rim(i), rim(i + 1)], DARK);
        }
    }

    fn add(&mut self, class: VehicleClass) {
        match class {
            VehicleClass::Plane | VehicleClass::Other => self.plane(),
            VehicleClass::Vtol => {
                self.plane();
                for side in [-0.3, 0.3] {
                    self.cuboid([0.05, side, 0.02], [0.75, 0.04, 0.04], DARK);
                    self.disc([0.42, side, -0.05], 0.15);
                    self.disc([-0.32, side, -0.05], 0.15);
                }
            }
            VehicleClass::Copter => {
                self.cuboid([0.0; 3], [0.32, 0.22, 0.12], BODY);
                // Its front.
                self.cuboid([0.2, 0.0, 0.0], [0.08, 0.12, 0.08], RED);
                for k in [1.0, 3.0, 5.0, 7.0] {
                    let (s, c) = (k * FRAC_PI_4).sin_cos();
                    let (x, y) = (0.42 * c, 0.42 * s);
                    self.turned_box([x / 2.0, y / 2.0, -0.02], [0.42, 0.04, 0.04], DARK, k * FRAC_PI_4);
                    self.disc([x, y, -0.06], 0.2);
                }
            }
            VehicleClass::Heli => {
                self.cuboid([0.08, 0.0, 0.0], [0.4, 0.2, 0.2], BODY);
                self.nose(0.28, 0.4, 0.2, 0.2);
                self.cuboid([-0.3, 0.0, -0.04], [0.45, 0.05, 0.05], BODY);
                self.cuboid([-0.5, 0.0, -0.1], [0.08, 0.02, 0.16], RED);
                self.cuboid([0.05, 0.0, -0.14], [1.0, 0.05, 0.01], DARK);
                self.cuboid([0.05, 0.0, -0.14], [0.05, 1.0, 0.01], DARK);
            }
            VehicleClass::Rover => {
                self.cuboid([0.0; 3], [0.8, 0.45, 0.18], BODY);
                self.cuboid([0.15, 0.0, -0.14], [0.25, 0.35, 0.1], RED);
                for (x, y) in [(-0.28, -0.27), (-0.28, 0.27), (0.28, -0.27), (0.28, 0.27)] {
                    self.cuboid([x, y, 0.08], [0.2, 0.1, 0.2], DARK);
                }
            }
            VehicleClass::Boat => {
                self.cuboid([-0.1, 0.0, 0.0], [0.6, 0.36, 0.14], BODY);
                self.nose(0.2, 0.5, 0.36, 0.14);
                self.cuboid([-0.05, 0.0, -0.12], [0.22, 0.2, 0.12], RED);
            }
            VehicleClass::Sub => {
                self.cuboid([0.0; 3], [0.6, 0.2, 0.2], BODY);
                self.nose(0.3, 0.5, 0.2, 0.2);
                self.nose(-0.3, -0.45, 0.2, 0.2);
                self.cuboid([0.05, 0.0, -0.15], [0.16, 0.04, 0.12], RED);
                self.cuboid([-0.4, 0.0, 0.0], [0.06, 0.3, 0.02], DARK);
            }
        }
    }

    fn plane(&mut self) {
        self.cuboid([0.0; 3], [0.7, 0.12, 0.12], BODY);
        self.nose(0.35, 0.5, 0.12, 0.12);
        self.nose(-0.35, -0.5, 0.12, 0.12);
        // Wing, tailplane, fin.
        self.cuboid([0.05, 0.0, -0.03], [0.2, 1.2, 0.025], BODY);
        self.cuboid([-0.42, 0.0, -0.02], [0.12, 0.42, 0.02], BODY);
        self.cuboid([-0.42, 0.0, -0.12], [0.14, 0.02, 0.2], RED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_class_has_a_model_of_about_one() {
        let m = Models::build();
        for class in CLASSES {
            let r = m.of(class);
            let c = &m.corners[r.start as usize..r.end as usize];
            assert!(c.len() >= 36 && c.len().is_multiple_of(3), "{class:?}");
            let long = |i: usize| c.iter().map(|c| c.at[i]).fold(f32::MIN, f32::max) - c.iter().map(|c| c.at[i]).fold(f32::MAX, f32::min);
            assert!((0.7..1.4).contains(&long(0).max(long(1))), "{class:?}");
            assert!(c.iter().all(|c| (c.normal.iter().map(|n| n * n).sum::<f32>() - 1.0).abs() < 1e-3), "{class:?}");
        }
        assert_eq!(m.of(VehicleClass::Other).len(), m.of(VehicleClass::Plane).len());
        assert_ne!(m.of(VehicleClass::Copter), m.of(VehicleClass::Plane));
    }
}
