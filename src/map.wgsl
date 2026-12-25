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

// A line: one instance per segment, its ends read from the point buffer (world units from the
// line's own origin), widened here. Nothing is computed per point on the CPU when the map moves.
struct LineView {
    color: vec4f,
    origin_px: vec2f,
    half_size: vec2f,
    scale: f32,
    half_width: f32,
}
@group(0) @binding(0) var<uniform> line: LineView;

struct LineOut {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) len: f32,
}

@vertex
fn line_vs(@builtin(vertex_index) i: u32, @location(0) a: vec2f, @location(1) b: vec2f) -> LineOut {
    let pa = a * line.scale + line.origin_px;
    let pb = b * line.scale + line.origin_px;
    let len = distance(pa, pb);
    let dir = select(vec2f(1.0, 0.0), (pb - pa) / max(len, 1e-6), len > 1e-6);
    let r = line.half_width + 1.0;
    let along = select(-r, len + r, (i & 1u) == 1u);
    let across = select(-r, r, (i >> 1u) == 1u);
    let px = (pa + dir * along + vec2f(-dir.y, dir.x) * across) / line.half_size;
    return LineOut(vec4f(px.x, -px.y, 0.0, 1.0), vec2f(along, across), len);
}

@fragment
fn line_fs(in: LineOut) -> @location(0) vec4f {
    let d = length(vec2f(in.p.x - clamp(in.p.x, 0.0, in.len), in.p.y));
    let a = clamp(line.half_width + 0.5 - d, 0.0, 1.0);
    return line.color * a;
}
