// Fill pass: political colors, ocean shading, graticule, highlights.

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

fn fill_of(id: u32) -> vec3<f32> {
    return textureLoad(palette, vec2<i32>(i32(id), 0), 0).rgb;
}

// Integer hash -> [0, 1).
fn hash21(p: vec2<i32>) -> f32 {
    var h = u32(p.x) * 374761393u + u32(p.y) * 668265263u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h) * (1.0 / 4294967296.0);
}

// Smooth value noise in [0, 1).
fn vnoise(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<i32>(1, 0));
    let c = hash21(i + vec2<i32>(0, 1));
    let d = hash21(i + vec2<i32>(1, 1));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        v += amp * vnoise(q);
        q = q * 2.03 + vec2<f32>(17.0, 31.0);
        amp *= 0.5;
    }
    return v / 0.9375;
}

// 1 on a graticule line, 0 elsewhere, about 1 screen px wide.
fn grid_line(v: f32, step: f32) -> f32 {
    let g = abs(fract(v / step + 0.5) - 0.5) * step;
    let px = g / max(fwidth(v), 1e-6);
    return 1.0 - smoothstep(0.4, 1.4, px);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let zoom = u.p0.x;
    let ppp = u.p1.z;
    let size = u.p0.yz;
    let m = u.view.zw + (in.uv * u.view.xy - u.view.xy * 0.5) / zoom;
    let pts_per_px = zoom / ppp; // screen points per map pixel

    // Graticule every 5 degrees (Miller inverse for latitude). Derivatives must be
    // taken in uniform control flow, so this comes before any early return.
    let lon = u.geo.x + m.x / u.geo.y;
    let ym = u.geo.z - m.y / u.geo.w;
    let lat = degrees((atan(exp(ym / 1.25)) - 0.78539816) / 0.4);
    let grid = max(grid_line(lon, 5.0), grid_line(lat, 5.0));

    // Screen vignette, shared by the map and the area beyond its edges.
    let vq = (in.uv - 0.5) * vec2<f32>(1.0, u.view.y / max(u.view.x, 1.0));
    let vignette = 1.0 - 0.32 * smoothstep(0.30, 0.75, length(vq) * 1.15);

    let deep = hex(24.0, 46.0, 74.0);
    let shelf = hex(46.0, 84.0, 112.0);
    if (m.x < 0.0 || m.y < 0.0 || m.x >= size.x || m.y >= size.y) {
        return vec4<f32>(finish(deep * 0.75 * vignette), 1.0);
    }
    // Large mottling and fine grain, both fixed to the map so they pan with it.
    let mottle = fbm(m / 34.0);
    let grain = vnoise(m * 0.9) * 0.6 + vnoise(m * 2.3) * 0.4;

    // Bilinear blend of the four nearest texels: smooth coastlines and soft
    // province transitions underneath the vector borders.
    let q = m - 0.5;
    let base = floor(q);
    let f = q - base;
    let ib = vec2<i32>(base);
    let i00 = id_at(ib);
    let i10 = id_at(ib + vec2<i32>(1, 0));
    let i01 = id_at(ib + vec2<i32>(0, 1));
    let i11 = id_at(ib + vec2<i32>(1, 1));
    let w00 = (1.0 - f.x) * (1.0 - f.y);
    let w10 = f.x * (1.0 - f.y);
    let w01 = (1.0 - f.x) * f.y;
    let w11 = f.x * f.y;
    var land_w = 0.0;
    var land = vec3<f32>(0.0);
    if (i00 != 0u) { land_w += w00; land += fill_of(i00) * w00; }
    if (i10 != 0u) { land_w += w10; land += fill_of(i10) * w10; }
    if (i01 != 0u) { land_w += w01; land += fill_of(i01) * w01; }
    if (i11 != 0u) { land_w += w11; land += fill_of(i11) * w11; }
    land = land / max(land_w, 1e-4);

    let fld = textureSampleLevel(fields, lin, m / size, 0.0);
    let d_country = fld.r * 255.0 / 8.0 * pts_per_px; // screen points
    let d_sea = fld.g * 255.0 / 2.0;                   // map px
    let d_prov = fld.a * 255.0 / 8.0 * pts_per_px;     // screen points

    // Ocean: lighter shelf near coasts, deep water offshore, a soft coastal halo.
    var sea = mix(shelf, deep, smoothstep(0.0, 80.0, d_sea + (mottle - 0.5) * 30.0));
    sea += vec3<f32>(0.05, 0.08, 0.09) * (1.0 - smoothstep(0.0, 7.0, d_sea * pts_per_px));
    sea *= 0.94 + 0.10 * mottle + 0.03 * (grain - 0.5);
    sea = mix(sea, sea + vec3<f32>(0.04, 0.05, 0.05), grid * 0.35);

    // Land, painted on paper: soften and warm the flat fill, then add paper
    // mottling, grain and pigment pooling along country borders.
    let lum = dot(land, vec3<f32>(0.299, 0.587, 0.114));
    land = mix(vec3<f32>(lum), land, 1.05) * vec3<f32>(1.03, 1.0, 0.94);
    land = mix(land, hex(238.0, 226.0, 198.0), 0.06);
    land *= 0.90 + 0.14 * mottle;
    land *= 0.965 + 0.07 * grain;
    let edge = 1.0 - smoothstep(0.0, 11.0 + 6.0 * mottle, d_country);
    land = mix(land, land * vec3<f32>(0.70, 0.68, 0.70), edge * 0.6);
    // A thin lit band just inside each border, like a watercolor rim.
    let rim = smoothstep(1.0, 3.0, d_country) * (1.0 - smoothstep(3.0, 6.0, d_country));
    land = mix(land, land * 1.08, rim * 0.5);

    // Hover/selection weights use the same bilinear weights as the fill, so the
    // highlight edge is as smooth as everything else.
    let hov = u.p0.w;
    let sel = u.p1.x;
    let w_hov = select(0.0, w00, f32(i00) == hov) + select(0.0, w10, f32(i10) == hov)
        + select(0.0, w01, f32(i01) == hov) + select(0.0, w11, f32(i11) == hov);
    let w_sel = select(0.0, w00, f32(i00) == sel) + select(0.0, w10, f32(i10) == sel)
        + select(0.0, w01, f32(i01) == sel) + select(0.0, w11, f32(i11) == sel);
    land = mix(land, vec3<f32>(1.0), 0.18 * w_hov / max(land_w, 1e-4));
    let ring = 1.0 - smoothstep(1.0, 4.0, d_prov);
    land = mix(land, vec3<f32>(1.0, 0.96, 0.82), (0.22 + ring * 0.55) * w_sel / max(land_w, 1e-4));

    // Occupation: diagonal stripes in the occupier's color.
    let cid = id_at(vec2<i32>(floor(m)));
    if (cid != 0u) {
        let occ = textureLoad(palette, vec2<i32>(i32(cid), 2), 0);
        if (occ.a > 0.5) {
            let s = fract((in.uv.x * u.view.x + in.uv.y * u.view.y) / (10.0 * ppp));
            let stripe = smoothstep(0.42, 0.5, s) - smoothstep(0.92, 1.0, s);
            land = mix(land, occ.rgb, 0.7 * stripe);
        }
    }

    let col = mix(sea, land, smoothstep(0.0, 1.0, land_w));
    return vec4<f32>(finish(col * vignette), 1.0);
}
