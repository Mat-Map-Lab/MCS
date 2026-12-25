// Positions are physical pixels from the view's center, y down.

struct TileView { half_size: vec2f }
@group(0) @binding(0) var<uniform> view: TileView;
@group(0) @binding(1) var tiles: texture_2d_array<f32>;
@group(0) @binding(2) var tile_sampler: sampler;

struct TileOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) slot: u32,
}

@vertex
fn tile_vs(@builtin(vertex_index) i: u32, @location(0) rect: vec4f, @location(1) uv: vec4f, @location(2) slot: u32) -> TileOut {
    let c = vec2f(f32(i & 1u), f32(i >> 1u));
    let p = mix(rect.xy, rect.zw, c) / view.half_size;
    return TileOut(vec4f(p.x, -p.y, 0.0, 1.0), mix(uv.xy, uv.zw, c), slot);
}

@fragment
fn tile_fs(in: TileOut) -> @location(0) vec4f {
    return textureSampleLevel(tiles, tile_sampler, in.uv, in.slot, 0.0);
}

// A line: one instance per segment (line.wgsl), its points read from the line's buffer and widened
// here. Nothing is computed per point on the CPU when the map moves.
struct LineView {
    color: vec4f,
    // the view's center in line units: whole, and the rest
    center: vec2i,
    rest: vec2f,
    half_size: vec2f,
    // px per line unit
    scale: f32,
    half_width: f32,
}
@group(0) @binding(0) var<uniform> line: LineView;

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

@vertex
fn line_vs(@builtin(vertex_index) i: u32, @location(0) before: vec2i, @location(1) a: vec2i, @location(2) b: vec2i, @location(3) after: vec2i) -> LineOut {
    if nowhere(a) || nowhere(b) {
        return LineOut(vec4f(0.0, 0.0, -1.0, 1.0), vec2f(0.0), 0.0, vec2f(0.0), vec2f(0.0));
    }
    let pa = line_point(a);
    let pb = follow(line_point(b), pa, between(b, a));
    let p0 = select(follow(line_point(before), pa, between(before, a)), pa, nowhere(before));
    let p3 = select(follow(line_point(after), pb, between(after, b)), pb, nowhere(after));
    let k = line.scale;
    let w = widen(i, pa * k, pb * k, p0 * k, p3 * k, line.half_width, length(line.half_size));
    let px = w.pos / line.half_size;
    return LineOut(vec4f(px.x, -px.y, 0.0, 1.0), w.q, w.len, w.before, w.after);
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
