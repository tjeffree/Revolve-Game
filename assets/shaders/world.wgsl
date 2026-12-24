// Tower, platforms, characters and props. (Concatenated after common.wgsl
// and lighting.wgsl.)
//
// Two vertex paths share one fragment shader:
//   vs_cyl   - vertices are stored as (theta, y, r) and wrapped here, so moving
//              geometry only needs an angular / vertical / radial offset and
//              theta = 0 and theta = 2pi land on exactly the same point.
//   vs_local - rigid parts (characters, props) placed by an affine transform.

// Material ids; must match `Mat` in src/engine/mesh.rs.
const M_WALL: u32 = 0u;
const M_LEDGE: u32 = 1u;
const M_IRON: u32 = 2u;
const M_BRASS: u32 = 3u;
const M_EMISSIVE: u32 = 4u;
const M_GRATE: u32 = 5u;
const M_GLASS: u32 = 6u;
const M_ARMOR: u32 = 7u;
const M_CRACKED: u32 = 8u;
const M_BELT: u32 = 9u;
const M_PHASE: u32 = 10u;
const M_SLAG: u32 = 11u;
const M_FAR: u32 = 12u;
const M_GRATING: u32 = 13u;
const M_ARROWS: u32 = 14u;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>, // rgb tint, emissive
    @location(4) mat_id: u32,
};

struct CylInst {
    @location(5) offset: vec4<f32>, // dtheta, dy, dr, material phase
    @location(6) tint: vec4<f32>,   // rgb multiplier, visibility
    @location(7) warp: vec4<f32>,   // climb per radian, white heat, -
};

struct LocalInst {
    @location(5) row0: vec4<f32>,
    @location(6) row1: vec4<f32>,
    @location(7) row2: vec4<f32>,
    @location(8) color: vec4<f32>,  // rgb, emissive
    @location(9) params: vec4<f32>, // material id, white flash, visibility, rim
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) cyl: vec3<f32>,
    @location(5) @interpolate(flat) mat_id: u32,
    @location(6) @interpolate(flat) params: vec4<f32>, // phase, flash, visibility, rim
};

fn cyl_vertex(v: VsIn, i: CylInst) -> vec3<f32> {
    return vec3<f32>(
        v.pos.x + i.offset.x,
        v.pos.y + i.offset.y + i.warp.x * v.pos.x,
        v.pos.z + i.offset.z,
    );
}

fn local_world(v: VsIn, i: LocalInst) -> vec3<f32> {
    let p = vec4<f32>(v.pos, 1.0);
    return vec3<f32>(dot(i.row0, p), dot(i.row1, p), dot(i.row2, p));
}

@vertex
fn vs_cyl(v: VsIn, i: CylInst) -> VsOut {
    let c = cyl_vertex(v, i);
    var o: VsOut;
    o.world = cyl_to_world(c);
    o.clip = g.view_proj * vec4<f32>(o.world, 1.0);
    o.normal = cyl_tangent(c.x) * v.normal.x
        + vec3<f32>(0.0, v.normal.y, 0.0)
        + cyl_radial(c.x) * v.normal.z;
    o.uv = v.uv;
    o.color = vec4<f32>(v.color.rgb * i.tint.rgb, v.color.a);
    o.cyl = c;
    o.mat_id = v.mat_id;
    o.params = vec4<f32>(i.offset.w, i.warp.y, i.tint.a, 0.0);
    return o;
}

@vertex
fn vs_local(v: VsIn, i: LocalInst) -> VsOut {
    let w = local_world(v, i);
    var o: VsOut;
    o.world = w;
    o.clip = g.view_proj * vec4<f32>(w, 1.0);
    // Inverse-transpose for a rotation * non-uniform scale basis.
    let cx = vec3<f32>(i.row0.x, i.row1.x, i.row2.x);
    let cy = vec3<f32>(i.row0.y, i.row1.y, i.row2.y);
    let cz = vec3<f32>(i.row0.z, i.row1.z, i.row2.z);
    o.normal = cx * (v.normal.x / max(dot(cx, cx), 1e-8))
        + cy * (v.normal.y / max(dot(cy, cy), 1e-8))
        + cz * (v.normal.z / max(dot(cz, cz), 1e-8));
    o.uv = v.uv;
    o.color = i.color;
    o.cyl = vec3<f32>(atan2(w.x, w.z), w.y, length(w.xz));
    o.mat_id = u32(i.params.x + 0.5);
    o.params = vec4<f32>(0.0, i.params.y, i.params.z, i.params.w);
    return o;
}

struct ShadowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) mat_id: u32,
};

@vertex
fn vs_shadow_cyl(v: VsIn, i: CylInst) -> ShadowOut {
    var o: ShadowOut;
    o.clip = g.light_vp * vec4<f32>(cyl_to_world(cyl_vertex(v, i)), 1.0);
    o.uv = v.uv;
    o.mat_id = v.mat_id;
    return o;
}

@fragment
fn fs_shadow_cyl(in: ShadowOut) {
    if (in.mat_id == M_ARROWS || (in.mat_id == M_GRATING && lattice(in.uv) < 0.5)) { discard; }
}

// 1 on the bars of an open iron lattice, 0 in its holes. `uv` in metres.
fn lattice(uv: vec2<f32>) -> f32 {
    let q = uv / 0.50;
    let d = abs(fract(vec2<f32>(q.x + q.y, q.x - q.y)) - 0.5);
    return step(0.375, max(d.x, d.y));
}

// An upward chevron in a unit cell.
fn chevron(p: vec2<f32>) -> f32 {
    let x = abs(p.x - 0.5);
    let bar = abs(p.y - (0.68 - x * 1.05));
    return (1.0 - smoothstep(0.085, 0.13, bar)) * (1.0 - smoothstep(0.27, 0.31, x));
}

fn arrow_shape(uv: vec2<f32>) -> f32 {
    return chevron(vec2<f32>(fract(uv.x), fract(uv.y / 0.62 - g.cam_pos.w * 0.55)));
}

@vertex
fn vs_shadow_local(v: VsIn, i: LocalInst) -> @builtin(position) vec4<f32> {
    return g.light_vp * vec4<f32>(local_world(v, i), 1.0);
}

struct Surface {
    albedo: vec3<f32>,
    rough: f32,
    metal: f32,
    normal: vec3<f32>,
    emissive: vec3<f32>,
};

// Ashlar masonry in (theta, y). An integer number of columns per ring keeps the
// pattern seamless; the count doubles as the tower widens so block size stays
// roughly constant between the 8 m chimneys and the 28 m drums.
struct Blocks { edge: f32, tilt: vec2<f32>, id: f32 };
fn masonry(cyl: vec3<f32>, cols0: f32, row_h: f32) -> Blocks {
    let level = floor(log2(max(cyl.z, 4.0) / 9.0) + 0.5);
    let cols = cols0 * exp2(level);
    let row = floor(cyl.y / row_h);
    let u = cyl.x / TAU * cols + 0.5 * (row - 2.0 * floor(row * 0.5));
    let col = floor(u);
    let bw = TAU * cyl.z / cols;
    let fx = fract(u) * bw;
    let fy = fract(cyl.y / row_h) * row_h;
    let dx = min(fx, bw - fx);
    let dy = min(fy, row_h - fy);
    let sx = select(1.0, -1.0, fx < bw * 0.5);
    let sy = select(1.0, -1.0, fy < row_h * 0.5);
    let wrap_col = col - cols * floor(col / cols);
    var b: Blocks;
    b.edge = min(dx, dy);
    let bevel = 0.09;
    b.tilt = vec2<f32>(sx * (1.0 - smoothstep(0.02, bevel, dx)), sy * (1.0 - smoothstep(0.02, bevel, dy)));
    b.id = hash21(vec2<f32>(wrap_col + 3.0, row + 11.0));
    return b;
}

fn panels(uv: vec2<f32>, size: vec2<f32>) -> vec4<f32> {
    // x: seam mask, y: rivet mask, zw: tilt
    let cell = uv / size;
    let f = fract(cell) * size;
    let d = min(f, size - f);
    let edge = min(d.x, d.y);
    let seam = 1.0 - smoothstep(0.015, 0.045, edge);
    let c = min(abs(d.x - 0.13), 10.0);
    let r = length(vec2<f32>(c, (fract(uv.y / 0.36) - 0.5) * 0.36));
    let r2 = length(vec2<f32>((fract(uv.x / 0.36) - 0.5) * 0.36, abs(d.y - 0.13)));
    let rivet = 1.0 - smoothstep(0.03, 0.05, min(r, r2));
    let s = sign(size * 0.5 - f);
    let tilt = -s * (1.0 - smoothstep(vec2<f32>(0.015), vec2<f32>(0.06), d));
    return vec4<f32>(seam, rivet, tilt);
}

fn wall_blocks(in: VsOut) -> Blocks {
    // Block size follows the nominal radius, not the recessed one.
    return masonry(vec3<f32>(in.cyl.xy, in.color.a), g.stone_a.w, 0.92);
}

// A breach takes the wall away one ashlar at a time.
fn is_breached(in: VsOut) -> bool {
    let hole = 1.0 - in.color.g;
    if (hole <= 0.002) { return false; }
    return hole > 0.16 + wall_blocks(in).id * 0.62;
}

// Which skin the wall wears here: 0 bare stone, 1 or 2 for the stage's two
// skins; y is the distance to the nearest border between them.
fn wall_zone(in: VsOut) -> vec2<f32> {
    let drift = (fbm(in.world * 0.12, 3) - 0.44) * 2.3 + (vnoise(in.world * 0.9) - 0.5) * 0.24;
    let v = cos(in.cyl.x - g.skin.x) * 0.9 + drift;
    let zone = select(select(0.0, 2.0, v < -g.skin.y), 1.0, v > g.skin.y);
    return vec2<f32>(zone, min(abs(v - g.skin.y), abs(v + g.skin.y)));
}

// Skins must match `Skin` in src/game/architecture.rs.
fn wall_skin(kind: u32, in: VsOut, n: vec3<f32>, b: Blocks, s0: Surface) -> Surface {
    var s = s0;
    let w = in.world;
    let T = cyl_tangent(in.cyl.x);
    let UP = vec3<f32>(0.0, 1.0, 0.0);
    let uv = vec2<f32>(in.uv.x, in.cyl.y);
    let grain = fbm(w * 1.7, 4);
    switch kind {
        case 0u: { // weathered sandstone
            let strata = 0.78 + 0.44 * vnoise(vec3<f32>(w.x * 0.5, w.y * 6.0, w.z * 0.5));
            let mortar = 1.0 - smoothstep(0.01, 0.07, b.edge);
            s.albedo = mix(vec3<f32>(0.165, 0.118, 0.072), vec3<f32>(0.088, 0.064, 0.044), b.id * 0.6 + grain * 0.5);
            s.albedo *= strata * (1.0 - 0.5 * mortar);
            s.rough = 0.95;
            s.normal = normalize(n + (T * b.tilt.x + UP * b.tilt.y) * 0.40
                + (vec3<f32>(vnoise(w * 7.0), vnoise(w * 7.0 + 5.1), vnoise(w * 7.0 + 9.7)) - 0.5) * 0.45);
        }
        case 1u: { // riveted cast-iron bulkhead
            let p = panels(uv, vec2<f32>(2.7, 2.2));
            let rust = smoothstep(0.42, 0.78, grain) * max(g.metal.w, 0.25);
            s.albedo = mix(g.metal.rgb * (0.7 + 0.5 * grain), vec3<f32>(0.120, 0.054, 0.028), rust);
            s.albedo *= (1.0 - 0.75 * p.x) * (1.0 + 0.6 * p.y);
            s.metal = mix(0.8, 0.15, rust);
            s.rough = mix(0.42, 0.88, rust);
            s.normal = normalize(n + (T * p.z + UP * p.w) * 0.5 + (vnoise(w * 12.0) - 0.5) * 0.10);
        }
        case 2u: { // scorched slag
            let lump = fbm(w * 0.9, 4);
            let v = abs(fbm(w * 1.3 + 4.0, 4) - 0.46);
            let crack = 1.0 - smoothstep(0.002, 0.016, v);
            let breath = 0.55 + 0.45 * sin(g.cam_pos.w * 0.8 + w.y * 0.7 + w.x * 0.4);
            s.albedo = vec3<f32>(0.052, 0.046, 0.044) * (0.5 + lump);
            s.rough = mix(0.9, 0.35, smoothstep(0.5, 0.7, lump));
            s.normal = normalize(n + (vec3<f32>(vnoise(w * 2.2), vnoise(w * 2.2 + 3.3), vnoise(w * 2.2 + 8.1)) - 0.5) * 1.1);
            // Hot only in patches, where the furnace behind still reaches it.
            let reach = smoothstep(0.46, 0.66, fbm(w * 0.22 + 2.0, 3));
            s.emissive = g.accent.rgb * crack * breath * (0.03 + 0.30 * reach);
        }
        case 3u: { // oxidised copper sheet
            let p = panels(uv, vec2<f32>(3.3, 1.5));
            let run = fbm(vec3<f32>(w.x * 1.2, w.y * 0.18, w.z * 1.2), 3);
            let green = smoothstep(0.34, 0.60, grain * 0.6 + run * 0.5);
            s.albedo = mix(vec3<f32>(0.34, 0.155, 0.078), vec3<f32>(0.070, 0.190, 0.155), green);
            s.albedo *= (1.0 - 0.6 * p.x) * (0.8 + 0.4 * grain);
            s.metal = mix(0.75, 0.05, green);
            s.rough = mix(0.36, 0.86, green);
            s.normal = normalize(n + (T * p.z + UP * p.w) * 0.35 + (vnoise(w * 3.0) - 0.5) * 0.16);
        }
        default: { // cracked obsidian plate
            let q = w * 0.62 + vnoise(w * 0.8) * 0.9;
            let id = floor(q);
            let f = abs(fract(q) - 0.5);
            let seam = smoothstep(0.478, 0.499, max(f.x, max(f.y, f.z)));
            let lean = vec3<f32>(hash31(id), hash31(id + 3.7), hash31(id + 8.2)) - 0.5;
            s.albedo = vec3<f32>(0.058, 0.050, 0.078) * (0.7 + 0.6 * grain);
            s.rough = 0.24;
            s.metal = 0.25;
            s.normal = normalize(n + lean * 0.75);
            // Only some seams are live, and they come and go.
            let live = smoothstep(0.50, 0.68, fbm(w * 0.30 + g.cam_pos.w * 0.05, 3));
            s.emissive = g.accent2.rgb * seam * live * 0.16;
        }
    }
    return s;
}

fn surface(in: VsOut, n: vec3<f32>) -> Surface {
    var s: Surface;
    s.normal = n;
    s.metal = 0.0;
    s.rough = 0.9;
    s.emissive = vec3<f32>(0.0);
    s.albedo = in.color.rgb;
    let time = g.cam_pos.w;
    let T = cyl_tangent(in.cyl.x);
    let UP = vec3<f32>(0.0, 1.0, 0.0);
    let facing = abs(n.y); // 0 on walls, 1 on floors

    switch in.mat_id {
        case M_WALL, M_LEDGE, M_CRACKED: {
            let grain = fbm(in.world * 1.7, 4);
            let fine = vnoise(in.world * 9.0);
            let is_wall = in.mat_id == M_WALL;
            var b: Blocks;
            if (is_wall) { b = wall_blocks(in); } else { b = masonry(in.cyl, g.stone_a.w, 0.62); }
            let color = select(in.color.rgb, vec3<f32>(1.0), is_wall);
            let tone = 0.62 + 0.55 * grain + 0.30 * (b.id - 0.5) + 0.12 * (fine - 0.5);
            var stone = mix(g.stone_a.rgb, g.stone_b.rgb, clamp(b.id * 0.7 + grain * 0.5 - 0.2, 0.0, 1.0));
            stone *= tone;
            let wall_amt = 1.0 - facing;
            let mortar = (1.0 - smoothstep(0.012, 0.05, b.edge)) * wall_amt;
            stone *= 1.0 - 0.72 * mortar;
            // Weeping stains run down from the courses.
            let drip = smoothstep(0.55, 0.85, fbm(vec3<f32>(in.world.x * 1.6, in.world.y * 0.16, in.world.z * 1.6), 3));
            stone *= 1.0 - 0.45 * drip * wall_amt;
            s.albedo = stone * color * select(1.0, 0.62, is_wall);
            s.rough = mix(0.92, 0.38, drip * g.stone_b.w);
            s.normal = normalize(n + (T * b.tilt.x + UP * b.tilt.y) * 0.55 * wall_amt
                + (vec3<f32>(fine, vnoise(in.world * 9.0 + 7.3), vnoise(in.world * 9.0 + 13.1)) - 0.5) * 0.28);
            if (is_wall) {
                let zone = wall_zone(in);
                if (zone.x > 0.5) {
                    s = wall_skin(u32(select(g.skin.w, g.skin.z, zone.x < 1.5) + 0.5), in, n, b, s);
                    s.albedo *= 0.72;
                }
                // A dark, ragged join where one skin gives way to another.
                s.albedo *= 0.35 + 0.65 * smoothstep(0.0, 0.055, zone.y);
                // Fresh, unweathered stone round the lip of a breach.
                let lip = (1.0 - in.color.g) - (0.16 + b.id * 0.62);
                s.albedo *= 1.0 + 0.8 * smoothstep(-0.14, 0.0, lip) * step(0.002, 1.0 - in.color.g);
            }
            if (in.mat_id == M_CRACKED) {
                // Glowing fissures that widen as the ledge gives way.
                let cp = in.world * 2.4;
                let v = abs(fbm(cp, 3) - 0.44);
                let w = 0.012 + 0.07 * in.params.x;
                let crack = 1.0 - smoothstep(w * 0.3, w, v);
                s.albedo *= 1.0 - 0.8 * crack;
                s.emissive = g.accent.rgb * crack * (0.55 + 5.4 * in.params.x);
            }
        }
        case M_IRON, M_BRASS: {
            let p = panels(in.uv, vec2<f32>(1.9, 1.3));
            let wear = fbm(in.world * 2.3, 4);
            let scratch = vnoise(vec3<f32>(in.uv.x * 26.0, in.uv.y * 3.0, 1.0));
            var base = g.metal.rgb;
            if (in.mat_id == M_BRASS) { base = vec3<f32>(0.56, 0.36, 0.14); }
            let rust = smoothstep(0.34, 0.80, wear) * g.metal.w;
            s.albedo = mix(base * (0.75 + 0.5 * wear), vec3<f32>(0.115, 0.056, 0.030), rust);
            s.albedo *= (1.0 - 0.7 * p.x) * (1.0 + 0.5 * p.y) * in.color.rgb;
            s.metal = mix(0.85, 0.15, rust);
            s.rough = clamp(mix(0.34, 0.85, rust) + 0.18 * (scratch - 0.5), 0.18, 1.0);
            s.normal = normalize(n + (T * p.z + UP * p.w) * 0.45 * (1.0 - facing)
                + (vnoise(in.world * 14.0) - 0.5) * 0.10);
        }
        case M_EMISSIVE: {
            s.albedo = in.color.rgb * 0.05;
            let flick = 0.88 + 0.12 * sin(time * 7.0 + in.world.x * 1.3 + in.world.y);
            s.emissive = in.color.rgb * in.color.a * flick;
        }
        case M_GRATE: {
            // Furnace grate: iron bars over a breathing bed of embers.
            let bar = abs(fract(in.uv.x * 3.2) - 0.5);
            let cross_bar = abs(fract(in.uv.y * 1.1) - 0.5);
            let iron = max(smoothstep(0.26, 0.34, bar), smoothstep(0.40, 0.45, cross_bar));
            let heat = fbm(vec3<f32>(in.uv * 2.2 - vec2<f32>(0.0, time * 0.7), time * 0.25), 4);
            let ember = pow(clamp(heat * 1.7, 0.0, 1.5), 2.4);
            s.albedo = g.metal.rgb * 0.5;
            s.metal = 0.7;
            s.rough = 0.5;
            s.emissive = in.color.rgb * in.color.a * ember * (1.0 - iron);
        }
        case M_GLASS: {
            // Stained-glass data ward: leaded cells pulsing out of phase.
            let q = in.uv * vec2<f32>(2.1, 1.7);
            let skew = vec2<f32>(q.x + q.y * 0.5, q.y - q.x * 0.35);
            let id = floor(skew);
            let f = abs(fract(skew) - 0.5);
            let lead = smoothstep(0.40, 0.46, max(f.x, f.y));
            let h = hash21(id + 5.0);
            let pulse = 0.55 + 0.45 * sin(time * (0.5 + h) + h * 40.0);
            let hue = mix(in.color.rgb, g.accent2.rgb, step(0.62, h));
            s.albedo = vec3<f32>(0.02);
            s.rough = 0.15;
            s.emissive = hue * in.color.a * (0.25 + 0.75 * pulse) * (0.35 + 0.65 * h) * (1.0 - lead);
        }
        case M_ARMOR: {
            s.metal = 0.62;
            s.rough = 0.40;
            s.albedo = in.color.rgb;
            s.emissive = in.color.rgb * in.color.a;
        }
        case M_BELT: {
            let sp = in.params.x;
            let u = in.uv.x - sp * time;
            let v = abs(fract(in.uv.y * 0.9) - 0.5);
            let dir = select(-1.0, 1.0, sp >= 0.0);
            let chev = abs(fract(u * 0.8 - dir * -v * 0.9) - 0.5);
            let mark = smoothstep(0.30, 0.36, chev);
            s.metal = 0.6;
            s.rough = 0.5;
            s.albedo = g.metal.rgb * (0.7 + 0.3 * fract(u * 3.0));
            s.emissive = g.accent.rgb * mark * 0.42;
        }
        case M_PHASE: {
            let grid = max(smoothstep(0.42, 0.48, abs(fract(in.uv.x * 1.5) - 0.5)),
                           smoothstep(0.42, 0.48, abs(fract(in.uv.y * 1.5) - 0.5)));
            let scan = 0.6 + 0.4 * sin(in.world.y * 24.0 - time * 6.0);
            s.albedo = vec3<f32>(0.02, 0.03, 0.05);
            s.rough = 0.25;
            s.metal = 0.5;
            s.emissive = g.accent2.rgb * (0.16 * scan + 1.5 * grid);
        }
        case M_SLAG: {
            let p = to_sky(in.world).xz * 0.22;
            let flow = fbm(vec3<f32>(p + vec2<f32>(time * 0.10, time * 0.06), time * 0.10), 4);
            let warp = fbm(vec3<f32>(p * 2.1 + flow * 2.6, time * 0.16), 4);
            let crust = smoothstep(0.40, 0.62, warp);
            let hot = pow(1.0 - crust, 1.6);
            s.albedo = vec3<f32>(0.02);
            s.emissive = g.abyss.rgb * (0.04 + 1.5 * hot) + g.abyss.rgb * g.abyss.rgb * hot * 1.3;
        }
        case M_GRATING: {
            let wear = fbm(in.world * 2.3, 3);
            s.albedo = g.metal.rgb * (0.8 + 0.6 * wear) * in.color.rgb;
            s.metal = 0.75;
            s.rough = 0.42;
            s.normal = normalize(n + (vnoise(in.world * 11.0) - 0.5) * 0.2);
            s.emissive = in.color.rgb * in.color.a;
        }
        case M_ARROWS: {
            // Brighten for a player who could jump up through this right now.
            let to_p = in.world - g.player.xyz;
            let under = smoothstep(-0.8, 0.6, to_p.y) * exp(-dot(to_p, to_p) * 0.035);
            let fade = smoothstep(0.0, 0.28, in.uv.y) * (1.0 - smoothstep(0.84, 1.05, in.uv.y));
            s.albedo = vec3<f32>(0.0);
            s.emissive = in.color.rgb * arrow_shape(in.uv) * fade
                * (0.34 + 2.2 * under * g.player.w);
        }
        case M_FAR: {
            // Distant spires: near-black silhouettes with a few lit windows.
            let cell = in.uv * vec2<f32>(7.0, 46.0);
            let f = abs(fract(cell) - 0.5);
            let pane = step(f.x, 0.11) * step(f.y, 0.17) * (1.0 - facing);
            let w = hash21(floor(cell) + floor(in.normal.xz * 7.0)) * pane;
            s.albedo = in.color.rgb * 0.4;
            s.emissive = g.accent.rgb * step(0.965, w) * 0.42 + in.color.rgb * in.color.a;
        }
        default: {}
    }
    return s;
}

fn brdf(s: Surface, L: vec3<f32>, V: vec3<f32>) -> vec3<f32> {
    let ndl = dot(s.normal, L);
    if (ndl <= 0.0) { return vec3<f32>(0.0); }
    let H = normalize(L + V);
    let ndh = max(dot(s.normal, H), 0.0);
    let ndv = max(dot(s.normal, V), 0.05);
    let a = s.rough * s.rough;
    let a2 = a * a;
    let dn = ndh * ndh * (a2 - 1.0) + 1.0;
    let D = a2 / (PI * dn * dn + 1e-5);
    let k = (s.rough + 1.0) * (s.rough + 1.0) / 8.0;
    let G = 1.0 / ((ndl * (1.0 - k) + k) * (ndv * (1.0 - k) + k) * 4.0);
    let f0 = mix(vec3<f32>(0.04), s.albedo, s.metal);
    let F = f0 + (1.0 - f0) * pow(1.0 - max(dot(H, V), 0.0), 5.0);
    let diff = s.albedo * (1.0 - s.metal) / PI;
    return (diff + min(D * G, 12.0) * F) * ndl;
}

fn behind_clouds(color: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let to = world - g.cam_pos.xyz;
    let d = length(to);
    let decks = cloud_decks(g.cam_pos.xyz, to / d, d);
    return color * (1.0 - decks.a) + decks.rgb;
}

fn shade(in: VsOut, front: bool) -> vec4<f32> {
    var n = normalize(in.normal);
    if (!front) { n = -n; }
    let V = normalize(g.cam_pos.xyz - in.world);
    let s = surface(in, n);

    var color = s.emissive;
    // Key light with shadows.
    let sh = shadow_at(in.world, n);
    color += brdf(s, g.key_dir.xyz, V) * g.key_color.rgb * g.key_dir.w * sh;
    // Hemispheric ambient; metals get a cheap environment term.
    let hemi = mix(g.amb_down.rgb, g.amb_up.rgb, s.normal.y * 0.5 + 0.5);
    let R = reflect(-V, s.normal);
    let env = mix(g.amb_down.rgb, g.amb_up.rgb * 1.6, smoothstep(-0.3, 0.6, R.y));
    color += hemi * s.albedo * (1.0 - s.metal * 0.7) + env * s.albedo * s.metal * (1.1 - s.rough);
    // Point lights: torches, furnaces, visors, plasma.
    let count = min(u32(g.key_color.w), MAX_LIGHTS);
    for (var i = 0u; i < count; i++) {
        let lp = lights[i];
        let d = lp.pos.xyz - in.world;
        let dist2 = dot(d, d);
        let r2 = lp.pos.w * lp.pos.w;
        if (dist2 < r2) {
            let q = dist2 / r2;
            let atten = (1.0 - q * q) * (1.0 - q * q) / (dist2 + 0.6);
            color += brdf(s, d / sqrt(dist2 + 1e-4), V) * lp.color.rgb * atten * PI;
        }
    }
    // Up-light from the rising hazard.
    let heat = exp(-max(in.world.y - g.abyss.w, 0.0) / 5.0);
    color += s.albedo * g.abyss.rgb * heat * (0.65 - 0.45 * s.normal.y);
    // Soft blob shadow keeps the player visually anchored to the wall.
    let to_p = in.world - g.player.xyz;
    if (in.params.w <= 0.0) {
        color *= 1.0 - 0.45 * g.player.w * exp(-dot(to_p, to_p) * 0.9);
    }
    // Lightning.
    color += s.albedo * g.amb_up.w * vec3<f32>(0.6, 0.75, 1.0) * (0.35 + 0.65 * max(dot(s.normal, V), 0.0));
    // Rim light separates characters from the tower at any exposure.
    let rim = pow(1.0 - max(dot(n, V), 0.0), 2.5) * in.params.w;
    color += (g.key_color.rgb * 0.42 + g.amb_up.rgb * 1.2) * rim;
    color = mix(color, vec3<f32>(3.2, 3.0, 2.6), in.params.y);
    if (in.mat_id == M_SLAG) {
        // The sea of slag burns near the tower and dies into the horizon.
        let d = length(in.world.xz - g.cam_pos.xz * 0.6);
        let horizon = mix(g.sky_low.rgb, g.sky_top.rgb, 0.18) + g.abyss.rgb * 0.004;
        let sea = mix(horizon, color, exp(-pow(d * 0.034, 1.7)));
        return vec4<f32>(behind_clouds(sea, in.world), 1.0);
    }
    if (in.mat_id == M_FAR) {
        // Spires sit far outside the normal fog range; fade them by altitude.
        let horizon = mix(g.sky_low.rgb, g.sky_top.rgb, 0.18) + g.abyss.rgb * 0.004;
        let sunk = exp(-max(in.world.y - g.abyss.w - 6.0, 0.0) / 24.0);
        let body = mix(g.fog.rgb * 0.62, color, 0.16) + s.emissive * 0.4;
        return vec4<f32>(behind_clouds(mix(body, horizon, sunk), in.world), 1.0);
    }
    return vec4<f32>(apply_fog(color, in.world), 1.0);
}

@fragment
fn fs_world(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if (in.mat_id == M_GRATING && lattice(in.uv) < 0.5) { discard; }
    if (in.mat_id == M_ARROWS && arrow_shape(in.uv) < 0.35) { discard; }
    if (in.mat_id == M_WALL && is_breached(in)) { discard; }
    // Screen-door transparency for phasing platforms: no sorting needed.
    if (in.params.z < 0.995) {
        let p = vec2<u32>(in.clip.xy);
        let bayer = f32(((p.x ^ p.y) & 1u) * 2u + (p.y & 1u)) * 0.25
            + f32((((p.x >> 1u) ^ (p.y >> 1u)) & 1u) * 2u + ((p.y >> 1u) & 1u)) * 0.0625;
        if (in.params.z <= bayer + 0.03) { discard; }
    }
    return shade(in, front);
}
