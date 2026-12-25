// Display filters working on the decoded RGB image (palette already
// applied). Written for retro-render, MIT OR Apache-2.0.
//
// A single triangle covers the whole target; the image rectangle comes from
// the scaling mode and pixels outside it are black.

struct Params {
    // x, y, width, height of the image, in target pixels
    rect: vec4<f32>,
    // xy: size of the source image in pixels
    source: vec4<f32>,
};

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;
@group(0) @binding(2) var<uniform> params: Params;

const BLACK = vec4<f32>(0.0, 0.0, 0.0, 1.0);

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let x = f32((vertex << 1u) & 2u);
    let y = f32(vertex & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn image_uv(position: vec2<f32>) -> vec2<f32> {
    return (position - params.rect.xy) / params.rect.zw;
}

fn outside(uv: vec2<f32>) -> bool {
    return any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0));
}

// Texel coordinates that stay on the source pixel inside and blend only
// across a band of one target pixel at its edges: sharp pixels without the
// uneven widths of nearest neighbour at non-integer scales.
fn sharp(texel: vec2<f32>) -> vec2<f32> {
    let scale = max(params.rect.zw / params.source.xy, vec2<f32>(1.0));
    let offset = fract(texel) - 0.5;
    let band = 0.5 - 0.5 / scale;
    let blended = (offset - clamp(offset, -band, band)) * scale;
    return floor(texel) + 0.5 + blended;
}

fn sample(texel: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(image, bilinear, texel / params.source.xy, 0.0).rgb;
}

@fragment
fn fs_sharp_bilinear(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = image_uv(position.xy);
    if outside(uv) {
        return BLACK;
    }
    return vec4<f32>(sample(sharp(uv * params.source.xy)), 1.0);
}

// Brightness across a source line: full in its middle, darker towards the
// gap between lines.
fn scanline(texel_y: f32, depth: f32) -> f32 {
    let distance = abs(fract(texel_y) - 0.5) * 2.0;
    return 1.0 - depth * distance * distance;
}

@fragment
fn fs_scanlines(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = image_uv(position.xy);
    if outside(uv) {
        return BLACK;
    }
    let texel = uv * params.source.xy;
    let colour = sample(vec2<f32>(sharp(texel).x, floor(texel.y) + 0.5));
    // Brighter lines make up for the dark gaps
    return vec4<f32>(min(colour * scanline(texel.y, 0.6) * 1.2, vec3<f32>(1.0)), 1.0);
}

@fragment
fn fs_crt(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    // Curved glass
    let centred = image_uv(position.xy) * 2.0 - 1.0;
    let curved = centred * (1.0 + centred.yx * centred.yx * vec2<f32>(0.03, 0.045));
    let uv = curved * 0.5 + 0.5;
    if outside(uv) {
        return BLACK;
    }
    let texel = uv * params.source.xy;
    // Beam spread horizontally, scanlines vertically
    let colour = sample(vec2<f32>(texel.x, floor(texel.y) + 0.5));
    var light = colour * scanline(texel.y, 0.5);
    // Aperture grille: red, green and blue columns of the target
    let column = u32(position.x) % 3u;
    var mask = vec3<f32>(0.82);
    mask[column] = 1.0;
    light = light * mask;
    // Darker corners
    let vignette = 1.0 - 0.18 * dot(centred, centred);
    return vec4<f32>(min(light * vignette * 1.35, vec3<f32>(1.0)), 1.0);
}
