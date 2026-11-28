// Province-ID map shader.
// ids:     R16Uint, one texel per map pixel, 0 = sea.
// palette: Rgba8Unorm, width = province count + 1, 2 rows:
//          row 0 = fill color, row 1 = country index (r = low byte, g = high byte).

struct Uniforms {
    // view size in physical px (xy), camera center in map px (zw)
    view: vec4<f32>,
    // zoom in physical px per map px, map width, map height, hovered id
    p0: vec4<f32>,
    // selected id, srgb target flag, unused, unused
    p1: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var ids: texture_2d<u32>;
@group(0) @binding(2) var palette: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Fullscreen triangle covering the callback viewport.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: VsOut;
    o.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

fn id_at(t: vec2<i32>) -> u32 {
    let size = vec2<i32>(i32(u.p0.y), i32(u.p0.z));
    if (t.x < 0 || t.y < 0 || t.x >= size.x || t.y >= size.y) {
        return 0u;
    }
    return textureLoad(ids, t, 0).r;
}

fn country_of(id: u32) -> u32 {
    let c = textureLoad(palette, vec2<i32>(i32(id), 1), 0);
    return u32(round(c.r * 255.0)) + 256u * u32(round(c.g * 255.0));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(c, vec3<f32>(2.2));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let local = in.uv * u.view.xy;
    let zoom = u.p0.x;
    let m = u.view.zw + (local - u.view.xy * 0.5) / zoom;
    let t = vec2<i32>(floor(m));
    let id = id_at(t);

    let sea = vec3<f32>(0.62, 0.72, 0.78);
    var col: vec3<f32>;
    if (id == 0u) {
        let outside = m.x < 0.0 || m.y < 0.0 || m.x >= u.p0.y || m.y >= u.p0.z;
        col = select(sea, sea * 0.8, outside);
    } else {
        col = textureLoad(palette, vec2<i32>(i32(id), 0), 0).rgb;
        if (f32(id) == u.p0.w) {
            col = mix(col, vec3<f32>(1.0), 0.25);
        }
        if (f32(id) == u.p1.x) {
            col = mix(col, vec3<f32>(1.0, 0.95, 0.7), 0.45);
        }
    }

    // Borders: a band ~1 screen px wide on texel edges where the neighbor differs.
    let w = clamp(1.25 / zoom, 0.0, 1.0);
    let f = m - floor(m);
    var prov_edge = false;
    var country_edge = false;
    var coast_edge = false;
    let offs = array<vec2<i32>, 4>(vec2<i32>(-1, 0), vec2<i32>(1, 0), vec2<i32>(0, -1), vec2<i32>(0, 1));
    let near = array<bool, 4>((f.x < w), (f.x > 1.0 - w), (f.y < w), (f.y > 1.0 - w));
    let my_country = country_of(id);
    for (var k = 0; k < 4; k++) {
        if (!near[k]) {
            continue;
        }
        let n = id_at(t + offs[k]);
        if (n == id) {
            continue;
        }
        if (n == 0u || id == 0u) {
            coast_edge = true;
        } else if (country_of(n) != my_country) {
            country_edge = true;
        } else {
            prov_edge = true;
        }
    }
    if (country_edge) {
        col = col * 0.35;
    } else if (coast_edge) {
        col = mix(col, vec3<f32>(0.25, 0.35, 0.42), 0.7);
    } else if (prov_edge) {
        // Province borders fade in as you zoom in.
        let a = smoothstep(0.8, 2.5, zoom) * 0.35;
        col = mix(col, vec3<f32>(0.0), a);
    }

    if (u.p1.y > 0.5) {
        col = to_linear(col);
    }
    return vec4<f32>(col, 1.0);
}
