// Point lights and the key light's shadow map, shared by the world and the
// characters. (Concatenated after common.wgsl.)

struct Light {
    pos: vec4<f32>,   // xyz, radius
    color: vec4<f32>, // rgb, -
};
const MAX_LIGHTS: u32 = 48u;

@group(0) @binding(1) var<uniform> lights: array<Light, MAX_LIGHTS>;
@group(0) @binding(2) var shadow_tex: texture_depth_2d;
@group(0) @binding(3) var shadow_samp: sampler_comparison;

fn shadow_at(world: vec3<f32>, n: vec3<f32>) -> f32 {
    let p = g.light_vp * vec4<f32>(world + n * 0.06, 1.0);
    let uv = p.xy * vec2<f32>(0.5, -0.5) + 0.5;
    let texel = 1.0 / vec2<f32>(textureDimensions(shadow_tex));
    var sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            sum += textureSampleCompareLevel(shadow_tex, shadow_samp,
                uv + vec2<f32>(f32(x), f32(y)) * texel * 1.3, p.z - 0.0012);
        }
    }
    let inside = step(0.0, uv.x) * step(uv.x, 1.0) * step(0.0, uv.y) * step(uv.y, 1.0) * step(p.z, 1.0);
    return mix(1.0, sum / 9.0, inside);
}
