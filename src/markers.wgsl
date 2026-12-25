// Round markers with a few characters in them: one instance each, all drawn at once.

struct View {
    // the set's origin (px from the view's center), half the view's size (px)
    origin: vec2f,
    half_size: vec2f,
    // the view's corner in the picture (px)
    corner: vec2f,
    // px per unit of `at`, px per point
    scale: f32,
    ppp: f32,
}
@group(0) @binding(0) var<uniform> view: View;
// One row of characters, each in a cell of this many px.
@group(1) @binding(0) var glyphs: texture_2d<f32>;
struct Cell { size: vec2i, advance: i32 }
@group(1) @binding(1) var<uniform> cell: Cell;

struct Out {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) r: vec4f,
    @location(2) @interpolate(flat) fill: vec4f,
    @location(3) @interpolate(flat) ring: vec4f,
    @location(4) @interpolate(flat) text_color: vec4f,
    @location(5) @interpolate(flat) text: vec2u,
    @location(6) @interpolate(flat) text_at: vec2i,
    @location(7) @interpolate(flat) half_long: f32,
}

fn length_of(text: vec2u) -> i32 {
    var n = 0;
    for (var i = 0u; i < 8u; i++) {
        if ((text[i / 4u] >> ((i % 4u) * 8u)) & 255u) != 0u { n++; }
    }
    return n;
}

// `size`: radius to the outside of the ring, the ring's width, the halo's radius, half the length
// of the straight part (a pill), in points.
@vertex
fn marker_vs(@builtin(vertex_index) i: u32, @location(0) at: vec2f, @location(1) size: vec4f, @location(2) fill: vec4f, @location(3) ring: vec4f, @location(4) text_color: vec4f, @location(5) text: vec2u) -> Out {
    let center = at * view.scale + view.origin;
    let s = size * view.ppp;
    let reach = vec2f(max(s.x, s.z) + s.w + 1.0, max(s.x, s.z) + 1.0);
    let p = (vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0) * reach;
    let q = (center + p) / view.half_size;
    let text_size = vec2f(f32(length_of(text) * cell.advance), f32(cell.size.y));
    // On whole pixels, as egui's text.
    let text_at = vec2i(round(view.corner + view.half_size + center - text_size / 2.0));
    return Out(vec4f(q.x, -q.y, 0.0, 1.0), p, s, fill, ring, text_color, text, text_at, s.w);
}

fn over(top: vec4f, below: vec4f) -> vec4f {
    return top + below * (1.0 - top.a);
}

@fragment
fn marker_fs(in: Out) -> @location(0) vec4f {
    let d = length(vec2f(max(abs(in.p.x) - in.half_long, 0.0), in.p.y));
    // Colors are premultiplied.
    var c = in.fill * clamp(in.r.x - in.r.y + 0.5 - d, 0.0, 1.0);
    c = over(in.ring * clamp(in.r.y / 2.0 + 0.5 - abs(d - in.r.x + in.r.y / 2.0), 0.0, 1.0), c);
    if in.r.z > 0.0 {
        c = over(in.ring * 0.6 * clamp(view.ppp / 2.0 + 0.5 - abs(d - in.r.z + view.ppp / 2.0), 0.0, 1.0), c);
    }
    let t = vec2i(in.pos.xy) - in.text_at;
    if t.x >= 0 && t.y >= 0 && t.y < cell.size.y {
        let n = u32(t.x / cell.advance);
        if n < 8u {
            let glyph = i32((in.text[n / 4u] >> ((n % 4u) * 8u)) & 255u);
            if glyph != 0 {
                let a = textureLoad(glyphs, vec2i((glyph - 1) * cell.size.x + t.x % cell.advance, t.y), 0).r;
                c = over(in.text_color * a, c);
            }
        }
    }
    return c;
}
