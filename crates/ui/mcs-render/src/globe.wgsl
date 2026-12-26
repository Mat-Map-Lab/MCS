// The 2D map as a globe (camera.rs, Globe): the Earth as a ball seen from far away. Everything is
// worked out from how far a point is from the view's center, so it is exact close to it.
//
// A globe: its radius (px), the center's height on the map as an angle, its latitude's sine and cosine.

const TAU = 6.28318530718;

// The own sine of a small angle may be off by far more than a pixel.
fn sine(x: f32) -> f32 {
    let q = x * x;
    return select(sin(x), x * (1.0 - q / 6.0 * (1.0 - q / 20.0 * (1.0 - q / 42.0))), abs(x) < 0.5);
}

fn sine_h(x: f32) -> f32 {
    let q = x * x;
    return select(sinh(x), x * (1.0 + q / 6.0 * (1.0 + q / 20.0 * (1.0 + q / 42.0))), abs(x) < 0.5);
}

// A point so far from the view's center (world units, y down): px from the center, y down, and how
// far toward the eye it is (of the radius; below 0: on the far side).
fn on_globe(d: vec2f, globe: vec4f) -> vec3f {
    let up = -d.y * TAU;
    let cos_lat = 1.0 / cosh(globe.y + up);
    let turn = sine(d.x * TAU / 2.0);
    let round = 2.0 * cos_lat * turn * turn;
    let rise = sine_h(up / 2.0);
    let north = 2.0 * cosh(globe.y + up / 2.0) * rise * cos_lat * globe.w + globe.z * round;
    let near = 1.0 - 2.0 * rise * rise * cos_lat * globe.w - globe.w * round;
    return vec3f(cos_lat * sine(d.x * TAU) * globe.x, -north * globe.x, near);
}

// A tile is a net of this many cells each way (gpu.rs, GLOBE_CELLS).
const CELLS = 16u;

// `rect`: from the view's center, world units. The far side faces away and isn't drawn.
@vertex
fn globe_tile_vs(@builtin(vertex_index) i: u32, @location(0) rect: vec4f, @location(1) uv: vec4f, @location(2) slot: u32, @location(3) opacity: f32) -> TileOut {
    let cell = i / 6u;
    let k = i % 6u;
    let corner = vec2u((44u >> k) & 1u, (50u >> k) & 1u);
    let c = vec2f(vec2u(cell % CELLS, cell / CELLS) + corner) / f32(CELLS);
    // Exactly at the edges, which neighbors share.
    let p = on_globe(rect.xy * (1.0 - c) + rect.zw * c, view.globe).xy / view.half_size;
    return TileOut(vec4f(p.x, -p.y, 0.0, 1.0), mix(uv.xy, uv.zw, c), slot, opacity);
}

fn globe_point(p: vec2i) -> vec3f {
    return on_globe(line_point(p) / 4294967296.0, line.globe);
}

// As line_vs. A segment that goes over the edge isn't drawn: they are short.
@vertex
fn globe_line_vs(@builtin(vertex_index) i: u32, @location(0) before: vec2i, @location(1) a: vec2i, @location(2) b: vec2i, @location(3) after: vec2i) -> LineOut {
    let pa = globe_point(a);
    let pb = globe_point(b);
    if nowhere(a) || nowhere(b) || min(pa.z, pb.z) <= 0.0 {
        return LineOut(vec4f(0.0, 0.0, -1.0, 1.0), vec2f(0.0), 0.0, vec2f(0.0), vec2f(0.0));
    }
    let q0 = globe_point(before);
    let q3 = globe_point(after);
    let p0 = select(q0.xy, pa.xy, nowhere(before) || q0.z <= 0.0);
    let p3 = select(q3.xy, pb.xy, nowhere(after) || q3.z <= 0.0);
    let w = widen(i, pa.xy, pb.xy, p0, p3, line.half_width, length(line.half_size));
    let px = w.pos / line.half_size;
    return LineOut(vec4f(px.x, -px.y, 0.0, 1.0), w.q, w.len, w.before, w.after);
}
