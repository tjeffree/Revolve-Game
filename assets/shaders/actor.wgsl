// Pixel-art characters: camera-facing sprites that live in the 3D scene.
// They receive its torchlight and shadows and cast their own, but every
// texel is lit as a whole so the pixels stay pixels.
// (Concatenated after common.wgsl and lighting.wgsl.)

@group(1) @binding(0) var sheet: texture_2d<f32>;

struct ActorInst {
    @location(0) pos: vec4<f32>,    // world origin (feet), metres per pixel
    @location(1) cell: vec4<f32>,   // sheet x, y, w, h in texels
    @location(2) origin: vec4<f32>, // origin inside the cell, white flash, lift
    @location(3) ghost: vec4<f32>,  // additive colour, amount (0 = solid)
};

struct ActorOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) px: vec2<f32>,
    @location(1) @interpolate(flat) base: vec3<f32>,
    @location(2) @interpolate(flat) right: vec3<f32>,
    @location(3) @interpolate(flat) cell: vec4<f32>,
    @location(4) @interpolate(flat) origin: vec4<f32>,
    @location(5) @interpolate(flat) ghost: vec4<f32>,
    @location(6) @interpolate(flat) scale: f32,
};

fn place(vi: u32, a: ActorInst) -> ActorOut {
    let q = vec2<f32>(f32(vi & 1u), f32(vi >> 1u)) * a.cell.zw;
    let to_cam = g.cam_pos.xyz - a.pos.xyz;
    var o: ActorOut;
    o.right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), to_cam));
    o.px = q;
    o.base = a.pos.xyz;
    o.cell = a.cell;
    o.origin = a.origin;
    o.ghost = a.ghost;
    o.scale = a.pos.w;
    return o;
}

fn world_of(o: ActorOut, px: vec2<f32>) -> vec3<f32> {
    return o.base + o.right * (px.x - o.origin.x) * o.scale
        + vec3<f32>(0.0, (o.origin.y - px.y) * o.scale, 0.0);
}

@vertex
fn vs_actor(@builtin(vertex_index) vi: u32, a: ActorInst) -> ActorOut {
    var o = place(vi, a);
    let w = world_of(o, o.px);
    o.clip = g.view_proj * vec4<f32>(w, 1.0);
    // Sort as if `lift` metres nearer, without moving on screen: characters
    // pass in front of an open grate instead of being cut in half by it.
    let near = g.view_proj * vec4<f32>(w + normalize(g.cam_pos.xyz - w) * a.origin.w, 1.0);
    o.clip.z = near.z / near.w * o.clip.w;
    return o;
}

@vertex
fn vs_actor_shadow(@builtin(vertex_index) vi: u32, a: ActorInst) -> ActorOut {
    var o = place(vi, a);
    o.clip = g.light_vp * vec4<f32>(world_of(o, o.px), 1.0);
    return o;
}

fn texel(in: ActorOut) -> vec4<f32> {
    // Clamp so interpolation at the quad edge never samples a neighbour.
    let p = clamp(floor(in.px), vec2<f32>(0.0), in.cell.zw - 1.0);
    return textureLoad(sheet, vec2<i32>(in.cell.xy + p), 0);
}

@fragment
fn fs_actor_shadow(in: ActorOut) {
    if (texel(in).a < 0.5) { discard; }
}

@fragment
fn fs_actor(in: ActorOut) -> @location(0) vec4<f32> {
    let t = texel(in);
    if (t.a < 0.5) { discard; }
    let lit_self = t.a < 0.9;
    let world = world_of(in, floor(in.px) + 0.5);
    let V = normalize(g.cam_pos.xyz - world);
    let n = normalize(V + vec3<f32>(0.0, 0.35, 0.0));

    var light = mix(g.amb_down.rgb, g.amb_up.rgb, 0.72) * 2.6;
    let sh = shadow_at(world + g.key_dir.xyz * 0.35, n);
    light += g.key_color.rgb * g.key_dir.w * (0.12 + 0.30 * sh);
    let count = min(u32(g.key_color.w), MAX_LIGHTS);
    for (var i = 0u; i < count; i++) {
        let d = lights[i].pos.xyz - world;
        let q = dot(d, d) / (lights[i].pos.w * lights[i].pos.w);
        if (q < 1.0) {
            let wrap = dot(n, d / sqrt(dot(d, d) + 1e-4)) * 0.35 + 0.65;
            light += lights[i].color.rgb * wrap * (1.0 - q) * (1.0 - q) / (dot(d, d) + 1.4) * 0.8;
        }
    }
    let heat = exp(-max(world.y - g.abyss.w, 0.0) / 5.0);
    light += g.abyss.rgb * heat * 0.8 + g.amb_up.w * vec3<f32>(0.5, 0.6, 0.8);
    // Keep characters legible in the darkest corner and unblown by torches.
    let level = max(light.r, max(light.g, light.b));
    light *= clamp(level * 0.8, 0.50, 1.18) / max(level, 1e-3);

    var c = t.rgb * light;
    if (lit_self) { c = t.rgb * t.rgb * 1.55; }
    c = mix(c, vec3<f32>(2.6, 2.5, 2.3), max(in.origin.z, 0.0));
    // Seen through the masonry, as if by the light of the crypt behind.
    let shade = max(-in.origin.z, 0.0);
    let tone = dot(t.rgb, vec3<f32>(0.3, 0.6, 0.1));
    c = mix(c, g.accent2.rgb * (0.10 + 0.65 * tone), shade);
    return vec4<f32>(c, 1.0);
}

// Dash afterimages: the silhouette alone, as light.
@fragment
fn fs_actor_ghost(in: ActorOut) -> @location(0) vec4<f32> {
    let t = texel(in);
    if (t.a < 0.5) { discard; }
    let tone = dot(t.rgb, vec3<f32>(0.3, 0.6, 0.1));
    return vec4<f32>(in.ghost.rgb * in.ghost.a * (0.35 + tone * 1.4), 0.0);
}
