// Shared by every scene shader: frame globals, cylindrical projection, noise.
// Layout must match `Globals` in src/engine/renderer.rs.

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    cam_pos: vec4<f32>,   // xyz, time
    cam_cyl: vec4<f32>,   // theta, y, tower radius at y, distance from axis
    key_dir: vec4<f32>,   // toward the key light, intensity
    key_color: vec4<f32>, // rgb, point light count
    amb_up: vec4<f32>,    // rgb, lightning flash
    amb_down: vec4<f32>,  // rgb, -
    fog: vec4<f32>,       // rgb, density
    abyss: vec4<f32>,     // rgb, altitude of the rising hazard
    sky_top: vec4<f32>,   // rgb, star amount
    sky_low: vec4<f32>,   // rgb, storm amount
    stone_a: vec4<f32>,   // rgb, block columns around the tower
    stone_b: vec4<f32>,   // rgb, wetness
    metal: vec4<f32>,     // rgb, rust amount
    accent: vec4<f32>,    // rgb, -
    accent2: vec4<f32>,   // rgb, -
    player: vec4<f32>,    // world position, visibility
};

@group(0) @binding(0) var<uniform> g: Globals;

const PI: f32 = 3.14159265;
const TAU: f32 = 6.28318531;

// Cylindrical -> world. Must match math::cylindrical::to_world.
fn cyl_to_world(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(c.z * sin(c.x), c.y, c.z * cos(c.x));
}
fn cyl_tangent(theta: f32) -> vec3<f32> {
    return vec3<f32>(cos(theta), 0.0, -sin(theta));
}
fn cyl_radial(theta: f32) -> vec3<f32> {
    return vec3<f32>(sin(theta), 0.0, cos(theta));
}

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn hash31(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn vnoise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash31(i), hash31(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash31(i + vec3<f32>(0.0, 1.0, 0.0)), hash31(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash31(i + vec3<f32>(0.0, 0.0, 1.0)), hash31(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash31(i + vec3<f32>(0.0, 1.0, 1.0)), hash31(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

fn fbm(p0: vec3<f32>, octaves: i32) -> f32 {
    var p = p0;
    var amp = 0.5;
    var sum = 0.0;
    for (var i = 0; i < octaves; i++) {
        sum += amp * vnoise(p);
        p = p * 2.03 + vec3<f32>(17.1, 3.7, 9.2);
        amp *= 0.5;
    }
    return sum;
}

// Distance fog that starts just behind the play surface so gameplay stays
// crisp while the tower's flanks and everything beyond melt into haze.
fn apply_fog(color: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let to_cam = world - g.cam_pos.xyz;
    let d = length(to_cam);
    let start = max(g.cam_cyl.w - g.cam_cyl.z, 4.0);
    let x = max(d - start, 0.0) * g.fog.w;
    let amount = 1.0 - exp(-x - x * x * 0.6);
    // Below the camera the haze picks up the glow of the rising hazard.
    let below = clamp((g.cam_cyl.y - world.y) / 30.0, 0.0, 1.0);
    let above_abyss = exp(-max(world.y - g.abyss.w, 0.0) / 9.0);
    let haze = mix(g.fog.rgb, g.fog.rgb * 0.6 + g.abyss.rgb * 0.10, below)
        + g.abyss.rgb * above_abyss * 0.10;
    return mix(color, haze, clamp(amount, 0.0, 1.0));
}
