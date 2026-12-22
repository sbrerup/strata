// Sky, background and the work plane's grid behind everything else.
struct Floor {
    sun: mat4x4f,
    eye: vec4f,
    center: vec4f,
    forward: vec4f,
    right: vec4f,
    up: vec4f,
    // The base cell: as it is, and within one large grid step so lines stay sharp far out.
    base: vec4f,
    wrapped: vec4f,
    mirror: vec2f,
    half_span: f32,
    aspect: f32,
    scale: f32,
    depth: f32,
    range: f32,
    spacing: f32,
    axis: u32,
    grid: u32,
    ortho: u32,
    mirrors: u32,
    night: u32,
    playing: u32,
    lit: u32,
    unused: u32,
}
@group(0) @binding(0) var<uniform> floor_: Floor;
@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;

struct Screen {
    @builtin(position) clip: vec4f,
    @location(0) coord: vec2f,
}
@vertex fn screen(@builtin(vertex_index) i: u32) -> Screen {
    let coord = vec2f(f32(i << 1u & 2u), f32(i & 2u)) * 2.0 - 1.0;
    // Depth 0 is the far end.
    return Screen(vec4f(coord, 0.0, 1.0), coord);
}
fn plane(p: vec3f) -> vec2f {
    if floor_.axis == 0u { return p.zy; }
    if floor_.axis == 1u { return p.xz; }
    return p.xy;
}
fn lines(p: vec2f, width: vec2f) -> f32 {
    let d = abs(fract(p - 0.5) - 0.5) / max(width, vec2f(0.0001));
    return 1.0 - min(min(d.x, d.y), 1.0);
}
fn occlusion(world: vec3f) -> f32 {
    let q = floor_.sun * vec4f(world, 1.0);
    let p = vec3f(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5, q.z);
    if floor_.lit == 0u || any(p < vec3f(0.0)) || any(p > vec3f(1.0)) {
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
fn cloud_cell(p: vec2f) -> f32 {
    let f = floor(p);
    var q = fract(vec3f(f.x, f.y, f.x) * vec3f(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
fn landscape(dir: vec3f, t: f32) -> vec3f {
    let night = floor_.night == 1u;
    let horizon = select(vec3f(0.83, 0.90, 0.93), vec3f(0.19, 0.254, 0.39), night);
    let zenith = select(vec3f(0.21, 0.56, 0.87), vec3f(0.035, 0.06, 0.142), night);
    var sky = mix(horizon, zenith, smoothstep(0.0, 0.83, dir.y));
    let p = floor_.eye.xyz + dir * t;
    let uv = p.xz + floor_.wrapped.xz;
    let width = fwidth(uv);
    if dir.y > 0.01 {
        let c = dir.xz / dir.y * vec2f(4.0, 8.0) + (floor_.eye.xz + floor_.base.xz) * 0.03;
        let clouds = cloud_cell(c) * 0.25 + cloud_cell(c * 0.5 + 17.3) * 0.4 + cloud_cell(c * 0.21 + 5.7) * 0.35;
        let sun = max(0.0, dot(dir, normalize(vec3f(-0.55, 1.0, 0.48))));
        sky = mix(sky, select(vec3f(1.0, 0.99, 0.95), vec3f(0.32, 0.43, 0.58), night),
            smoothstep(0.54, 0.83, clouds) * smoothstep(0.04, 0.4, dir.y) * 0.65);
        sky += vec3f(1.0, 0.94, 0.76) * (0.55 * pow(sun, 60.0) + 0.6 * smoothstep(0.998, 0.999, sun));
    }
    if floor_.grid == 0u || t < 0.0 {
        return mix(sky, zenith * 0.58, smoothstep(0.0, 0.85, -dir.y));
    }
    var ground = select(vec3f(0.418, 0.57, 0.566), vec3f(0.118, 0.17, 0.225), night);
    let fade = (1.0 - smoothstep(6.0, 38.0, t)) * smoothstep(0.0, 0.17, -dir.y);
    ground += vec3f(0.16, 0.19, 0.2) * (lines(uv, width) * 0.75 + lines(uv / 8.0, width / 8.0)) * fade;
    ground *= 1.0 - 0.36 * occlusion(p);
    return mix(ground, horizon, smoothstep(4.0, 64.0, t));
}
@fragment fn background(in: Screen) -> @location(0) vec4f {
    let coord = in.coord;
    let ortho = floor_.ortho == 1u;
    let offset = floor_.half_span * (floor_.right.xyz * coord.x * floor_.aspect + floor_.up.xyz * coord.y);
    let origin = select(floor_.eye.xyz, floor_.eye.xyz + offset * floor_.scale, ortho);
    let dir = select(normalize(floor_.forward.xyz + offset), floor_.forward.xyz, ortho);
    let slope = dir[floor_.axis];
    var t = -1.0;
    if abs(slope) >= 0.001 {
        t = (floor_.depth - origin[floor_.axis]) / slope;
    }
    if floor_.playing == 1u {
        return vec4f(landscape(dir, t), 1.0);
    }
    let p = origin + dir * t;
    let near = plane(p);
    // Widths come before any branch, because derivatives need uniform control flow.
    let width = fwidth(near);
    let width_xz = fwidth(p.xz);
    let vignette = length(coord * vec2f(0.79, 1.0) + vec2f(0.0, 0.15));
    var bg = mix(vec3f(0.137, 0.157, 0.194), vec3f(0.243, 0.28, 0.333), 1.0 - smoothstep(0.0, 1.62, vignette));
    if floor_.night == 1u {
        bg *= vec3f(0.28, 0.37, 0.57);
    }
    let limit = floor_.scale * 12.0 + select(3000.0, 1000.0, ortho);
    if t >= 0.0 && t * dot(dir, floor_.forward.xyz) <= limit {
        let dist = length(plane(floor_.center.xyz) - near) / floor_.range;
        let fade = (1.0 - smoothstep(0.15, 1.18, dist)) * smoothstep(0.0, 0.22, abs(slope));
        if floor_.grid == 1u {
            let q = (near + plane(floor_.wrapped.xyz)) / floor_.spacing;
            let w = width / floor_.spacing;
            bg += vec3f(0.079, 0.088, 0.106) * (lines(q, w) * 0.65 + lines(q / 8.0, w / 8.0) * 0.8) * fade;
            let uv = near + plane(floor_.base.xyz);
            let axis = 1.0 - smoothstep(vec2f(0.25), vec2f(1.35), abs(uv) / max(width, vec2f(0.0001)));
            let x = vec3f(0.93, 0.38, 0.38);
            let y = vec3f(0.52, 0.84, 0.59);
            let z = vec3f(0.32, 0.54, 0.91);
            bg = mix(bg, select(y, z, floor_.axis == 1u), axis.x * fade * 0.75);
            bg = mix(bg, select(x, z, floor_.axis == 0u), axis.y * fade * 0.65);
            let away = abs(p.xz - floor_.mirror) / max(width_xz, vec2f(0.0001));
            let guide = 1.0 - smoothstep(vec2f(0.4), vec2f(1.5), away);
            if (floor_.mirrors & 1u) != 0u && floor_.axis != 0u {
                bg = mix(bg, vec3f(0.39, 0.92, 0.75), guide.x * fade * 0.9);
            }
            if (floor_.mirrors & 2u) != 0u && floor_.axis != 2u {
                bg = mix(bg, vec3f(0.39, 0.92, 0.75), guide.y * fade * 0.9);
            }
        }
        if floor_.axis == 1u {
            bg *= 1.0 - 0.42 * occlusion(p);
        }
    }
    return vec4f(bg, 1.0);
}
