// The Terrain overlay's colors, low to high (map_ui/relief.rs has the same).
fn relief_color(h: f32, low: f32, high: f32) -> vec3f {
    var colors = array<vec3f, 7>(
        vec3f(0.353, 0.176, 0.549), vec3f(0.227, 0.310, 0.769), vec3f(0.169, 0.604, 0.839),
        vec3f(0.200, 0.725, 0.486), vec3f(0.749, 0.824, 0.290), vec3f(0.941, 0.631, 0.200),
        vec3f(0.843, 0.188, 0.122));
    let at = clamp((h - low) / max(high - low, 1.0), 0.0, 1.0) * 6.0;
    let i = min(i32(at), 5);
    return mix(colors[i], colors[i + 1], at - f32(i));
}
