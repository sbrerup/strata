// One pixel of the finished picture for each pixel of the window.
@group(0) @binding(0) var picture: texture_2d<f32>;

struct Screen {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
}
@vertex fn screen(@builtin(vertex_index) i: u32) -> Screen {
    let c = vec2f(f32(i << 1u & 2u), f32(i & 2u));
    let size = vec2f(textureDimensions(picture));
    return Screen(vec4f(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0), c * size);
}
@fragment fn copy(in: Screen) -> @location(0) vec4f {
    return vec4f(textureLoad(picture, vec2i(in.at), 0).rgb, 1.0);
}
