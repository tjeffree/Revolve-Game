// Bloom pyramid and final composite. Standalone (no common.wgsl).

struct Post {
    vignette: f32,
    aberration: f32,
    damage: f32,
    fade: f32,
    bloom: f32,
    time: f32,
    desaturate: f32,
    encode_srgb: f32, // 1 when the target is not an sRGB view
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var bloom_tex: texture_2d<f32>;
@group(0) @binding(3) var<uniform> post: Post;

struct FsIn {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FsIn {
    var o: FsIn;
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    o.clip = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}

fn tap(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(src, samp, uv, 0.0).rgb;
}

// First downsample: soft-knee threshold with Karis weighting so single hot
// pixels don't strobe.
@fragment
fn fs_prefilter(in: FsIn) -> @location(0) vec4<f32> {
    let px = 1.0 / vec2<f32>(textureDimensions(src));
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var y = -1; y <= 1; y += 2) {
        for (var x = -1; x <= 1; x += 2) {
            let c = min(tap(in.uv + vec2<f32>(f32(x), f32(y)) * px), vec3<f32>(24.0));
            let l = max(c.r, max(c.g, c.b));
            let knee = clamp(l - 0.55, 0.0, 0.9);
            let k = max(knee * knee / 1.8, l - 1.0) / max(l, 1e-4);
            let w = 1.0 / (1.0 + l);
            sum += c * k * w;
            weight += w;
        }
    }
    return vec4<f32>(sum / weight, 1.0);
}

@fragment
fn fs_down(in: FsIn) -> @location(0) vec4<f32> {
    let px = 1.0 / vec2<f32>(textureDimensions(src));
    var c = tap(in.uv) * 4.0;
    c += tap(in.uv + px * vec2<f32>(-1.0, -1.0)) + tap(in.uv + px * vec2<f32>(1.0, -1.0));
    c += tap(in.uv + px * vec2<f32>(-1.0, 1.0)) + tap(in.uv + px * vec2<f32>(1.0, 1.0));
    return vec4<f32>(c / 8.0, 1.0);
}

@fragment
fn fs_up(in: FsIn) -> @location(0) vec4<f32> {
    let px = 1.0 / vec2<f32>(textureDimensions(src));
    var c = tap(in.uv) * 4.0;
    c += (tap(in.uv + px * vec2<f32>(-1.0, 0.0)) + tap(in.uv + px * vec2<f32>(1.0, 0.0))
        + tap(in.uv + px * vec2<f32>(0.0, -1.0)) + tap(in.uv + px * vec2<f32>(0.0, 1.0))) * 2.0;
    c += tap(in.uv + px * vec2<f32>(-1.0, -1.0)) + tap(in.uv + px * vec2<f32>(1.0, -1.0));
    c += tap(in.uv + px * vec2<f32>(-1.0, 1.0)) + tap(in.uv + px * vec2<f32>(1.0, 1.0));
    return vec4<f32>(c / 16.0, 1.0);
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn grain(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(12.9898, 78.233)) + post.time * 7.13) * 43758.5453);
}

@fragment
fn fs_composite(in: FsIn) -> @location(0) vec4<f32> {
    let c = in.uv - 0.5;
    let r2 = dot(c, c);
    let ab = c * r2 * post.aberration;
    var col: vec3<f32>;
    col.r = tap(in.uv - ab).r;
    col.g = tap(in.uv).g;
    col.b = tap(in.uv + ab).b;
    col += textureSampleLevel(bloom_tex, samp, in.uv, 0.0).rgb * post.bloom;
    col = aces(col * 1.12);
    let lum = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
    col = mix(col, vec3<f32>(lum) * vec3<f32>(0.86, 0.92, 1.06), post.desaturate);
    col *= 1.0 - post.vignette * smoothstep(0.12, 0.62, r2);
    // Red at the edges only: the middle is where whatever hit you is.
    col = mix(col, vec3<f32>(0.55, 0.02, 0.01), post.damage * smoothstep(0.16, 0.62, r2));
    col += (grain(in.clip.xy) - 0.5) * 0.022 * sqrt(col);
    col = max(col, vec3<f32>(0.0)) * (1.0 - post.fade);
    if (post.encode_srgb > 0.5) {
        col = select(1.055 * pow(col, vec3<f32>(1.0 / 2.4)) - 0.055, col * 12.92, col <= vec3<f32>(0.0031308));
    }
    return vec4<f32>(col, 1.0);
}
