// Draws an indexed-color image: palette lookup and nearest-neighbor scaling.
//
// A single triangle covers the whole target. The image rectangle (in target pixels)
// comes from the scaling mode; pixels outside it are black.

struct Params {
    // x, y, width, height of the image, in target pixels
    rect: vec4<f32>,
};

@group(0) @binding(0) var indices: texture_2d<u32>;
@group(0) @binding(1) var palette: texture_2d<f32>;
@group(0) @binding(2) var<uniform> params: Params;

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    // (-1, 1), (3, 1), (-1, -3): one triangle larger than the screen
    let x = f32((vertex << 1u) & 2u);
    let y = f32(vertex & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = (position.xy - params.rect.xy) / params.rect.zw;
    if any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0)) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let size = vec2<f32>(textureDimensions(indices));
    let texel = vec2<i32>(floor(uv * size));
    let index = textureLoad(indices, texel, 0).r;
    return textureLoad(palette, vec2<i32>(i32(index), 0), 0);
}
