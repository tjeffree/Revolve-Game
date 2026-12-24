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
    accent: vec4<f32>,    // rgb, bearing of the moon
    accent2: vec4<f32>,   // rgb, turn of the tower against the sky
    player: vec4<f32>,    // world position, visibility
    skin: vec4<f32>,      // bearing of the first wall skin, threshold, kinds
    cloud_y: vec4<f32>,   // heights of up to three cloud decks
    cloud_d: vec4<f32>,   // and their densities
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

// From the tower's frame, which everything is drawn in, to that of the sky,
// which does not move when the tower is turned.
fn to_sky(v: vec3<f32>) -> vec3<f32> {
    let s = sin(g.accent2.w);
    let c = cos(g.accent2.w);
    return vec3<f32>(v.x * c + v.z * s, v.y, v.z * c - v.x * s);
}

// Cloud decks crossed by a ray before `tmax`: premultiplied colour and cover.
// They ring the tower at a distance, so they never drift between the camera
// and the climb: you rise through a clearing and look down on them.
fn cloud_decks(origin: vec3<f32>, dir: vec3<f32>, tmax: f32) -> vec4<f32> {
    var out = vec4<f32>(0.0);
    let time = g.cam_pos.w;
    for (var i = 0; i < 3; i++) {
        let density = g.cloud_d[i];
        if (density <= 0.0 || abs(dir.y) < 1e-3) { continue; }
        let t = (g.cloud_y[i] - origin.y) / dir.y;
        if (t <= 0.0 || t > tmax) { continue; }
        let p = to_sky(origin + dir * t).xz;
        let away = length(p);
        let q = vec3<f32>(p * 0.030 + vec2<f32>(time * 0.010, time * 0.006), f32(i) * 9.0 + time * 0.012);
        // Detail finer than a pixel turns to an even haze with distance.
        let billow = mix(fbm(q + fbm(q * 2.3, 2) * 0.5, 4), 0.50, smoothstep(70.0, 210.0, t));
        var a = smoothstep(0.34, 0.66, billow) * density;
        a *= smoothstep(g.cam_cyl.z + 6.0, g.cam_cyl.z + 26.0, away);
        a *= exp(-pow(t * 0.0052, 2.0));
        // Thins out where it meets something solid, instead of cutting it.
        a *= clamp((tmax - t) * 0.06, 0.0, 1.0);
        // Pale on top where the moon reaches, dark and warm underneath.
        let above = step(g.cloud_y[i], origin.y);
        let lit = g.key_color.rgb * (0.05 + 0.13 * billow) * g.key_dir.w * 0.5;
        let under = g.fog.rgb * 1.3 + g.abyss.rgb * 0.035;
        var c = mix(under, g.fog.rgb * 1.4 + lit, above);
        c += g.amb_up.w * vec3<f32>(0.4, 0.55, 0.9) * billow * 0.5;
        out = vec4<f32>(out.rgb + c * a * (1.0 - out.a), out.a + a * (1.0 - out.a));
    }
    return out;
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
