// UI overlay: every element is one instanced quad evaluated as a signed
// distance field, so iron frames, gears and gauges stay crisp at any scale.

struct Screen { size: vec2<f32>, time: f32, encode_srgb: f32 };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

const K_PANEL: u32 = 0u;
const K_GLYPH: u32 = 1u;
const K_RING: u32 = 2u;
const K_GEAR: u32 = 3u;
const K_DIAMOND: u32 = 4u;
const K_GLOW: u32 = 5u;
const K_LINE: u32 = 6u;

struct Inst {
    @location(0) rect: vec4<f32>,    // centre x/y, half w/h (pixels)
    @location(1) color_a: vec4<f32>, // top
    @location(2) color_b: vec4<f32>, // bottom
    @location(3) border: vec4<f32>,
    @location(4) params: vec4<f32>,  // corner, border width, rotation, extra
    @location(5) uv: vec4<f32>,      // glyph uv rect, or shape parameters
    @location(6) kind: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) half: vec2<f32>,
    @location(2) @interpolate(flat) color_a: vec4<f32>,
    @location(3) @interpolate(flat) color_b: vec4<f32>,
    @location(4) @interpolate(flat) border: vec4<f32>,
    @location(5) @interpolate(flat) params: vec4<f32>,
    @location(6) @interpolate(flat) shape: vec4<f32>,
    @location(7) uv: vec2<f32>,
    @location(8) @interpolate(flat) kind: u32,
};

@vertex
fn vs_ui(@builtin(vertex_index) vi: u32, i: Inst) -> VsOut {
    let q = vec2<f32>(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    let pad = select(1.5, 0.0, i.kind == K_GLYPH);
    let local = q * (i.rect.zw + pad);
    let c = cos(i.params.z);
    let s = sin(i.params.z);
    let px = i.rect.xy + vec2<f32>(local.x * c - local.y * s, local.x * s + local.y * c);
    var o: VsOut;
    o.clip = vec4<f32>(px.x / screen.size.x * 2.0 - 1.0, 1.0 - px.y / screen.size.y * 2.0, 0.0, 1.0);
    o.p = local;
    o.half = i.rect.zw;
    o.color_a = i.color_a;
    o.color_b = i.color_b;
    o.border = i.border;
    o.params = i.params;
    o.shape = i.uv;
    o.uv = mix(i.uv.xy, i.uv.zw, q * 0.5 + 0.5);
    o.kind = i.kind;
    return o;
}

// Box with 45 degree cut corners.
fn sd_chamfer(p: vec2<f32>, h: vec2<f32>, c: f32) -> f32 {
    let q = abs(p) - h;
    let box_d = max(q.x, q.y);
    let cut = (q.x + q.y + c) * 0.70710678;
    return max(box_d, cut);
}

fn cover(d: f32) -> f32 {
    return clamp(0.5 - d, 0.0, 1.0);
}

fn finish(c: vec4<f32>) -> vec4<f32> {
    var rgb = c.rgb;
    if (screen.encode_srgb > 0.5) {
        rgb = select(1.055 * pow(max(rgb, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055, rgb * 12.92, rgb <= vec3<f32>(0.0031308));
    }
    return vec4<f32>(rgb * c.a, c.a);
}

@fragment
fn fs_ui(in: VsOut) -> @location(0) vec4<f32> {
    let glyph = textureSampleLevel(atlas, samp, in.uv, 0.0).r;
    let v = clamp(in.p.y / max(in.half.y, 0.001) * 0.5 + 0.5, 0.0, 1.0);
    var fill = mix(in.color_a, in.color_b, v);

    switch in.kind {
        case K_GLYPH: {
            fill.a *= glyph;
            return finish(fill);
        }
        case K_PANEL: {
            let d = sd_chamfer(in.p, in.half, in.params.x);
            let bw = in.params.y;
            let inside = cover(d);
            if (bw <= 0.0) {
                fill.a *= inside;
                return finish(fill);
            }
            // Border with a lit upper edge, like filed iron.
            let edge = clamp(0.5 + d + bw, 0.0, 1.0);
            let lit = mix(1.25, 0.65, v);
            let mixed = mix(fill, vec4<f32>(in.border.rgb * lit, in.border.a), edge);
            return finish(vec4<f32>(mixed.rgb, mixed.a * inside));
        }
        case K_RING: {
            let r = length(in.p);
            let th = in.params.x;
            let d = abs(r - (in.half.x - th * 0.5)) - th * 0.5;
            var a = atan2(in.p.x, -in.p.y) - in.shape.x;
            a = a - 6.2831853 * floor(a / 6.2831853);
            let sweep = in.shape.y * 6.2831853;
            let arc = select(0.0, 1.0, a <= sweep || in.shape.y >= 0.9999);
            fill.a *= cover(d) * arc;
            return finish(fill);
        }
        case K_GEAR: {
            let r = length(in.p) / in.half.x;
            let a = atan2(in.p.y, in.p.x) / 6.2831853 * in.shape.x;
            let tooth = smoothstep(0.16, 0.24, abs(fract(a) - 0.5));
            let outer = mix(0.98, 0.84, tooth);
            let d_out = (r - outer) * in.half.x;
            let d_in = (in.shape.y - r) * in.half.x;
            fill.a *= cover(max(d_out, d_in));
            return finish(fill);
        }
        case K_DIAMOND: {
            let q = abs(in.p) / in.half;
            let scale = min(in.half.x, in.half.y) * 0.7071;
            let d = (q.x + q.y - 1.0) * scale;
            let edge = clamp(0.5 + d + in.params.y, 0.0, 1.0) * step(0.001, in.params.y);
            let mixed = mix(fill, in.border, edge);
            return finish(vec4<f32>(mixed.rgb, mixed.a * cover(d)));
        }
        case K_GLOW: {
            let q = in.p / in.half;
            let f = clamp(1.0 - dot(q, q), 0.0, 1.0);
            fill.a *= f * f;
            return finish(fill);
        }
        default: { // K_LINE: capsule along x
            let r = in.half.y;
            let x = max(abs(in.p.x) - (in.half.x - r), 0.0);
            fill.a *= cover(length(vec2<f32>(x, in.p.y)) - r);
            return finish(fill);
        }
    }
}
