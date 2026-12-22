struct Globals {
    view: mat4x4f,
    sun: mat4x4f,
    // The cell that all positions are relative to, so large coordinates stay exact.
    base: vec4i,
    lit: u32,
    night: u32,
    lamp_count: u32,
    unused: u32,
    lamps: array<vec4f, 32>,
}
struct Quad {
    corners: array<vec4f, 4>,
    v: vec4f,
    light: f32,
    shadow: f32,
    layer: u32,
    unused: u32,
}
// How the loose geometry of one draw looks: 0 as is, 1 placing, 2 removing, 3 in Play.
struct Look {
    view: mat4x4f,
    reticle: vec2f,
    mode: u32,
    opacity: f32,
}
@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> origins: array<vec4i>;
@group(0) @binding(2) var<storage, read> quads: array<Quad>;
@group(0) @binding(3) var atlas: texture_2d_array<f32>;
@group(0) @binding(4) var decals: texture_2d_array<f32>;
@group(0) @binding(5) var atlas_sampler: sampler;
@group(0) @binding(6) var decal_sampler: sampler;
@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;
@group(2) @binding(0) var<uniform> look: Look;

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) sun: vec3f,
    @location(2) world: vec3f,
    @location(3) light: vec2f,
    // Texture layer, or -1 - n for decal n.
    @location(4) @interpolate(flat) layer: i32,
}
struct Placed {
    world: vec3f,
    uv: vec2f,
    light: vec2f,
    layer: i32,
}
fn place(i: u32, face: vec2u) -> Placed {
    let cell = vec3i(vec3u(face.x & 15u, face.x >> 8u & 15u, face.x >> 4u & 15u));
    let slot = face.x >> 21u | (face.y >> 20u) << 11u;
    let quad = quads[face.y & 0xfffffu];
    let corner = quad.corners[i];
    var out: Placed;
    out.world = vec3f(origins[slot].xyz - globals.base.xyz + cell) + corner.xyz;
    out.uv = vec2f(corner.w, quad.v[i]);
    let shade = 1.0 - 0.102 * f32(face.x >> (12u + 2u * i) & 3u);
    let terrain = select(1.0, 0.65, (face.x >> 20u & 1u) == 1u);
    out.light = vec2f(quad.light * shade * terrain, quad.shadow);
    out.layer = i32(quad.layer);
    return out;
}
fn sun_position(world: vec3f) -> vec3f {
    let p = globals.sun * vec4f(world, 1.0);
    return vec3f(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5, p.z);
}
fn corner(p: Placed, view: mat4x4f) -> Corner {
    var out: Corner;
    out.clip = view * vec4f(p.world, 1.0);
    out.uv = p.uv;
    out.sun = sun_position(p.world);
    out.world = p.world;
    out.light = p.light;
    out.layer = p.layer;
    return out;
}
@vertex fn block(@builtin(vertex_index) i: u32, @location(0) face: vec2u) -> Corner {
    return corner(place(i, face), globals.view);
}
@vertex fn block_shadow(@builtin(vertex_index) i: u32, @location(0) face: vec2u) -> Corner {
    return corner(place(i, face), globals.sun);
}
struct Loose {
    @location(0) position: vec3f,
    @location(1) uv: vec2f,
    @location(2) light: vec2f,
    @location(3) layer: i32,
}
fn loose_corner(v: Loose, slot: u32) -> Placed {
    let world = v.position + vec3f(origins[slot].xyz - globals.base.xyz);
    return Placed(world, v.uv, v.light, v.layer);
}
@vertex fn loose(v: Loose, @builtin(instance_index) slot: u32) -> Corner {
    return corner(loose_corner(v, slot), look.view);
}
@vertex fn loose_shadow(v: Loose, @builtin(instance_index) slot: u32) -> Corner {
    return corner(loose_corner(v, slot), globals.sun);
}

fn texel(uv: vec2f, layer: i32) -> vec4f {
    // Both are sampled, because derivatives need uniform control flow.
    let block = textureSample(atlas, atlas_sampler, uv, max(layer, 0));
    let decal = textureSample(decals, decal_sampler, uv, max(-1 - layer, 0));
    return select(block, decal, layer < 0);
}
fn occlusion(p: vec3f) -> f32 {
    if globals.lit == 0u || any(p < vec3f(0.0)) || any(p > vec3f(1.0)) {
        return 0.0;
    }
    var sum = 0.0;
    for (var y = -1; y < 2; y++) {
        for (var x = -1; x < 2; x++) {
            let at = p.xy + vec2f(f32(x), f32(y)) / 2048.0;
            sum += textureSampleCompareLevel(shadow_map, shadow_sampler, at, p.z - 0.00018);
        }
    }
    return 1.0 - sum / 9.0;
}
fn shaded(in: Corner, c: vec4f) -> vec3f {
    let dark = occlusion(in.sun) * in.light.y;
    var rgb = c.rgb * in.light.x * mix(vec3f(1.09, 1.065, 1.02), vec3f(0.69, 0.75, 0.86), dark);
    if globals.night == 1u && in.light.y > 0.0 {
        var glow = 0.0;
        for (var i = 0u; i < globals.lamp_count; i++) {
            let away = length(in.world - globals.lamps[i].xyz);
            glow = max(glow, clamp((globals.lamps[i].w - away * 1.6) / 15.0, 0.0, 1.0));
        }
        rgb = c.rgb * in.light.x * (vec3f(0.27, 0.36, 0.56) + vec3f(1.08, 0.72, 0.30) * glow * glow);
    }
    return mix(vec3f(dot(rgb, vec3f(0.22, 0.7, 0.08))), rgb, 1.12);
}
@fragment fn surface(in: Corner) -> @location(0) vec4f {
    let c = texel(in.uv, in.layer);
    if c.a < 0.08 {
        discard;
    }
    return vec4f(shaded(in, c), c.a);
}
@fragment fn looked(in: Corner) -> @location(0) vec4f {
    let c = texel(in.uv, in.layer);
    if c.a < 0.08 {
        discard;
    }
    let rgb = shaded(in, c);
    if look.mode == 0u {
        return vec4f(rgb, c.a);
    }
    let removing = look.mode == 2u;
    let tint = select(vec3f(0.32, 1.0, 0.77), vec3f(1.0, 0.26, 0.19), removing);
    var aim = 1.0;
    if look.mode == 3u {
        // Keep the block under the crosshair visible through a close preview.
        aim = mix(0.20, 1.0, smoothstep(0.012, 0.28, length(in.clip.xy - look.reticle) / look.reticle.y));
    }
    let coverage = max(0.4, sqrt(c.a));
    // What will be placed looks almost solid. What will go lets the block under it through.
    let strength = select(0.82, 0.63, removing) * look.opacity * aim * coverage;
    return vec4f(mix(rgb, tint, select(0.13, 0.46, removing)), strength);
}
@fragment fn cutout(in: Corner) {
    if texel(in.uv, in.layer).a < 0.45 {
        discard;
    }
}
