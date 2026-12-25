// What the 2D and 3D maps' lines share. A line is drawn one quad per segment, each with its two
// neighbors: a pixel belongs to the nearest of them, so segments meet without gaps, spikes or
// doubled edges, round on the outside.

// A point between two pieces of a line (line.rs, NOWHERE).
fn nowhere(p: vec2i) -> bool {
    return p.y == -2147483647 - 1;
}

// From q to p, in line units: the short way round the world, exact however far from its middle.
fn between(p: vec2i, q: vec2i) -> vec2f {
    let y = f32(p.y) - f32(q.y);
    return vec2f(f32(p.x - q.x), select(f32(p.y - q.y), y, abs(y) > 2.0e9));
}

// `own`, on the side of the world where the line comes to it from `a`.
fn follow(own: vec2f, a: vec2f, step: vec2f) -> vec2f {
    let x = a.x + step.x;
    return vec2f(select(own.x, x, abs(own.x - x) > 2.0e9), own.y);
}

struct Wide {
    // px from the view's center
    pos: vec2f,
    // the same along and across the segment, from its start
    q: vec2f,
    len: f32,
    // the points before it (from its start) and after it (from its end), along and across it
    before: vec2f,
    after: vec2f,
}

// A corner of the quad around a-b, no longer than what is within `reach` of the view's center.
fn widen(i: u32, a: vec2f, b: vec2f, before: vec2f, after: vec2f, half_width: f32, reach: f32) -> Wide {
    let d = b - a;
    let len = length(d);
    let dir = select(vec2f(1.0, 0.0), d / max(len, 1e-6), len > 1e-6);
    let side = vec2f(-dir.y, dir.x);
    let r = half_width + 1.0;
    let middle = -dot(a, dir);
    let head = max(-r, middle - reach);
    let tail = max(head, min(len + r, middle + reach));
    let q = vec2f(select(head, tail, (i & 1u) == 1u), select(-r, r, (i >> 1u) == 1u));
    let pos = dir * (q.x - middle) + side * (dot(a, side) + q.y);
    let u = before - a;
    let v = after - b;
    return Wide(pos, q, len, vec2f(dot(u, dir), dot(u, side)), vec2f(dot(v, dir), dot(v, side)));
}

fn to_segment(q: vec2f, end: vec2f) -> f32 {
    return length(q - end * clamp(dot(q, end) / max(dot(end, end), 1e-9), 0.0, 1.0));
}

fn to_own(q: vec2f, len: f32) -> f32 {
    return length(vec2f(q.x - clamp(q.x, 0.0, len), q.y));
}

// How much of the pixel the line covers there, 0 where a neighbor draws it.
fn coverage(q: vec2f, len: f32, before: vec2f, after: vec2f, half_width: f32) -> f32 {
    // Shorter ones (px, squared) can't be told apart.
    let least = 0.0025;
    let own = to_own(q, len);
    let long = len * len > least;
    // As near to both: the first one's.
    let first = long && dot(before, before) > least && to_segment(q, before) <= own + 1.0e-3;
    let next = long && dot(after, after) > least && to_segment(q - vec2f(len, 0.0), after) < own - 1.1e-3;
    return select(clamp(half_width + 0.5 - own, 0.0, 1.0), 0.0, first || next);
}

fn is_core(q: vec2f, len: f32, half_width: f32) -> bool {
    return half_width - 0.5 >= to_own(q, len);
}
