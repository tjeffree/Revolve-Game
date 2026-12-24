// Particles and ribbons, drawn with premultiplied blending: alpha = 0 is
// purely additive (sparks, glows), alpha = 1 occludes (smoke, cloth).
// (Concatenated after common.wgsl.)

struct SpriteInst {
    @location(0) pos: vec4<f32>,     // world, size
    @location(1) stretch: vec4<f32>, // world-space half axis, kind
    @location(2) color: vec4<f32>,   // premultiplied rgb, alpha
};

struct SpriteOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
    @location(3) @interpolate(flat) kind: f32,
};

@vertex
fn vs_sprite(@builtin(vertex_index) vi: u32, s: SpriteInst) -> SpriteOut {
    let q = vec2<f32>(f32(vi & 1u), f32(vi >> 1u)) * 2.0 - 1.0;
    let fwd = normalize(s.pos.xyz - g.cam_pos.xyz);
    let len = length(s.stretch.xyz);
    var up: vec3<f32>;
    var side: vec3<f32>;
    if (len > 1e-4) {
        // Streak aligned with the particle's velocity.
        let axis = s.stretch.xyz / len;
        side = normalize(cross(axis, fwd)) * s.pos.w;
        up = axis * (len + s.pos.w);
    } else {
        side = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
        up = cross(side, fwd) * s.pos.w;
        side = side * s.pos.w;
    }
    var o: SpriteOut;
    o.world = s.pos.xyz + side * q.x + up * q.y;
    o.clip = g.view_proj * vec4<f32>(o.world, 1.0);
    o.uv = q;
    o.color = s.color;
    o.kind = s.stretch.w;
    return o;
}

@fragment
fn fs_sprite(in: SpriteOut) -> @location(0) vec4<f32> {
    let d = length(in.uv);
    var a = 0.0;
    if (in.kind < 0.5) {        // glow: hot core, long falloff
        let f = max(1.0 - d, 0.0);
        a = f * f * f + 0.6 * smoothstep(0.35, 0.0, d);
    } else if (in.kind < 1.5) { // spark: tapered streak
        a = max(1.0 - abs(in.uv.x), 0.0) * max(1.0 - in.uv.y * in.uv.y, 0.0);
        a = a * a * 1.6;
    } else if (in.kind < 2.5) { // smoke: noisy puff
        let n = vnoise(vec3<f32>(in.uv * 2.2 + in.world.xy, g.cam_pos.w * 0.4));
        a = smoothstep(1.0, 0.15, d + (n - 0.5) * 0.7) * 0.8;
    } else {                    // shock ring
        a = smoothstep(0.16, 0.0, abs(d - 0.82));
    }
    return in.color * a;
}

struct RibbonOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
    @location(3) @interpolate(flat) kind: f32,
};

@vertex
fn vs_ribbon(@location(0) pos: vec3<f32>, @location(1) uv: vec3<f32>, @location(2) color: vec4<f32>) -> RibbonOut {
    var o: RibbonOut;
    o.world = pos;
    o.clip = g.view_proj * vec4<f32>(pos, 1.0);
    o.uv = uv.xy;
    o.kind = uv.z;
    o.color = color;
    return o;
}

@fragment
fn fs_ribbon(in: RibbonOut) -> @location(0) vec4<f32> {
    let e = abs(in.uv.y * 2.0 - 1.0);
    if (in.kind < 0.5) { // beam: white-hot core
        let core = smoothstep(0.38, 0.0, e);
        let halo = pow(max(1.0 - e, 0.0), 2.0);
        let hum = 0.85 + 0.15 * sin(in.uv.x * 30.0 - g.cam_pos.w * 60.0);
        return vec4<f32>((in.color.rgb * halo + vec3<f32>(core) * 1.5) * hum, 0.0) * in.color.a;
    }
    if (in.kind > 1.5) { // light through haze
        let soft = (1.0 - e * e) * (1.0 - e * e);
        return vec4<f32>(in.color.rgb * soft * in.color.a, 0.0);
    }
    // chain: alternating links
    let link = step(0.35, abs(fract(in.uv.x) - 0.5) + 0.25 * (1.0 - e));
    let body = smoothstep(1.0, 0.7, e);
    let a = body * (0.55 + 0.45 * link) * in.color.a;
    return vec4<f32>(in.color.rgb * (0.4 + link) * a, a);
}
