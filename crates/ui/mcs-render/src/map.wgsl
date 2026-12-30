// Positions are physical pixels from the view's center, y down.

struct TileView {
    half_size: vec2f,
    // the Terrain overlay's lowest and highest ground (m), and how much it covers
    relief: vec2f,
    relief_opacity: f32,
    // WebGL2 takes only multiples of 16 bytes
    pad: vec2f,
    // of a globe (globe.wgsl)
    globe: vec4f,
}
@group(0) @binding(0) var<uniform> view: TileView;
@group(0) @binding(1) var tiles: texture_2d_array<f32>;
@group(0) @binding(2) var tile_sampler: sampler;

struct TileOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) slot: u32,
    @location(2) @interpolate(flat) opacity: f32,
}

@vertex
fn tile_vs(@builtin(vertex_index) i: u32, @location(0) rect: vec4f, @location(1) uv: vec4f, @location(2) slot: u32, @location(3) opacity: f32) -> TileOut {
    let c = vec2f(f32(i & 1u), f32(i >> 1u));
    let p = mix(rect.xy, rect.zw, c) / view.half_size;
    return TileOut(vec4f(p.x, -p.y, 0.0, 1.0), mix(uv.xy, uv.zw, c), slot, opacity);
}

@fragment
fn tile_fs(in: TileOut) -> @location(0) vec4f {
    return textureSampleLevel(tiles, tile_sampler, in.uv, in.slot, 0.0) * in.opacity;
}

// The Terrain overlay (terrainOverlay.ts): tiles of heights, colored and shaded here, so another
// scale costs nothing. Their `opacity` is how many meters a texel is wide.
const NO_GROUND = -11000.0;

fn height(p: vec2i, slot: u32) -> f32 {
    let c = textureLoad(tiles, clamp(p, vec2i(0), vec2i(255)), slot, 0).rgb;
    return dot(c, vec3f(65280.0, 255.0, 255.0 / 256.0)) - 32768.0;
}

// How the ground rises to the east and north at a texel, m per 2 texels; level beside a gap.
fn rise(p: vec2i, slot: u32) -> vec2f {
    let e = height(p + vec2i(1, 0), slot);
    let w = height(p - vec2i(1, 0), slot);
    let n = height(p - vec2i(0, 1), slot);
    let s = height(p + vec2i(0, 1), slot);
    return select(vec2f(e - w, n - s), vec2f(0.0), min(min(e, w), min(n, s)) < NO_GROUND);
}

@fragment
fn relief_fs(in: TileOut) -> @location(0) vec4f {
    let p = in.uv * 256.0 - 0.5;
    let i = vec2i(floor(p));
    let f = p - floor(p);
    let h = vec4f(height(i, in.slot), height(i + vec2i(1, 0), in.slot), height(i + vec2i(0, 1), in.slot), height(i + vec2i(1, 1), in.slot));
    if min(min(h.x, h.y), min(h.z, h.w)) < NO_GROUND {
        discard;
    }
    let ground = mix(mix(h.x, h.y, f.x), mix(h.z, h.w, f.x), f.y);
    // A texel in from the edge, where both neighbors are in this tile.
    let g = clamp(i, vec2i(1), vec2i(253));
    let slope = mix(mix(rise(g, in.slot), rise(g + vec2i(1, 0), in.slot), f.x), mix(rise(g + vec2i(0, 1), in.slot), rise(g + vec2i(1, 1), in.slot), f.x), f.y);
    // Light from the north-northwest; further out slopes are flattened by the coarse heights, so
    // they count for more (the texel's width, in `opacity`, has that in it).
    let sun = vec3f(-0.4226, 0.9063, 1.0);
    let normal = normalize(vec3f(-slope / (2.0 * in.opacity), 1.0));
    let light = dot(normal, sun) - 1.0;
    let shadow = clamp(-light, 0.0, 1.0) * 0.7 * view.relief_opacity;
    let bright = clamp(light * 2.0, 0.0, 1.0) * 0.4 * view.relief_opacity;
    var c = vec4f(relief_color(ground, view.relief.x, view.relief.y), 1.0) * view.relief_opacity;
    c = vec4f(0.0, 0.0, 0.0, shadow) + c * (1.0 - shadow);
    return vec4f(bright) + c * (1.0 - bright);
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
    globe: vec4f,
    // how much larger the units of a point's height are (line.rs, TALL)
    tall: f32,
    // px to the side: another copy of the world
    shift: f32,
}
@group(0) @binding(0) var<uniform> line: LineView;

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
    let s = vec2f(line.shift, 0.0);
    let w = widen(i, pa * k + s, pb * k + s, p0 * k + s, p3 * k + s, line.half_width, length(line.half_size));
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
