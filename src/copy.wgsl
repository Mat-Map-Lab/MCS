// The finished 3D picture into egui's pass, pixel for pixel.
@group(0) @binding(0) var picture: texture_2d<f32>;

struct CopyOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn copy_vs(@builtin(vertex_index) i: u32) -> CopyOut {
    let c = vec2f(f32(i32(i & 1u) * 2), f32(i32(i >> 1u) * 2));
    return CopyOut(vec4f(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0), c);
}

@fragment
fn copy_fs(in: CopyOut) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(picture));
    return textureLoad(picture, clamp(vec2i(in.uv * vec2f(size)), vec2i(0), size - 1), 0);
}
