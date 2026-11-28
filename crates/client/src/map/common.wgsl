// Shared by map.wgsl and lines.wgsl (prepended at load time).

struct Uniforms {
    // view size in physical px (xy), camera center in map px (zw)
    view: vec4<f32>,
    // zoom (physical px per map px), map width, map height, hovered province id
    p0: vec4<f32>,
    // selected province id, sRGB-target flag, pixels per point, map mode
    p1: vec4<f32>,
    // lon_min, pixels per degree, Miller y of the top edge, px per Miller unit
    geo: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
// R16Uint province ids, one texel per map pixel, 0 = water.
@group(0) @binding(1) var ids: texture_2d<u32>;
// Row 0: fill color per province. Row 1: owner index + 1. Row 2: occupier color (a = 1 if occupied).
@group(0) @binding(2) var palette: texture_2d<f32>;
// Distance fields: r = to country border (x8), g = sea to land (x2), b = land to sea (x8), a = to province border (x8).
@group(0) @binding(3) var fields: texture_2d<f32>;
@group(0) @binding(4) var lin: sampler;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(c, vec3<f32>(2.2));
}

// Converts a gamma-space color to whatever the framebuffer expects.
fn finish(c: vec3<f32>) -> vec3<f32> {
    if (u.p1.y > 0.5) {
        return to_linear(c);
    }
    return c;
}

fn hex(r: f32, g: f32, b: f32) -> vec3<f32> {
    return vec3<f32>(r, g, b) / 255.0;
}
