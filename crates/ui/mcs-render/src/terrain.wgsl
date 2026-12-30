// The 3D view. Meters around the camera's pivot: x east, y north, z up. Depth is reversed.

struct Scene {
    view_proj: mat4x4f,
    // xyz: the camera; w: exaggeration
    eye: vec4f,
    // plane height (m MSL), terrain radius, its fade, where the haze begins (m from the pivot)
    edge: vec4f,
    horizon: vec4f,
    zenith: vec4f,
    // half size (px), z0, the horizon above the middle (half heights)
    misc: vec4f,
    // unused; grid on or off; the contours' interval (m; 0 none); colors by height
    look: vec4f,
    // lowest and highest ground (m); physical px per point
    relief: vec4f,
    // the pivot past a major grid line (east, north), major lines per meter east, tan(latitude)
    grid: vec4f,
    // the Terrain overlay: its lowest and highest ground (m), how much it covers; the horizon's turn
    overlay: vec4f,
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
    @location(0) uv01: vec4f,
    @location(1) uv23: vec4f,
    @location(2) world: vec3f,
    @location(3) normal: vec3f,
    @location(4) @interpolate(flat) slots: vec4i,
    // height (m), whether it is known
    @location(5) ground: vec2f,
    @location(6) @interpolate(flat) cover: vec4f,
}

// A grid of 64 x 64 cells with a skirt around it, which hides the cracks between pieces of
// different detail. `rect`: west, north, east, south; the parts: u, v, size, slot (-1 none);
// `cover`: how much each image covers.
@vertex
fn ground_vs(
    @builtin(vertex_index) i: u32, @location(0) rect: vec4f,
    @location(1) image0: vec4f, @location(2) image1: vec4f, @location(3) image2: vec4f, @location(4) image3: vec4f,
    @location(5) cover: vec4f, @location(6) height: vec4f,
) -> GroundOut {
    let g = vec2i(i32(i) % (CELLS + 3), i32(i) / (CELLS + 3)) - 1;
    let c = clamp(g, vec2i(0), vec2i(CELLS));
    let t = vec2f(c) / f32(CELLS);
    let xy = mix(rect.xy, rect.zw, t);
    var h = scene.edge.x;
    var normal = vec3f(0.0, 0.0, 1.0);
    var known = 0.0;
    if height.w >= 0.0 {
        let slot = i32(height.w);
        let uv = height.xy + t * height.z;
        let ease = 1.0 - smoothstep(scene.edge.y - scene.edge.z, scene.edge.y, length(xy));
        h = mix(h, ground(uv, slot), ease);
        let p = vec2i(uv * TILE);
        known = select(0.0, 1.0, textureLoad(heights, clamp(p, vec2i(0), vec2i(255)), slot, 0).r >= 21700.0 / 65280.0);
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
    out.uv01 = vec4f(image0.xy + t * image0.z, image1.xy + t * image1.z);
    out.uv23 = vec4f(image2.xy + t * image2.z, image3.xy + t * image3.z);
    out.normal = normal;
    out.slots = vec4i(vec4f(image0.w, image1.w, image2.w, image3.w));
    out.cover = cover;
    out.ground = vec2f(h, known);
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

// A premultiplied picture over a solid one.
fn over(top: vec4f, under: vec3f) -> vec3f {
    return top.rgb + under * (1.0 - top.a);
}

fn sky(up: f32) -> vec3f {
    return mix(scene.horizon.rgb, scene.zenith.rgb, smoothstep(0.0, 1.2, up));
}

// Low green, tan, brown, white: from the lowest to the highest ground around.
fn relief(h: f32) -> vec3f {
    var stops = array<vec3f, 6>(
        vec3f(94.0, 140.0, 74.0), vec3f(160.0, 186.0, 102.0), vec3f(226.0, 214.0, 145.0),
        vec3f(196.0, 150.0, 94.0), vec3f(150.0, 104.0, 72.0), vec3f(245.0, 243.0, 240.0));
    let t = clamp((h - scene.relief.x) / (scene.relief.y - scene.relief.x), 0.0, 1.0) * 5.0;
    let i = min(i32(t), 4);
    return mix(stops[i], stops[i + 1], t - f32(i)) / 255.0;
}

// How much of a pixel a line covers whose middle is `d` px away.
fn covers(d: f32, half_width: f32) -> f32 {
    return clamp(half_width + 0.5 - d, 0.0, 1.0);
}

// A contour every `step` m through ground `h` that rises `slope` m per pixel; where they crowd they
// fade out, so cliffs never turn black.
fn contour(h: f32, slope: f32, step: f32, half_width: f32) -> f32 {
    let crowd = 4.0 * scene.relief.z;
    let d = abs(h - round(h / step) * step) / slope;
    return covers(d, half_width) * clamp((step / slope - crowd / 2.0) / (crowd / 2.0), 0.0, 1.0);
}

// The line nearest to `u` of those at whole numbers, `w`: how much of a cell a pixel is.
fn grid_lines(u: vec2f, w: vec2f, half_width: f32) -> f32 {
    let d = abs(u - round(u)) / max(w, vec2f(1e-9));
    let apart = 1.0 / max(w, vec2f(1e-9));
    let few = smoothstep(vec2f(8.0), vec2f(24.0), apart / scene.relief.z);
    return max(covers(d.x, half_width) * few.x, covers(d.y, half_width) * few.y);
}

@fragment
fn ground_fs(in: GroundOut) -> @location(0) vec4f {
    // Outside the branches: derivatives need every pixel to take the same way.
    let dx01 = dpdx(in.uv01);
    let dy01 = dpdy(in.uv01);
    let dx23 = dpdx(in.uv23);
    let dy23 = dpdy(in.uv23);
    let y = in.world.y / 6378137.0;
    let north = (y - 0.5 * scene.grid.w * y * y) * 6378.166;
    let cell = scene.grid.xy + vec2f(in.world.x * scene.grid.z, north);
    let cell_px = vec2f(length(vec2f(dpdx(cell.x), dpdy(cell.x))), length(vec2f(dpdx(cell.y), dpdy(cell.y))));
    let slope = length(vec2f(dpdx(in.ground.x), dpdy(in.ground.x)));
    var color = vec3f(0.29, 0.29, 0.28);
    if scene.look.w > 0.0 && in.ground.y > 0.5 {
        // Beyond the terrain there is only the plane.
        color = mix(relief(in.ground.x), color, smoothstep(scene.edge.y * 0.98, scene.edge.y, length(in.world.xy)));
    }
    if in.slots.x >= 0 {
        color = over(image(in.uv01.xy, dx01.xy, dy01.xy, in.slots.x) * in.cover.x, color);
    }
    if in.slots.y >= 0 {
        color = over(image(in.uv01.zw, dx01.zw, dy01.zw, in.slots.y) * in.cover.y, color);
    }
    if in.slots.z >= 0 {
        color = over(image(in.uv23.xy, dx23.xy, dy23.xy, in.slots.z) * in.cover.z, color);
    }
    if in.slots.w >= 0 {
        color = over(image(in.uv23.zw, dx23.zw, dy23.zw, in.slots.w) * in.cover.w, color);
    }
    if scene.overlay.z > 0.0 && in.ground.y > 0.5 && length(in.world.xy) < scene.edge.y - scene.edge.z {
        color = mix(color, relief_color(in.ground.x, scene.overlay.x, scene.overlay.y), scene.overlay.z);
    }
    // Light from the north-west, as on hill-shaded maps; flat ground keeps its colors.
    let sun = normalize(vec3f(-1.0, 1.0, 1.4));
    let light = dot(normalize(in.normal), sun) / sun.z;
    color *= clamp(0.55 + 0.45 * light, 0.35, 1.3);
    // The lines end where the terrain eases into the plane: that slope isn't the ground's.
    let inside = 1.0 - smoothstep(scene.edge.y - scene.edge.z, scene.edge.y, length(in.world.xy));
    let px = scene.relief.z;
    if scene.look.z > 0.0 && slope > 1e-6 {
        let major = contour(in.ground.x, slope, scene.look.z * 5.0, 0.9 * px) * 0.85;
        let minor = contour(in.ground.x, slope, scene.look.z, 0.5 * px) * 0.55;
        color = mix(color, vec3f(48.0, 32.0, 18.0) / 255.0, max(major, minor) * inside * in.ground.y);
    }
    if scene.look.y > 0.0 {
        let minor = vec2f(grid_lines(cell * 5.0, cell_px * 5.0, 1.1 * px), grid_lines(cell * 5.0, cell_px * 5.0, 0.5 * px)) * 0.7;
        let major = vec2f(grid_lines(cell, cell_px, 1.7 * px), grid_lines(cell, cell_px, 0.8 * px)) * 0.9;
        let lines = max(minor, major) * inside;
        color = mix(color, vec3f(0.0), lines.x * 0.3);
        color = mix(color, vec3f(1.0), lines.y);
    }
    // The edge of the terrain goes over into the sky: by its place, not by how far the camera is,
    // or zooming out would haze all of it.
    return vec4f(mix(color, scene.horizon.rgb, smoothstep(scene.edge.w, scene.edge.y, length(in.world.xy))), 1.0);
}

struct SkyOut {
    @builtin(position) pos: vec4f,
    // Half heights.
    @location(0) at: vec2f,
}

@vertex
fn sky_vs(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = vec2f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    return SkyOut(vec4f(p, 0.0, 1.0), vec2f(p.x * scene.misc.x / scene.misc.y, p.y));
}

@fragment
fn sky_fs(in: SkyOut) -> @location(0) vec4f {
    let up = in.at.x * sin(scene.overlay.w) + in.at.y * cos(scene.overlay.w);
    return vec4f(sky(up - scene.misc.w), 1.0);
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
    // how much larger the units of a point's height are (line.rs, TALL)
    tall: f32,
}
@group(1) @binding(0) var<uniform> line: Line;

struct LineOut {
    // the depths of two draws are compared
    @invariant @builtin(position) pos: vec4f,
    @location(0) q: vec2f,
    @location(1) @interpolate(flat) len: f32,
    @location(2) @interpolate(flat) before: vec2f,
    @location(3) @interpolate(flat) after: vec2f,
}

fn line_point(p: vec2i) -> vec2f {
    return (between(p, line.center) - line.rest) * vec2f(1.0, line.tall);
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

// Behind the terrain it is still seen, faintly.
@fragment
fn line_behind_fs(in: LineOut) -> @location(0) vec4f {
    return line.color * coverage(in.q, in.len, in.before, in.after, line.half_width) * 0.35;
}

// Of a see-through line first what it covers whole, each pixel once, then its edges around that.
@fragment
fn line_core_fs(in: LineOut) -> @location(0) vec4f {
    if !is_core(in.q, in.len, line.half_width) {
        discard;
    }
    return line.color;
}

// Straight lines of their own, made anew each frame: from a vehicle down to the ground, along its
// heading, …
struct RayOut {
    // the depths of two draws are compared
    @invariant @builtin(position) pos: vec4f,
    @location(0) q: vec2f,
    @location(1) @interpolate(flat) len: f32,
    @location(2) @interpolate(flat) half_width: f32,
    @location(3) @interpolate(flat) color: vec4f,
}

// `a`: from, and half its width, px.
@vertex
fn ray_vs(@builtin(vertex_index) i: u32, @location(0) a: vec4f, @location(1) b: vec4f, @location(2) color: vec4f) -> RayOut {
    let ca = scene.view_proj * vec4f(a.xyz, 1.0);
    let cb = scene.view_proj * vec4f(b.xyz, 1.0);
    if ca.w < NEAR && cb.w < NEAR {
        return RayOut(vec4f(0.0, 0.0, -1.0, 1.0), vec2f(0.0), 0.0, 0.0, vec4f(0.0));
    }
    let pa = in_front(ca, cb);
    let pb = in_front(cb, ca);
    let sa = line_px(pa);
    let sb = line_px(pb);
    let w = widen(i, sa, sb, sa, sb, a.w, length(scene.misc.xy));
    let t = clamp(w.q.x / max(w.len, 1e-6), 0.0, 1.0);
    return RayOut(vec4f(w.pos / scene.misc.xy, mix(pa.z / pa.w, pb.z / pb.w, t), 1.0), w.q, w.len, a.w, color);
}

@fragment
fn ray_fs(in: RayOut) -> @location(0) vec4f {
    return in.color * coverage(in.q, in.len, vec2f(0.0), vec2f(0.0), in.half_width);
}

@fragment
fn ray_behind_fs(in: RayOut) -> @location(0) vec4f {
    return in.color * coverage(in.q, in.len, vec2f(0.0), vec2f(0.0), in.half_width) * 0.35;
}

// Vehicles: the model of their class (vehicle_models.rs), x forward, y right, z down, 1 long.
struct VehicleOut {
    @builtin(position) pos: vec4f,
    @location(0) color: vec3f,
}

@vertex
fn vehicle_vs(
    @location(0) at: vec4f, @location(1) right: vec4f, @location(2) ahead: vec4f, @location(3) tint: vec4f,
    @location(4) corner: vec3f, @location(5) normal: vec3f, @location(6) color: vec3f,
) -> VehicleOut {
    let up = cross(right.xyz, ahead.xyz);
    let world = at.xyz + (ahead.xyz * corner.x + right.xyz * corner.y - up * corner.z) * at.w;
    // From above, a little from the north-east; either side of a face may be seen.
    let light = normalize(vec3f(0.3, 0.35, 1.0));
    let lit = 0.45 + 0.55 * abs(dot(ahead.xyz * normal.x + right.xyz * normal.y - up * normal.z, light));
    return VehicleOut(scene.view_proj * vec4f(world, 1.0), mix(color, tint.rgb, tint.a) * lit);
}

@fragment
fn vehicle_fs(in: VehicleOut) -> @location(0) vec4f {
    return vec4f(in.color, 1.0);
}

// Behind the terrain it is still seen, faintly.
@fragment
fn vehicle_behind_fs(in: VehicleOut) -> @location(0) vec4f {
    return vec4f(in.color, 1.0) * 0.35;
}
