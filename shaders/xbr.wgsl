// Hyllian's xBR-lv2 Shader, ported to WGSL for retro-render.
//
// Copyright (C) 2011-2022 Hyllian - sergiogdb@gmail.com
//
// Permission is hereby granted, free of charge, to any person obtaining a
// copy of this software and associated documentation files (the
// "Software"), to deal in the Software without restriction, including
// without limitation the rights to use, copy, modify, merge, publish,
// distribute, sublicense, and/or sell copies of the Software, and to permit
// persons to whom the Software is furnished to do so, subject to the
// following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
// THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
// FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
// DEALINGS IN THE SOFTWARE.
//
// Incorporates some of the ideas from SABR shader. Thanks to Joshua Street.
//
// Port: standalone version, corner detection C, anti-aliased blending, drawn
// straight into the viewport at any scale. Source colours are read gamma
// encoded, as by the original.

struct Params {
    // x, y, width, height of the image, in target pixels
    rect: vec4<f32>,
    // xy: source size; z: 1 when the target is sRGB
    source: vec4<f32>,
};

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var unused: texture_2d<f32>;
@group(0) @binding(2) var<uniform> params: Params;

const XBR_EQ_THRESHOLD: f32 = 0.32;
const XBR_LV2_COEFFICIENT: f32 = 0.30;
const LV2_CF: f32 = XBR_LV2_COEFFICIENT + 2.0;

const Ao = vec4<f32>(1.0, -1.0, -1.0, 1.0);
const Bo = vec4<f32>(1.0, 1.0, -1.0, -1.0);
const Co = vec4<f32>(1.5, 0.5, -0.5, 0.5);
const Ax = vec4<f32>(1.0, -1.0, -1.0, 1.0);
const Bx = vec4<f32>(0.5, 2.0, -0.5, -2.0);
const Cx = vec4<f32>(1.0, 1.0, -0.5, 0.0);
const Ay = vec4<f32>(1.0, -1.0, -1.0, 1.0);
const By = vec4<f32>(2.0, 0.5, -2.0, -0.5);
const Cy = vec4<f32>(2.0, 0.0, -1.0, 0.5);
const Ci = vec4<f32>(0.25, 0.25, 0.25, 0.25);

const V2F = vec3<f32>(65536.0, 256.0, 1.0);
const Y = vec3<f32>(0.2627, 0.6780, 0.0593);

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let x = f32((vertex << 1u) & 2u);
    let y = f32(vertex & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn px(p: vec2<i32>) -> vec3<f32> {
    let size = vec2<i32>(textureDimensions(image));
    return textureLoad(image, clamp(p, vec2<i32>(0), size - 1), 0).rgb;
}

fn lte(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return step(a, b);
}

fn lt(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return select(vec4<f32>(0.0), vec4<f32>(1.0), a < b);
}

fn not4(a: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(1.0) - a;
}

fn diff(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return select(vec4<f32>(0.0), vec4<f32>(1.0), a != b);
}

fn dist(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return dot(abs(a - b), Y);
}

fn dist4(a: mat4x3<f32>, b: mat4x3<f32>) -> vec4<f32> {
    return vec4<f32>(dist(a[0], b[0]), dist(a[1], b[1]), dist(a[2], b[2]), dist(a[3], b[3]));
}

fn eq(a: mat4x3<f32>, b: mat4x3<f32>) -> vec4<f32> {
    return step(dist4(a, b), vec4<f32>(XBR_EQ_THRESHOLD));
}

fn neq(a: mat4x3<f32>, b: mat4x3<f32>) -> vec4<f32> {
    return vec4<f32>(1.0) - eq(a, b);
}

fn weighted_distance(
    a: mat4x3<f32>, b: mat4x3<f32>, c: mat4x3<f32>, d: mat4x3<f32>,
    e: mat4x3<f32>, f: mat4x3<f32>, g: mat4x3<f32>, h: mat4x3<f32>,
) -> vec4<f32> {
    return dist4(a, b) + dist4(a, c) + dist4(d, e) + dist4(d, f) + 4.0 * dist4(g, h);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

@fragment
fn fs_xbr(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = (position.xy - params.rect.xy) / params.rect.zw;
    if any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0)) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let texel = uv * params.source.xy;
    let fp = fract(texel);
    let p = vec2<i32>(floor(texel));
    let aa_factor = 2.0 * params.source.x / params.rect.z;

    //    A1 B1 C1
    // A0  A  B  C C4
    // D0  D  E  F F4
    // G0  G  H  I I4
    //    G5 H5 I5
    let A1 = px(p + vec2<i32>(-1, -2));
    let B1 = px(p + vec2<i32>(0, -2));
    let C1 = px(p + vec2<i32>(1, -2));
    let A = px(p + vec2<i32>(-1, -1));
    let B = px(p + vec2<i32>(0, -1));
    let C = px(p + vec2<i32>(1, -1));
    let D = px(p + vec2<i32>(-1, 0));
    let E = px(p);
    let F = px(p + vec2<i32>(1, 0));
    let G = px(p + vec2<i32>(-1, 1));
    let H = px(p + vec2<i32>(0, 1));
    let I = px(p + vec2<i32>(1, 1));
    let G5 = px(p + vec2<i32>(-1, 2));
    let H5 = px(p + vec2<i32>(0, 2));
    let I5 = px(p + vec2<i32>(1, 2));
    let A0 = px(p + vec2<i32>(-2, -1));
    let D0 = px(p + vec2<i32>(-2, 0));
    let G0 = px(p + vec2<i32>(-2, 1));
    let C4 = px(p + vec2<i32>(2, -1));
    let F4 = px(p + vec2<i32>(2, 0));
    let I4 = px(p + vec2<i32>(2, 1));

    let b = mat4x3<f32>(B, D, H, F);
    let c = mat4x3<f32>(C, A, G, I);
    let d = mat4x3<f32>(D, H, F, B);
    let e = mat4x3<f32>(E, E, E, E);
    let f = mat4x3<f32>(F, B, D, H);
    let g = mat4x3<f32>(G, I, C, A);
    let h = mat4x3<f32>(H, F, B, D);
    let i = mat4x3<f32>(I, C, A, G);

    let i4 = mat4x3<f32>(I4, C1, A0, G5);
    let i5 = mat4x3<f32>(I5, C4, A1, G0);
    let h5 = mat4x3<f32>(H5, F4, B1, D0);
    let f4 = mat4x3<f32>(F4, B1, D0, H5);

    let b_ = V2F * b;
    let c_ = V2F * c;
    let d_ = b_.yzwx;
    let e_ = V2F * e;
    let f_ = b_.wxyz;
    let g_ = c_.zwxy;
    let h_ = b_.zwxy;

    // These inequations define the line below which interpolation occurs.
    let fx = Ao * fp.y + Bo * fp.x;
    let fx_l = Ax * fp.y + Bx * fp.x;
    let fx_u = Ay * fp.y + By * fp.x;

    let irlv0 = diff(e_, f_) * diff(e_, h_);
    let irlv1 = saturate(irlv0 * (neq(f, b) * neq(f, c) + neq(h, d) * neq(h, g)
        + eq(e, i) * (neq(f, f4) * neq(f, i4) + neq(h, h5) * neq(h, i5)) + eq(e, g) + eq(e, c)));

    let irlv2l = diff(e_, g_) * diff(d_, g_);
    let irlv2u = diff(e_, c_) * diff(b_, c_);

    let delta = vec4<f32>(aa_factor);
    let deltaL = vec4<f32>(0.5, 1.0, 0.5, 1.0) * aa_factor;
    let deltaU = deltaL.yxwz;

    var fx45i = saturate(0.5 + (fx - Co - Ci) / delta);
    var fx45 = saturate(0.5 + (fx - Co) / delta);
    var fx30 = saturate(0.5 + (fx_l - Cx) / deltaL);
    var fx60 = saturate(0.5 + (fx_u - Cy) / deltaU);

    let wd1 = weighted_distance(e, c, g, i, h5, f4, h, f);
    let wd2 = weighted_distance(h, d, i5, f, i4, b, e, i);

    let d_fg = dist4(f, g);
    let d_hc = dist4(h, c);

    let edri = lte(wd1, wd2) * irlv0;
    let edr = lt(wd1, wd2) * irlv1 * not4(edri.yzwx * edri.wxyz);
    let edr_l = lte(LV2_CF * d_fg, d_hc) * irlv2l * edr * (not4(edri.yzwx) * eq(e, c));
    let edr_u = lte(LV2_CF * d_hc, d_fg) * irlv2u * edr * (not4(edri.wxyz) * eq(e, g));

    fx45i = edri * fx45i;
    fx45 = edr * fx45;
    fx30 = edr_l * fx30;
    fx60 = edr_u * fx60;

    let pxs = lte(dist4(e, f), dist4(e, h));

    let maximos = max(max(fx30, fx60), max(fx45, fx45i));

    var res1 = mix(E, mix(H, F, pxs.x), maximos.x);
    var res2 = mix(E, mix(B, D, pxs.z), maximos.z);
    let res1a = mix(res1, res2, step(dist(E, res1), dist(E, res2)));

    res1 = mix(E, mix(F, B, pxs.y), maximos.y);
    res2 = mix(E, mix(D, H, pxs.w), maximos.w);
    let res1b = mix(res1, res2, step(dist(E, res1), dist(E, res2)));

    var res = mix(res1a, res1b, step(dist(E, res1a), dist(E, res1b)));
    if params.source.z > 0.5 {
        res = srgb_to_linear(res);
    }
    return vec4<f32>(res, 1.0);
}
