// Vector pass: anti-aliased border and river segments, one instance per segment.

const KIND_COUNTRY: u32 = 0u;
const KIND_PROVINCE: u32 = 1u;
const KIND_COAST: u32 = 2u;
const KIND_RIVER: u32 = 3u;

struct LineOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) px: vec2<f32>,
    @location(1) @interpolate(flat) a: vec2<f32>,
    @location(2) @interpolate(flat) b: vec2<f32>,
    // half width (px), round caps flag
    @location(3) @interpolate(flat) style: vec2<f32>,
    @location(4) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs_line(
    @builtin(vertex_index) vi: u32,
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) kind: u32,
) -> LineOut {
    let zoom = u.p0.x;
    let ppp = u.p1.z;
    let zpt = zoom / ppp;
    let half = u.view.xy * 0.5;
    let sa = (a - u.view.zw) * zoom + half;
    let sb = (b - u.view.zw) * zoom + half;

    let k = kind & 0xffu;
    let weight = f32(kind >> 8u);
    var hw = 0.8 * ppp;
    var color = vec4<f32>(0.0);
    var round_caps = 1.0;
    if (k == KIND_COUNTRY) {
        // At least ~0.8 texel so the line always covers the raster's pixel steps.
        hw = max(0.85 * ppp, 0.8 * zoom);
        color = vec4<f32>(hex(44.0, 34.0, 30.0), 0.78);
    } else if (k == KIND_COAST) {
        hw = max(0.5 * ppp, 0.7 * zoom);
        color = vec4<f32>(hex(16.0, 30.0, 46.0), 0.92);
    } else if (k == KIND_PROVINCE) {
        hw = 0.35 * ppp;
        color = vec4<f32>(hex(52.0, 40.0, 32.0), 0.22 * smoothstep(0.22, 0.8, zpt));
        round_caps = 0.0;
    } else {
        // Rivers: big rivers always, smaller ones fade in with zoom.
        let vis = clamp(weight - (8.5 - zpt * 9.0), 0.0, 1.0);
        hw = (0.2 + weight * 0.08) * ppp * clamp(zpt, 0.6, 1.5);
        color = vec4<f32>(hex(58.0, 104.0, 138.0), 0.85 * vis);
    }

    var o: LineOut;
    let corner = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    )[vi];
    let d = sb - sa;
    let len = length(d);
    var dir = vec2<f32>(1.0, 0.0);
    if (len > 1e-4) {
        dir = d / len;
    }
    let n = vec2<f32>(-dir.y, dir.x);
    let e = hw + 1.0;
    let p = mix(sa, sb, corner.x) + n * corner.y * e + dir * (corner.x * 2.0 - 1.0) * e * round_caps;
    var clip = p / u.view.xy * 2.0 - 1.0;
    clip.y = -clip.y;
    if (color.a <= 0.001) {
        clip = vec2<f32>(-10.0, -10.0); // cull invisible lines
    }
    o.pos = vec4<f32>(clip, 0.0, 1.0);
    o.px = p;
    o.a = sa;
    o.b = sb;
    o.style = vec2<f32>(hw, round_caps);
    o.color = color;
    return o;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    let pa = in.px - in.a;
    let ba = in.b - in.a;
    let l2 = max(dot(ba, ba), 1e-6);
    let t = dot(pa, ba) / l2;
    var cov = 1.0;
    if (in.style.y < 0.5 && (t < 0.0 || t > 1.0)) {
        cov = 0.0; // butt caps: no overlap at joints for translucent lines
    }
    let d = length(pa - ba * clamp(t, 0.0, 1.0));
    cov *= clamp(in.style.x + 0.5 - d, 0.0, 1.0);
    let alpha = in.color.a * cov;
    return vec4<f32>(finish(in.color.rgb) * alpha, alpha);
}
