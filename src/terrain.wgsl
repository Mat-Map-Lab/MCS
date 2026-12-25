// The 3D view. Meters around the camera's pivot: x east, y north, z up. Depth is reversed.

struct Scene {
    view_proj: mat4x4f,
    // xyz: the camera; w: exaggeration
    eye: vec4f,
    // plane height (m AMSL), terrain radius, its fade, far
    edge: vec4f,
    horizon: vec4f,
    zenith: vec4f,
    // half size (px), z0, the horizon's height on screen (-1 bottom, 1 top)
    misc: vec4f,
}
@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var images: texture_2d_array<f32>;
@group(0) @binding(2) var image_sampler: sampler;
@group(0) @binding(3) var heights: texture_2d_array<f32>;

const CELLS = 64;
const TILE = 256.0;

fn texel(p: vec2i, slot: i32) -> f32 {
    let c = textureLoad(heights, clamp(p, vec2i(0), vec2i(255)), slot, 0).rgb;
    let h = dot(c, vec3f(65280.0, 255.0, 255.0 / 256.0)) - 32768.0;
    // Not known: the plane.
    return select(h, scene.edge.x, h < -11000.0);
}

fn ground(uv: vec2f, slot: i32) -> f32 {
    let p = uv * TILE - 0.5;
    let i = vec2i(floor(p));
    let f = p - floor(p);
    let top = mix(texel(i, slot), texel(i + vec2i(1, 0), slot), f.x);
    let bottom = mix(texel(i + vec2i(0, 1), slot), texel(i + vec2i(1, 1), slot), f.x);
    return mix(top, bottom, f.y);
}

struct GroundOut {
    @builtin(position) pos: vec4f,
    @location(0) uv0: vec2f,
    @location(1) uv1: vec2f,
    @location(2) world: vec3f,
    @location(3) normal: vec3f,
    @location(4) @interpolate(flat) slots: vec2i,
}

// A grid of 64 x 64 cells with a skirt around it, which hides the cracks between pieces of
// different detail. `rect`: west, north, east, south; the parts: u, v, size, slot (-1 none).
@vertex
fn ground_vs(@builtin(vertex_index) i: u32, @location(0) rect: vec4f, @location(1) image0: vec4f, @location(2) image1: vec4f, @location(3) height: vec4f) -> GroundOut {
    let g = vec2i(i32(i) % (CELLS + 3), i32(i) / (CELLS + 3)) - 1;
    let c = clamp(g, vec2i(0), vec2i(CELLS));
    let t = vec2f(c) / f32(CELLS);
    let xy = mix(rect.xy, rect.zw, t);
    var h = scene.edge.x;
    var normal = vec3f(0.0, 0.0, 1.0);
    if height.w >= 0.0 {
        let slot = i32(height.w);
        let uv = height.xy + t * height.z;
        let ease = 1.0 - smoothstep(scene.edge.y - scene.edge.z, scene.edge.y, length(xy));
        h = mix(h, ground(uv, slot), ease);
        let p = vec2i(uv * TILE);
        let step = 2.0 * (rect.z - rect.x) / (height.z * TILE);
        let dx = texel(p + vec2i(1, 0), slot) - texel(p - vec2i(1, 0), slot);
        let dy = texel(p - vec2i(0, 1), slot) - texel(p + vec2i(0, 1), slot);
        normal = normalize(vec3f(-dx * ease, -dy * ease, step));
    }
    var z = h * scene.eye.w - scene.misc.z;
    if any(g != c) {
        z -= (rect.z - rect.x) * 0.05;
    }
    var out: GroundOut;
    out.world = vec3f(xy, z);
    out.pos = scene.view_proj * vec4f(out.world, 1.0);
    out.uv0 = image0.xy + t * image0.z;
    out.uv1 = image1.xy + t * image1.z;
    out.normal = normal;
    out.slots = vec2i(i32(image0.w), i32(image1.w));
    return out;
}

// Four looks along the longer side of the pixel's footprint: the tiles have no mipmaps (the 2D map
// needs none), and ground seen at a flat angle would shimmer.
fn image(uv: vec2f, dx: vec2f, dy: vec2f, slot: i32) -> vec4f {
    let along = select(dy, dx, dot(dx, dx) > dot(dy, dy));
    var sum = vec4f(0.0);
    for (var k = 0; k < 4; k++) {
        sum += textureSampleLevel(images, image_sampler, uv + along * ((f32(k) - 1.5) * 0.25), slot, 0.0);
    }
    return sum * 0.25;
}

fn sky(up: f32) -> vec3f {
    return mix(scene.horizon.rgb, scene.zenith.rgb, smoothstep(0.0, 1.2, up));
}

@fragment
fn ground_fs(in: GroundOut) -> @location(0) vec4f {
    // Outside the branches: derivatives need every pixel to take the same way.
    let dx0 = dpdx(in.uv0);
    let dy0 = dpdy(in.uv0);
    let dx1 = dpdx(in.uv1);
    let dy1 = dpdy(in.uv1);
    var color = vec3f(0.24);
    if in.slots.x >= 0 {
        let c = image(in.uv0, dx0, dy0, in.slots.x);
        color = c.rgb + color * (1.0 - c.a);
    }
    if in.slots.y >= 0 {
        let c = image(in.uv1, dx1, dy1, in.slots.y);
        color = c.rgb + color * (1.0 - c.a);
    }
    // Light from the north-west, as on hill-shaded maps; flat ground keeps its colors.
    let sun = normalize(vec3f(-1.0, 1.0, 1.4));
    let light = dot(normalize(in.normal), sun) / sun.z;
    color *= clamp(0.55 + 0.45 * light, 0.35, 1.3);
    let d = distance(in.world, scene.eye.xyz);
    let fog = smoothstep(scene.edge.w * 0.3, scene.edge.w * 0.95, d);
    return vec4f(mix(color, scene.horizon.rgb, fog), 1.0);
}

struct SkyOut {
    @builtin(position) pos: vec4f,
    @location(0) y: f32,
}

@vertex
fn sky_vs(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = vec2f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    return SkyOut(vec4f(p, 0.0, 1.0), p.y);
}

@fragment
fn sky_fs(in: SkyOut) -> @location(0) vec4f {
    return vec4f(sky(in.y - scene.misc.w), 1.0);
}

// Lines: as in the 2D map (line.wgsl), with altitudes.
struct Line {
    color: vec4f,
    // the drawing's origin in line units: whole, and the rest
    center: vec2i,
    rest: vec2f,
    // meters per line unit
    meters: f32,
    half_width: f32,
}
@group(1) @binding(0) var<uniform> line: Line;

struct LineOut {
    @builtin(position) pos: vec4f,
    @location(0) q: vec2f,
    @location(1) @interpolate(flat) len: f32,
    @location(2) @interpolate(flat) before: vec2f,
    @location(3) @interpolate(flat) after: vec2f,
}

fn line_point(p: vec2i) -> vec2f {
    return between(p, line.center) - line.rest;
}

fn line_clip(p: vec2f, alt: f32) -> vec4f {
    let at = vec3f(p.x * line.meters, -p.y * line.meters, alt * scene.eye.w - scene.misc.z);
    return scene.view_proj * vec4f(at, 1.0);
}

// Nearest that is drawn.
const NEAR = 1.0;

// `p`, or where the way from it to `q` comes before the camera.
fn in_front(p: vec4f, q: vec4f) -> vec4f {
    if p.w >= NEAR || q.w <= p.w {
        return p;
    }
    return mix(p, q, clamp((NEAR - p.w) / (q.w - p.w), 0.0, 1.0));
}

fn line_px(p: vec4f) -> vec2f {
    return p.xy / p.w * scene.misc.xy;
}

@vertex
fn line_vs(
    @builtin(vertex_index) i: u32,
    @location(0) before: vec2i, @location(1) a: vec2i, @location(2) b: vec2i, @location(3) after: vec2i,
    @location(4) alt_before: f32, @location(5) alt_a: f32, @location(6) alt_b: f32, @location(7) alt_after: f32,
) -> LineOut {
    let none = LineOut(vec4f(0.0, 0.0, -1.0, 1.0), vec2f(0.0), 0.0, vec2f(0.0), vec2f(0.0));
    if nowhere(a) || nowhere(b) {
        return none;
    }
    let wa = line_point(a);
    let wb = follow(line_point(b), wa, between(b, a));
    let ca = line_clip(wa, alt_a);
    let cb = line_clip(wb, alt_b);
    if ca.w < NEAR && cb.w < NEAR {
        return none;
    }
    let pa = in_front(ca, cb);
    let pb = in_front(cb, ca);
    let sa = line_px(pa);
    let sb = line_px(pb);
    // Cut off by the camera, an end has no neighbor.
    var s0 = sa;
    if !nowhere(before) && ca.w >= NEAR {
        s0 = line_px(in_front(line_clip(follow(line_point(before), wa, between(before, a)), alt_before), ca));
    }
    var s3 = sb;
    if !nowhere(after) && cb.w >= NEAR {
        s3 = line_px(in_front(line_clip(follow(line_point(after), wb, between(after, b)), alt_after), cb));
    }
    let w = widen(i, sa, sb, s0, s3, line.half_width, length(scene.misc.xy));
    let t = clamp(w.q.x / max(w.len, 1e-6), 0.0, 1.0);
    return LineOut(vec4f(w.pos / scene.misc.xy, mix(pa.z / pa.w, pb.z / pb.w, t), 1.0), w.q, w.len, w.before, w.after);
}

@fragment
fn line_fs(in: LineOut) -> @location(0) vec4f {
    let c = coverage(in.q, in.len, in.before, in.after, line.half_width);
    if c <= 0.0 {
        discard;
    }
    return line.color * c;
}

// Of a see-through line first what it covers whole, each pixel once, then its edges around that.
@fragment
fn line_core_fs(in: LineOut) -> @location(0) vec4f {
    if !is_core(in.q, in.len, line.half_width) {
        discard;
    }
    return line.color;
}

// Vehicles: a paper plane, nose along +y.
struct VehicleOut {
    @builtin(position) pos: vec4f,
    @location(0) color: vec4f,
}

@vertex
fn vehicle_vs(@builtin(vertex_index) i: u32, @location(0) at: vec4f, @location(1) right: vec4f, @location(2) ahead: vec4f, @location(3) color: vec4f) -> VehicleOut {
    var points = array<vec3f, 12>(
        vec3f(0.0, 1.0, 0.0), vec3f(-0.7, -0.8, 0.05), vec3f(0.0, -0.45, 0.16),
        vec3f(0.0, 1.0, 0.0), vec3f(0.0, -0.45, 0.16), vec3f(0.7, -0.8, 0.05),
        vec3f(0.0, 1.0, 0.0), vec3f(0.0, -0.45, -0.18), vec3f(-0.7, -0.8, 0.05),
        vec3f(0.0, 1.0, 0.0), vec3f(0.7, -0.8, 0.05), vec3f(0.0, -0.45, -0.18));
    var shade = array<f32, 4>(1.0, 0.8, 0.5, 0.4);
    let up = cross(right.xyz, ahead.xyz);
    let p = points[i] * at.w;
    let world = at.xyz + right.xyz * p.x + ahead.xyz * p.y + up * p.z;
    return VehicleOut(scene.view_proj * vec4f(world, 1.0), vec4f(color.rgb * shade[i / 3u], 1.0));
}

@fragment
fn vehicle_fs(in: VehicleOut) -> @location(0) vec4f {
    return in.color;
}
