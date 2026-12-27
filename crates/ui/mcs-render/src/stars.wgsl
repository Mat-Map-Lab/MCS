// The stars behind a globe (stars.rs): one instance each.

struct Sky {
    // The view's axes among the stars (J2000): to the right, up, and away from the eye. In `w`:
    // half the map's size (px), and how many px a point is.
    right: vec4f,
    up: vec4f,
    away: vec4f,
    // px from the center to a star 45 degrees off
    focal: f32,
    pad: vec3f,
}
@group(0) @binding(0) var<uniform> sky: Sky;

struct StarOut {
    @builtin(position) pos: vec4f,
    // from its middle, in its size
    @location(0) q: vec2f,
    @location(1) @interpolate(flat) color: vec3f,
}

// Out here nothing is left of its light.
const REACH = 2.2;

// `star`: its direction, and its magnitude in 1000 / 32767.
@vertex
fn star_vs(@builtin(vertex_index) i: u32, @location(0) star: vec4f, @location(1) color: vec4f) -> StarOut {
    let away = dot(star.xyz, sky.away.xyz);
    if away < 0.1 {
        return StarOut(vec4f(0.0, 0.0, -1.0, 1.0), vec2f(0.0), vec3f(0.0));
    }
    let magnitude = star.w * 32.767;
    // Brighter ones are larger too: a screen can't show how much brighter they are.
    let size = (0.8 + 0.27 * max(4.5 - magnitude, 0.0)) * max(sky.away.w, 1.0);
    let light = clamp(1.0 - 0.17 * (magnitude - 2.5), 0.3, 1.0);
    let q = (vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0) * REACH;
    let px = vec2f(dot(star.xyz, sky.right.xyz), dot(star.xyz, sky.up.xyz)) / away * sky.focal + q * size;
    return StarOut(vec4f(px / vec2f(sky.right.w, sky.up.w), 0.0, 1.0), q, color.rgb * light);
}

@fragment
fn star_fs(in: StarOut) -> @location(0) vec4f {
    // Added to what is there.
    return vec4f(in.color * exp(-dot(in.q, in.q)), 0.0);
}
