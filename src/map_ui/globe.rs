//! What is around a globe: space with its stars, and a thin air at its edge, which also smooths it.

use eframe::egui::{Color32, Mesh, Painter, Rect, Shape, Stroke, Vec2};

use crate::camera::Camera;

/// The same in every theme, as the map.
const SPACE: Color32 = Color32::from_rgb(9, 11, 17);
const AIR: Color32 = Color32::from_rgb(0x6f, 0xa8, 0xdc);
/// No tile yet.
const GROUND: Color32 = Color32::from_gray(40);
/// How far out the air shows, of the radius.
const HIGH: f32 = 0.05;

/// The globe's radius in points, where its edge can be seen.
fn radius(rect: Rect, camera: &Camera, ppp: f64) -> Option<f32> {
    let size = rect.size() * ppp as f32;
    let seen = camera.sees_edge([f64::from(size.x), f64::from(size.y)]);
    camera.round().filter(|_| seen).map(|g| (g.radius / ppp) as f32)
}

/// Under the tiles. `stars`: what draws them, where space is seen.
pub fn under(p: &Painter, rect: Rect, camera: &Camera, ppp: f64, stars: Option<Shape>) {
    let Some(r) = radius(rect, camera, ppp) else {
        p.rect_filled(rect, 0.0, GROUND);
        return;
    };
    const STEPS: u32 = 180;
    p.rect_filled(rect, 0.0, SPACE);
    p.extend(stars);
    let mut air = Mesh::default();
    for i in 0..STEPS {
        let out = Vec2::angled(std::f32::consts::TAU * i as f32 / STEPS as f32);
        air.colored_vertex(rect.center() + out * r * 0.99, AIR.gamma_multiply(0.45));
        air.colored_vertex(rect.center() + out * r * (1.0 + HIGH), Color32::TRANSPARENT);
        let [a, b] = [i, (i + 1) % STEPS].map(|i| i * 2);
        air.add_triangle(a, a + 1, b);
        air.add_triangle(b, a + 1, b + 1);
    }
    p.add(Shape::mesh(air));
    p.circle_filled(rect.center(), r, GROUND);
}

/// Over the tiles.
pub fn edge(p: &Painter, rect: Rect, camera: &Camera, ppp: f64) {
    if let Some(r) = radius(rect, camera, ppp) {
        p.circle_stroke(rect.center(), r, Stroke::new(1.5, AIR.gamma_multiply(0.7)));
    }
}
