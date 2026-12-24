// Fullscreen sky: charcoal/indigo gradient, stars, drifting cloud banks, a
// blurred moon and storm light. (Concatenated after common.wgsl.)

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    var o: SkyOut;
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    o.clip = vec4<f32>(p, 1.0, 1.0);
    o.ndc = p;
    return o;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let far = g.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let ray = normalize(far.xyz / far.w - g.cam_pos.xyz);
    let dir = to_sky(ray);
    let t = g.cam_pos.w;
    let h = dir.y;

    var col = mix(g.sky_low.rgb, g.sky_top.rgb, smoothstep(-0.25, 0.65, h));
    // Glow of whatever is boiling below.
    col += g.abyss.rgb * 0.045 * smoothstep(-0.05, -0.75, h);

    // Stars fade out behind haze near the horizon.
    let sp = dir * 190.0;
    let cell = floor(sp);
    let star = hash31(cell);
    let sd = length(fract(sp) - 0.5);
    let twinkle = 0.6 + 0.4 * sin(t * (1.0 + star * 3.0) + star * 90.0);
    col += vec3<f32>(0.75, 0.85, 1.0) * step(0.9965, star) * smoothstep(0.42, 0.0, sd)
        * twinkle * g.sky_top.w * smoothstep(-0.05, 0.4, h);

    // The moon keeps its bearing: it shows from the tower's dark side, behind
    // the silhouette, and lights the face turned toward it.
    let moon_dir = normalize(cyl_radial(g.accent.w) + vec3<f32>(0.0, 0.30, 0.0));
    let m = max(dot(dir, moon_dir), 0.0);
    let crater = fbm(dir * 34.0, 3);
    col += g.key_color.rgb * smoothstep(0.9968, 0.9976, m) * (0.55 + 0.7 * crater) * 0.9;
    col += g.key_color.rgb * (pow(m, 260.0) * 0.30 + pow(m, 24.0) * 0.07);

    // Cloud banks.
    let cp = vec3<f32>(dir.x, dir.y * 2.6, dir.z) * 3.1 + vec3<f32>(t * 0.012, 0.0, t * 0.007);
    let c = fbm(cp + fbm(cp * 1.7, 3) * 0.9, 5);
    let cloud = smoothstep(0.42, 0.82, c);
    let lit = g.fog.rgb * 0.9 + g.key_color.rgb * 0.05 * pow(m, 6.0);
    col = mix(col, lit, cloud * (0.55 + 0.35 * g.sky_low.w));

    // Sheet lightning inside the clouds.
    let bolt = g.amb_up.w * smoothstep(0.35, 0.75, fbm(cp * 1.4 + 4.0, 3));
    col += vec3<f32>(0.45, 0.6, 1.0) * bolt * 0.8;
    let decks = cloud_decks(g.cam_pos.xyz, ray, 400.0);
    return vec4<f32>(col * (1.0 - decks.a) + decks.rgb, 1.0);
}
