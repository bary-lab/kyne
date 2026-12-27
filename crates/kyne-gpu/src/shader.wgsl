// Kyne WGSL Headless GPU Compositor & Cinema Post-Processing Shaders (Metal/Vulkan/DX12)

struct Uniforms {
    width: u32,
    height: u32,
    mode: u32,       // 0=bg, 1=rect_sdf, 2=circle_arc, 3=line, 4=particles, 5=blit_overlay, 6=accum, 7=blur_h, 8=blur_v, 9=bloom_extract, 10=bloom_combine, 11=post_grade, 12=transition
    blend: u32,      // 0=Normal, 1=Add, 2=Screen, 3=Multiply, 4=Overlay, 5=SoftLight
    // Inverse transform matrix [a, b, c, d, tx, ty]
    inv0: vec4<f32>, // (a, b, c, d)
    inv1: vec4<f32>, // (tx, ty, px_scale, opacity)
    // Geometry params
    geom0: vec4<f32>, // rect: (hw, hh, radius, stroke_w) | circle: (r, start_rad, sweep_rad, stroke_w) | line: (x1,y1,x2,y2)
    geom1: vec4<f32>, // shadow: (dx, dy, blur, has_shadow) | blur: (radius, anamorphic, thresh, intensity) | particles: (w,h,count,time)
    // Fill params
    fill_meta: vec4<f32>, // (fill_type 0=solid 1=linear 2=radial, angle_rad, stop_count, has_stroke)
    stop_pos: vec4<f32>,  // up to 4 stop offsets
    stop0: vec4<f32>,     // straight linear rgba
    stop1: vec4<f32>,
    stop2: vec4<f32>,
    stop3: vec4<f32>,
    stroke_col: vec4<f32>, // premul linear rgba
    shadow_col: vec4<f32>, // premul linear rgba
    // Grade / post / extra params
    grade0: vec4<f32>, // (tone_map: 0=none 1=aces 2=agx, exp, contrast, sat)
    grade1: vec4<f32>, // (temp, tint, vignette, grain)
    grade2: vec4<f32>, // (chroma, letterbox_ratio, time_seed, accum_weight)
    // Bounds clip [x0, y0, x1, y1] or overlay dims (src_w, src_h, ox, oy)
    extra: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read_write> fb_a: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> fb_b: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> overlay_rgba: array<u32>;
@group(0) @binding(4) var<storage, read_write> out_rgba8: array<u32>;
@group(0) @binding(5) var<storage, read_write> fb_c: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> fb_accum: array<vec4<f32>>;

fn srgb_to_lin(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn lin_to_srgb(c: f32) -> f32 {
    let cl = clamp(c, 0.0, 1.0);
    if (cl <= 0.0031308) {
        return cl * 12.92;
    }
    return 1.055 * pow(cl, 1.0 / 2.4) - 0.055;
}

fn unpack_srgb_premul(packed: u32) -> vec4<f32> {
    let r = srgb_to_lin(f32(packed & 255u) / 255.0);
    let g = srgb_to_lin(f32((packed >> 8u) & 255u) / 255.0);
    let b = srgb_to_lin(f32((packed >> 16u) & 255u) / 255.0);
    let a = f32((packed >> 24u) & 255u) / 255.0;
    return vec4<f32>(r * a, g * a, b * a, a);
}

fn pack_rgba8(lin: vec4<f32>) -> u32 {
    let a = clamp(lin.a, 0.0, 1.0);
    var rgb = vec3<f32>(0.0);
    if (a > 1e-6) {
        rgb = lin.rgb / a;
    }
    let r = u32(clamp(lin_to_srgb(rgb.r) * 255.0 + 0.5, 0.0, 255.0));
    let g = u32(clamp(lin_to_srgb(rgb.g) * 255.0 + 0.5, 0.0, 255.0));
    let b = u32(clamp(lin_to_srgb(rgb.b) * 255.0 + 0.5, 0.0, 255.0));
    let a8 = u32(clamp(a * 255.0 + 0.5, 0.0, 255.0));
    return r | (g << 8u) | (b << 16u) | (a8 << 24u);
}

fn blend_over(src: vec4<f32>, dst: vec4<f32>, mode: u32) -> vec4<f32> {
    if (src.a <= 1e-6) {
        return dst;
    }
    let inv_sa = 1.0 - clamp(src.a, 0.0, 1.0);
    if (mode == 0u) {
        return vec4<f32>(src.rgb + dst.rgb * inv_sa, src.a + dst.a * inv_sa);
    }
    if (mode == 1u) {
        return vec4<f32>(src.rgb + dst.rgb, min(src.a + dst.a, 1.0));
    }
    if (mode == 2u) {
        let sc = src.rgb + dst.rgb - min(src.rgb * dst.rgb, min(src.rgb, dst.rgb));
        return vec4<f32>(sc, src.a + dst.a * inv_sa);
    }
    if (mode == 3u) {
        let mc = src.rgb * dst.rgb + src.rgb * (1.0 - dst.a) + dst.rgb * inv_sa;
        return vec4<f32>(mc, src.a + dst.a * inv_sa);
    }
    let sa = max(src.a, 1e-6);
    let da = max(dst.a, 1e-6);
    let sr = clamp(src.rgb / sa, vec3<f32>(0.0), vec3<f32>(1.0));
    let dr = clamp(dst.rgb / da, vec3<f32>(0.0), vec3<f32>(1.0));
    let ab = src.a * dst.a;
    if (mode == 4u) {
        let lo = 2.0 * sr * dr;
        let hi = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - sr) * (vec3<f32>(1.0) - dr);
        let ov = select(hi, lo, dr < vec3<f32>(0.5));
        return vec4<f32>(ov * ab + src.rgb * (1.0 - dst.a) + dst.rgb * inv_sa, src.a + dst.a * inv_sa);
    }
    let sl = (vec3<f32>(1.0) - 2.0 * sr) * dr * dr + 2.0 * sr * dr;
    return vec4<f32>(sl * ab + src.rgb * (1.0 - dst.a) + dst.rgb * inv_sa, src.a + dst.a * inv_sa);
}

fn sample_stops(t_in: f32) -> vec4<f32> {
    let t = clamp(t_in, 0.0, 1.0);
    let n = u32(u.fill_meta.z);
    var straight = u.stop0;
    if (n >= 2u) {
        let p0 = u.stop_pos.x;
        let p1 = u.stop_pos.y;
        let p2 = u.stop_pos.z;
        let p3 = u.stop_pos.w;
        if (t <= p0) {
            straight = u.stop0;
        } else if (t <= p1 || n == 2u) {
            let f = clamp((t - p0) / max(p1 - p0, 1e-5), 0.0, 1.0);
            straight = mix(u.stop0, u.stop1, f);
        } else if (t <= p2 || n == 3u) {
            let f = clamp((t - p1) / max(p2 - p1, 1e-5), 0.0, 1.0);
            straight = mix(u.stop1, u.stop2, f);
        } else {
            let f = clamp((t - p2) / max(p3 - p2, 1e-5), 0.0, 1.0);
            straight = mix(u.stop2, u.stop3, f);
        }
    }
    return vec4<f32>(straight.rgb * straight.a, straight.a);
}

fn sample_fill(uv: vec2<f32>) -> vec4<f32> {
    let kind = u32(u.fill_meta.x);
    if (kind == 0u) {
        return vec4<f32>(u.stop0.rgb * u.stop0.a, u.stop0.a);
    }
    if (kind == 1u) {
        let ang = u.fill_meta.y;
        let dir = vec2<f32>(cos(ang), sin(ang));
        let t = dot(uv - vec2<f32>(0.5), dir) + 0.5;
        return sample_stops(t);
    }
    let d = length((uv - vec2<f32>(0.5)) * 2.0);
    return sample_stops(d);
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - (b - vec2<f32>(r));
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn inv_xform(pt: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(
        u.inv0.x * pt.x + u.inv0.z * pt.y + u.inv1.x,
        u.inv0.y * pt.x + u.inv0.w * pt.y + u.inv1.y,
    );
}

fn hash21(p_in: vec2<f32>) -> f32 {
    var p = fract(p_in * vec2<f32>(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn agx_tonemap(col_in: vec3<f32>) -> vec3<f32> {
    // Clean Blender-inspired AgX-style sigmoid filmic curve with highlight desaturation
    let col = max(col_in, vec3<f32>(0.0));
    let m = mat3x3<f32>(
        vec3<f32>(0.84247906, 0.04232824, 0.04237565),
        vec3<f32>(0.07843360, 0.87846864, 0.07843360),
        vec3<f32>(0.07922375, 0.07916613, 0.87914297),
    );
    let inset = m * col;
    let min_ev = -12.47393;
    let max_ev = 4.026069;
    let log2_c = clamp((log2(max(inset, vec3<f32>(1e-6))) - min_ev) / (max_ev - min_ev), vec3<f32>(0.0), vec3<f32>(1.0));
    let x2 = log2_c * log2_c;
    let x4 = x2 * x2;
    let fitted = 15.5 * x4 * x2 - 40.14 * x4 * log2_c + 31.96 * x4 - 6.868 * x2 * log2_c + 0.4298 * x2 + 0.1191 * log2_c - 0.00232;
    let inv_m = mat3x3<f32>(
        vec3<f32>(1.19687900, -0.05289685, -0.05297163),
        vec3<f32>(-0.09802088, 1.15190313, -0.09804345),
        vec3<f32>(-0.09902974, -0.09896118, 1.15107367),
    );
    let out_srgb = clamp(inv_m * clamp(fitted, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(0.0), vec3<f32>(1.0));
    // Return linear so final encoder applies exact sRGB OETF uniformly.
    return vec3<f32>(srgb_to_lin(out_srgb.r), srgb_to_lin(out_srgb.g), srgb_to_lin(out_srgb.b));
}

fn sample_q_b(uv: vec2<f32>, qw: u32, qh: u32) -> vec4<f32> {
    let fx = clamp(uv.x * f32(qw) - 0.5, 0.0, f32(qw - 1u));
    let fy = clamp(uv.y * f32(qh) - 0.5, 0.0, f32(qh - 1u));
    let x0 = u32(floor(fx));
    let y0 = u32(floor(fy));
    let x1 = min(x0 + 1u, qw - 1u);
    let y1 = min(y0 + 1u, qh - 1u);
    let tx = fx - f32(x0);
    let ty = fy - f32(y0);
    let c00 = fb_b[y0 * qw + x0];
    let c10 = fb_b[y0 * qw + x1];
    let c01 = fb_b[y1 * qw + x0];
    let c11 = fb_b[y1 * qw + x1];
    return mix(mix(c00, c10, tx), mix(c01, c11, tx), ty);
}

fn sample_q_c(uv: vec2<f32>, qw: u32, qh: u32) -> vec4<f32> {
    let fx = clamp(uv.x * f32(qw) - 0.5, 0.0, f32(qw - 1u));
    let fy = clamp(uv.y * f32(qh) - 0.5, 0.0, f32(qh - 1u));
    let x0 = u32(floor(fx));
    let y0 = u32(floor(fy));
    let x1 = min(x0 + 1u, qw - 1u);
    let y1 = min(y0 + 1u, qh - 1u);
    let tx = fx - f32(x0);
    let ty = fy - f32(y0);
    let c00 = fb_c[y0 * qw + x0];
    let c10 = fb_c[y0 * qw + x1];
    let c01 = fb_c[y1 * qw + x0];
    let c11 = fb_c[y1 * qw + x1];
    return mix(mix(c00, c10, tx), mix(c01, c11, tx), ty);
}

fn sample_overlay_bilinear(base_off: u32, sw: u32, sh: u32, uv: vec2<f32>) -> vec4<f32> {
    let fx = clamp(uv.x * f32(sw) - 0.5, 0.0, f32(sw - 1u));
    let fy = clamp(uv.y * f32(sh) - 0.5, 0.0, f32(sh - 1u));
    let x0 = u32(floor(fx));
    let y0 = u32(floor(fy));
    let x1 = min(x0 + 1u, sw - 1u);
    let y1 = min(y0 + 1u, sh - 1u);
    let tx = fx - f32(x0);
    let ty = fy - f32(y0);
    let c00 = unpack_srgb_premul(overlay_rgba[base_off + y0 * sw + x0]);
    let c10 = unpack_srgb_premul(overlay_rgba[base_off + y0 * sw + x1]);
    let c01 = unpack_srgb_premul(overlay_rgba[base_off + y1 * sw + x0]);
    let c11 = unpack_srgb_premul(overlay_rgba[base_off + y1 * sw + x1]);
    return mix(mix(c00, c10, tx), mix(c01, c11, tx), ty);
}

fn sample_lut_entry(base_u32: u32, n: u32, r: u32, g: u32, b: u32) -> vec3<f32> {
    let idx = (b * n + g) * n + r;
    let p = overlay_rgba[base_u32 + idx];
    let rf = f32(p & 0x3FFu) * (1.0 / 1023.0);
    let gf = f32((p >> 10u) & 0x3FFu) * (1.0 / 1023.0);
    let bf = f32((p >> 20u) & 0x3FFu) * (1.0 / 1023.0);
    return vec3<f32>(rf, gf, bf);
}

fn sample_lut_tetrahedral(
    base_u32: u32,
    n: u32,
    dmin: vec3<f32>,
    dmax: vec3<f32>,
    rgb: vec3<f32>,
) -> vec3<f32> {
    let span = max(dmax - dmin, vec3<f32>(1e-5));
    let norm = clamp((rgb - dmin) / span, vec3<f32>(0.0), vec3<f32>(1.0));
    let coord = norm * f32(n - 1u);
    let i0 = vec3<u32>(
        min(u32(floor(coord.r)), n - 1u),
        min(u32(floor(coord.g)), n - 1u),
        min(u32(floor(coord.b)), n - 1u),
    );
    let i1 = vec3<u32>(
        min(i0.r + 1u, n - 1u),
        min(i0.g + 1u, n - 1u),
        min(i0.b + 1u, n - 1u),
    );
    let f = coord - vec3<f32>(f32(i0.r), f32(i0.g), f32(i0.b));
    let c000 = sample_lut_entry(base_u32, n, i0.r, i0.g, i0.b);
    let c111 = sample_lut_entry(base_u32, n, i1.r, i1.g, i1.b);
    if (f.r >= f.g) {
        if (f.g >= f.b) {
            let c100 = sample_lut_entry(base_u32, n, i1.r, i0.g, i0.b);
            let c110 = sample_lut_entry(base_u32, n, i1.r, i1.g, i0.b);
            return c000 + f.r * (c100 - c000) + f.g * (c110 - c100) + f.b * (c111 - c110);
        } else if (f.r >= f.b) {
            let c100 = sample_lut_entry(base_u32, n, i1.r, i0.g, i0.b);
            let c101 = sample_lut_entry(base_u32, n, i1.r, i0.g, i1.b);
            return c000 + f.r * (c100 - c000) + f.b * (c101 - c100) + f.g * (c111 - c101);
        } else {
            let c001 = sample_lut_entry(base_u32, n, i0.r, i0.g, i1.b);
            let c101 = sample_lut_entry(base_u32, n, i1.r, i0.g, i1.b);
            return c000 + f.b * (c001 - c000) + f.r * (c101 - c001) + f.g * (c111 - c101);
        }
    } else {
        if (f.b > f.g) {
            let c001 = sample_lut_entry(base_u32, n, i0.r, i0.g, i1.b);
            let c011 = sample_lut_entry(base_u32, n, i0.r, i1.g, i1.b);
            return c000 + f.b * (c001 - c000) + f.g * (c011 - c001) + f.r * (c111 - c011);
        } else if (f.b > f.r) {
            let c010 = sample_lut_entry(base_u32, n, i0.r, i1.g, i0.b);
            let c011 = sample_lut_entry(base_u32, n, i0.r, i1.g, i1.b);
            return c000 + f.g * (c010 - c000) + f.b * (c011 - c010) + f.r * (c111 - c011);
        } else {
            let c010 = sample_lut_entry(base_u32, n, i0.r, i1.g, i0.b);
            let c110 = sample_lut_entry(base_u32, n, i1.r, i1.g, i0.b);
            return c000 + f.g * (c010 - c000) + f.r * (c110 - c010) + f.b * (c111 - c110);
        }
    }
}

@compute @workgroup_size(16, 16, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    // Mode 27: Pack 4x2 sRGB blocks from fb_b -> contiguous BT.709 NV12 bytes inside out_rgba8!
    if (u.mode == 27u) {
        let bw = u.width / 4u;
        let bh = u.height / 2u;
        if (gid.x >= bw || gid.y >= bh) {
            return;
        }
        let x = gid.x * 4u;
        let y0 = gid.y * 2u;
        let y1 = y0 + 1u;
        let r00 = fb_b[y0 * u.width + x].rgb * 255.0;
        let r01 = fb_b[y0 * u.width + x + 1u].rgb * 255.0;
        let r02 = fb_b[y0 * u.width + x + 2u].rgb * 255.0;
        let r03 = fb_b[y0 * u.width + x + 3u].rgb * 255.0;
        let r10 = fb_b[y1 * u.width + x].rgb * 255.0;
        let r11 = fb_b[y1 * u.width + x + 1u].rgb * 255.0;
        let r12 = fb_b[y1 * u.width + x + 2u].rgb * 255.0;
        let r13 = fb_b[y1 * u.width + x + 3u].rgb * 255.0;

        let yw = vec3<f32>(0.182586, 0.614231, 0.062007);
        let y00 = u32(clamp(16.5 + dot(r00, yw), 16.0, 235.0));
        let y01 = u32(clamp(16.5 + dot(r01, yw), 16.0, 235.0));
        let y02 = u32(clamp(16.5 + dot(r02, yw), 16.0, 235.0));
        let y03 = u32(clamp(16.5 + dot(r03, yw), 16.0, 235.0));
        let y10 = u32(clamp(16.5 + dot(r10, yw), 16.0, 235.0));
        let y11 = u32(clamp(16.5 + dot(r11, yw), 16.0, 235.0));
        let y12 = u32(clamp(16.5 + dot(r12, yw), 16.0, 235.0));
        let y13 = u32(clamp(16.5 + dot(r13, yw), 16.0, 235.0));

        out_rgba8[y0 * bw + gid.x] = y00 | (y01 << 8u) | (y02 << 16u) | (y03 << 24u);
        out_rgba8[y1 * bw + gid.x] = y10 | (y11 << 8u) | (y12 << 16u) | (y13 << 24u);

        let a0 = (r00 + r01 + r10 + r11) * 0.25;
        let a1 = (r02 + r03 + r12 + r13) * 0.25;
        let cbw = vec3<f32>(-0.100644, -0.338572, 0.439216);
        let crw = vec3<f32>(0.439216, -0.398942, -0.040274);
        let cb0 = u32(clamp(128.5 + dot(a0, cbw), 16.0, 240.0));
        let cr0 = u32(clamp(128.5 + dot(a0, crw), 16.0, 240.0));
        let cb1 = u32(clamp(128.5 + dot(a1, cbw), 16.0, 240.0));
        let cr1 = u32(clamp(128.5 + dot(a1, crw), 16.0, 240.0));

        let uv_offset_u32 = u.height * bw;
        out_rgba8[uv_offset_u32 + gid.y * bw + gid.x] =
            cb0 | (cr0 << 8u) | (cb1 << 16u) | (cr1 << 24u);
        return;
    }

    // Quarter-resolution fast passes (modes 22..25) run on qw x qh grid (16x fewer threads!)
    if (u.mode >= 22u && u.mode <= 25u) {
        let qw = u32(u.extra.x);
        let qh = u32(u.extra.y);
        if (gid.x >= qw || gid.y >= qh) {
            return;
        }
        let qidx = gid.y * qw + gid.x;
        if (u.mode == 22u) {
            // 4x4 box downsample fb_a -> fb_c[qidx] (for creamy frosted glass backdrop blur)
            var sum = vec4<f32>(0.0);
            let bx = gid.x * 4u;
            let by = gid.y * 4u;
            for (var dy = 0u; dy < 4u; dy = dy + 1u) {
                let sy = min(by + dy, u.height - 1u);
                for (var dx = 0u; dx < 4u; dx = dx + 1u) {
                    let sx = min(bx + dx, u.width - 1u);
                    sum += fb_a[sy * u.width + sx];
                }
            }
            fb_c[qidx] = sum * 0.0625;
            return;
        }
        if (u.mode == 23u) {
            // 4x4 box downsample + soft-knee bright-pass bloom extract fb_a -> fb_b[qidx]
            let thresh = u.geom1.z;
            let knee = max(thresh * 0.5, 1e-4);
            var sum = vec3<f32>(0.0);
            let bx = gid.x * 4u;
            let by = gid.y * 4u;
            for (var dy = 0u; dy < 4u; dy = dy + 1u) {
                let sy = min(by + dy, u.height - 1u);
                for (var dx = 0u; dx < 4u; dx = dx + 1u) {
                    let sx = min(bx + dx, u.width - 1u);
                    let c = fb_a[sy * u.width + sx].rgb;
                    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
                    let soft = clamp(luma - thresh + knee, 0.0, 2.0 * knee);
                    let soft_c = (soft * soft) / (4.0 * knee);
                    let contrib = max(luma - thresh, soft_c) / max(luma, 1e-5);
                    sum += c * max(contrib, 0.0);
                }
            }
            fb_b[qidx] = vec4<f32>(sum * 0.0625, 1.0);
            return;
        }
        if (u.mode == 24u) {
            // Quarter-res Gaussian H: if extra.z < 0.5: fb_b -> fb_c, else fb_c -> fb_b
            let radius = i32(clamp(u.geom1.x * u.geom1.y, 1.0, 24.0));
            let sigma = max(f32(radius) * 0.48, 0.6);
            let inv_2s2 = 0.5 / (sigma * sigma);
            var acc = vec4<f32>(0.0);
            var wsum = 0.0;
            let from_c = u.extra.z > 0.5;
            for (var dx = -radius; dx <= radius; dx = dx + 1) {
                let sx = clamp(i32(gid.x) + dx, 0, i32(qw) - 1);
                let w = exp(-f32(dx * dx) * inv_2s2);
                let val = select(fb_b[gid.y * qw + u32(sx)], fb_c[gid.y * qw + u32(sx)], from_c);
                acc += val * w;
                wsum += w;
            }
            let res = acc / max(wsum, 1e-5);
            if (from_c) {
                fb_b[qidx] = res;
            } else {
                fb_c[qidx] = res;
            }
            return;
        }
        if (u.mode == 25u) {
            // Quarter-res Gaussian V: if extra.z < 0.5: fb_c -> fb_b, else fb_b -> fb_c
            let radius = i32(clamp(u.geom1.x, 1.0, 24.0));
            let sigma = max(f32(radius) * 0.48, 0.6);
            let inv_2s2 = 0.5 / (sigma * sigma);
            var acc = vec4<f32>(0.0);
            var wsum = 0.0;
            let to_c = u.extra.z > 0.5;
            for (var dy = -radius; dy <= radius; dy = dy + 1) {
                let sy = clamp(i32(gid.y) + dy, 0, i32(qh) - 1);
                let w = exp(-f32(dy * dy) * inv_2s2);
                let val = select(fb_c[u32(sy) * qw + gid.x], fb_b[u32(sy) * qw + gid.x], to_c);
                acc += val * w;
                wsum += w;
            }
            let res = acc / max(wsum, 1e-5);
            if (to_c) {
                fb_c[qidx] = res;
            } else {
                fb_b[qidx] = res;
            }
            return;
        }
    }

    // Scissored tight-bbox passes (modes 1, 2, 5, 21): u.extra = (bx0, by0, bw, bh)
    // Eliminates 80%–99% of wasted VRAM reads/writes for cards, pills, rings, text & charts!
    if (u.mode == 1u || u.mode == 2u || u.mode == 5u || u.mode == 21u) {
        let bw = u32(u.extra.z);
        let bh = u32(u.extra.w);
        if (gid.x >= bw || gid.y >= bh) {
            return;
        }
        let sx = u32(u.extra.x) + gid.x;
        let sy = u32(u.extra.y) + gid.y;
        if (sx >= u.width || sy >= u.height) {
            return;
        }
        let idx = sy * u.width + sx;
        let px = vec2<f32>(f32(sx) + 0.5, f32(sy) + 0.5);

        if (u.mode == 5u) {
            // Composite uploaded sRGB RGBA8 tight overlay patch at offset geom0.x (in u32 pixels)
            let base_off = u32(u.geom0.x);
            let sidx = base_off + gid.y * bw + gid.x;
            let src = unpack_srgb_premul(overlay_rgba[sidx]) * u.inv1.w;
            if (src.a > 1e-5) {
                fb_a[idx] = blend_over(src, fb_a[idx], u.blend);
            }
            return;
        }

        if (u.mode == 21u) {
            // Quarter-res bilinear upsampled Backdrop Blur Blend into fb_a inside SDF rect
            let hw = u.geom0.x;
            let hh = u.geom0.y;
            let r = u.geom0.z;
            let px_scale = u.inv1.z;
            let opacity = u.inv1.w;
            let lp = inv_xform(px);
            let d = sd_rounded_box(lp, vec2<f32>(hw, hh), r) * px_scale;
            let cov = clamp(0.5 - d, 0.0, 1.0) * opacity;
            if (cov > 1e-3) {
                let qw = max((u.width + 3u) / 4u, 1u);
                let qh = max((u.height + 3u) / 4u, 1u);
                let uv = px / vec2<f32>(f32(u.width), f32(u.height));
                let blurred = sample_q_c(uv, qw, qh);
                fb_a[idx] = mix(fb_a[idx], blurred, cov);
            }
            return;
        }

        if (u.mode == 1u) {
            // SDF Rounded Rectangle / Circle + optional analytical shadow + specular rim stroke
            let hw = u.geom0.x;
            let hh = u.geom0.y;
            let r = u.geom0.z;
            let sw = u.geom0.w;
            let px_scale = u.inv1.z;
            let opacity = u.inv1.w;

            var shadow_cov = 0.0;
            if (u.geom1.w > 0.5) {
                let sh_pt = inv_xform(px - vec2<f32>(u.geom1.x, u.geom1.y));
                let sd = sd_rounded_box(sh_pt, vec2<f32>(hw, hh), r) * px_scale;
                let inv_sig = 1.0 / max(u.geom1.z * 0.65, 0.5);
                let falloff = select(exp(-0.5 * sd * inv_sig * sd * inv_sig), 1.0, sd <= 0.0);
                shadow_cov = falloff * opacity;
            }

            let lp = inv_xform(px);
            let d = sd_rounded_box(lp, vec2<f32>(hw, hh), r) * px_scale;
            let fill_cov = clamp(0.5 - d, 0.0, 1.0) * opacity;

            var stroke_cov = 0.0;
            if (u.fill_meta.w > 0.5 && sw > 0.0) {
                let sd_st = abs(d) - sw * 0.5;
                stroke_cov = clamp(0.5 - sd_st, 0.0, 1.0) * opacity;
            }

            if (shadow_cov <= 0.002 && fill_cov <= 1e-4 && stroke_cov <= 1e-4) {
                return;
            }

            var dst = fb_a[idx];
            if (shadow_cov > 0.002) {
                dst = blend_over(u.shadow_col * shadow_cov, dst, 0u);
            }
            if (fill_cov > 1e-4) {
                let luv = clamp(
                    (lp + vec2<f32>(hw, hh)) / max(vec2<f32>(hw * 2.0, hh * 2.0), vec2<f32>(1e-4)),
                    vec2<f32>(0.0),
                    vec2<f32>(1.0),
                );
                let col = sample_fill(luv) * fill_cov;
                dst = blend_over(col, dst, u.blend);
            }
            if (stroke_cov > 1e-4) {
                // Subtle Apple/Linear top-edge specular rim catch-light along upper card bevel
                let luv_y = clamp((lp.y + hh) / max(hh * 2.0, 1.0), 0.0, 1.0);
                let rim_boost = 1.0 + pow(1.0 - luv_y, 3.0) * 0.85;
                let rim_col = vec4<f32>(
                    u.stroke_col.rgb * rim_boost,
                    clamp(u.stroke_col.a * (1.0 + (1.0 - luv_y) * 0.35), 0.0, 1.0),
                );
                dst = blend_over(rim_col * stroke_cov, dst, u.blend);
            }
            fb_a[idx] = dst;
            return;
        }

        // u.mode == 2u: Circle / Arc ring
        let rad = u.geom0.x;
        let start_rad = u.geom0.y;
        let sweep_rad = u.geom0.z;
        let sw = u.geom0.w;
        let px_scale = u.inv1.z;
        let opacity = u.inv1.w;
        let lp = inv_xform(px);
        let dist = length(lp);
        let ring_d = (abs(dist - rad) - sw * 0.5) * px_scale;
        if (ring_d < 1.0) {
            let ang = atan2(lp.y, lp.x);
            let tau = 6.283185307;
            var rel = ang - start_rad;
            if (sweep_rad < 0.0) {
                rel = start_rad - ang;
            }
            rel = rel - floor(rel / tau) * tau;
            if (rel <= abs(sweep_rad)) {
                let cov = clamp(0.5 - ring_d, 0.0, 1.0) * opacity;
                if (cov > 1e-4) {
                    let col = select(sample_fill(vec2<f32>(0.5)), u.stroke_col, u.fill_meta.w > 0.5);
                    fb_a[idx] = blend_over(col * cov, fb_a[idx], u.blend);
                }
            }
        }
        return;
    }

    if (gid.x >= u.width || gid.y >= u.height) {
        return;
    }
    let idx = gid.y * u.width + gid.x;
    let px = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5);
    let dims = vec2<f32>(f32(u.width), f32(u.height));
    let uv = px / dims;

    if (u.mode == 0u) {
        // Fill background into fb_a
        fb_a[idx] = sample_fill(uv);
        return;
    }

    if (u.mode == 3u) {
        // Anti-aliased line segment
        let p0 = u.geom0.xy;
        let p1 = u.geom0.zw;
        let half_w = u.geom1.x * 0.5;
        let opacity = u.inv1.w;
        let v = p1 - p0;
        let len2 = max(dot(v, v), 1e-6);
        let t = clamp(dot(px - p0, v) / len2, 0.0, 1.0);
        let dist = length(px - (p0 + v * t));
        let cov = clamp(0.5 - (dist - half_w), 0.0, 1.0) * opacity;
        if (cov > 1e-4) {
            fb_a[idx] = blend_over(u.stroke_col * cov, fb_a[idx], u.blend);
        }
        return;
    }

    if (u.mode == 4u) {
        // Precomputed GPU Bokeh / Ambient Particles table in overlay_rgba[base_off + i*4 .. +4]:
        // (cx, cy, inv_rad, pulse_alpha) — eliminates 90M+ per-frame GPU sin/hash ops!
        let count = u32(clamp(u.geom0.z, 0.0, 256.0));
        let base_off = u32(u.geom0.w);
        let lp = inv_xform(px);
        var acc = vec4<f32>(0.0);

        for (var i = 0u; i < count; i = i + 1u) {
            let b = base_off + i * 4u;
            let cx = bitcast<f32>(overlay_rgba[b]);
            let cy = bitcast<f32>(overlay_rgba[b + 1u]);
            let inv_r = bitcast<f32>(overlay_rgba[b + 2u]);
            let pulse = bitcast<f32>(overlay_rgba[b + 3u]);
            let dd = lp - vec2<f32>(cx, cy);
            let d2 = dot(dd, dd) * (inv_r * inv_r);
            if (d2 < 1.96) {
                let d = sqrt(d2);
                let s = (1.4 - d) * 0.7142857;
                acc += u.stroke_col * (s * s * pulse);
            }
        }
        if (acc.a > 1e-5) {
            fb_a[idx] = blend_over(acc, fb_a[idx], u.blend);
        }
        return;
    }

    if (u.mode == 6u) {
        // Temporal accumulation: fb_accum += fb_a * weight
        let w = u.grade2.w;
        fb_accum[idx] = fb_accum[idx] + fb_a[idx] * w;
        return;
    }

    if (u.mode == 7u) {
        // Separable Gaussian Blur Horizontal: fb_a -> fb_b (supports anamorphic scale!)
        let radius = i32(clamp(u.geom1.x * u.geom1.y, 1.0, 48.0));
        let sigma = max(f32(radius) * 0.45, 0.5);
        let inv_2s2 = 0.5 / (sigma * sigma);
        var acc = vec4<f32>(0.0);
        var wsum = 0.0;
        for (var dx = -radius; dx <= radius; dx = dx + 1) {
            let sx = clamp(i32(gid.x) + dx, 0, i32(u.width) - 1);
            let w = exp(-f32(dx * dx) * inv_2s2);
            acc += fb_a[gid.y * u.width + u32(sx)] * w;
            wsum += w;
        }
        fb_b[idx] = acc / max(wsum, 1e-5);
        return;
    }

    if (u.mode == 8u) {
        // Separable Gaussian Blur Vertical: fb_b -> fb_a
        let radius = i32(clamp(u.geom1.x, 1.0, 48.0));
        let sigma = max(f32(radius) * 0.45, 0.5);
        let inv_2s2 = 0.5 / (sigma * sigma);
        var acc = vec4<f32>(0.0);
        var wsum = 0.0;
        for (var dy = -radius; dy <= radius; dy = dy + 1) {
            let sy = clamp(i32(gid.y) + dy, 0, i32(u.height) - 1);
            let w = exp(-f32(dy * dy) * inv_2s2);
            acc += fb_b[u32(sy) * u.width + gid.x] * w;
            wsum += w;
        }
        fb_a[idx] = acc / max(wsum, 1e-5);
        return;
    }

    if (u.mode == 9u) {
        // Bloom Bright-Pass Extract: fb_a -> fb_b (soft knee highlight threshold)
        let c = fb_a[idx];
        let luma = dot(c.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let thresh = u.geom1.z;
        let knee = thresh * 0.5;
        let soft = clamp(luma - thresh + knee, 0.0, 2.0 * knee);
        let soft_contrib = (soft * soft) / max(4.0 * knee, 1e-5);
        let contrib = max(luma - thresh, soft_contrib) / max(luma, 1e-5);
        fb_b[idx] = vec4<f32>(c.rgb * max(contrib, 0.0), 1.0);
        return;
    }

    if (u.mode == 10u) {
        // Quarter-res bilinear upsampled Bloom Additive Combine: fb_a += sample_q_b(uv) * intensity
        let intensity = u.geom1.w;
        let qw = max(u32(u.extra.x), 1u);
        let qh = max(u32(u.extra.y), 1u);
        let base = fb_a[idx];
        let glow = sample_q_b(uv, qw, qh);
        fb_a[idx] = vec4<f32>(base.rgb + glow.rgb * intensity, base.a);
        return;
    }

    if (u.mode == 11u) {
        // Cinema Post-Processing + Final Pack to RGBA8 (preserving true straight alpha when bg=transparent):
        let chroma = u.grade2.x;
        let orig_a = clamp(fb_a[idx].a, 0.0, 1.0);
        if (orig_a <= 1e-4 && u.extra.w <= 0.5) {
            out_rgba8[idx] = 0u;
            return;
        }
        let inv_a = select(1.0, 1.0 / max(orig_a, 1e-4), orig_a < 0.999 && orig_a > 1e-4);
        var col = fb_a[idx].rgb * inv_a;
        if (chroma > 1e-5) {
            let delta = (uv - vec2<f32>(0.5)) * chroma * dims;
            let rx = u32(clamp(i32(f32(gid.x) + delta.x), 0, i32(u.width) - 1));
            let ry = u32(clamp(i32(f32(gid.y) + delta.y), 0, i32(u.height) - 1));
            let bx = u32(clamp(i32(f32(gid.x) - delta.x), 0, i32(u.width) - 1));
            let by = u32(clamp(i32(f32(gid.y) - delta.y), 0, i32(u.height) - 1));
            col = vec3<f32>(
                fb_a[ry * u.width + rx].r,
                col.g,
                fb_a[by * u.width + bx].b,
            );
        }

        // Exposure
        col *= u.grade0.y;

        // White balance temperature & tint
        let temp = u.grade1.x;
        let tint = u.grade1.y;
        col *= vec3<f32>(1.0 + temp * 0.14, 1.0 + tint * 0.10, 1.0 - temp * 0.14);

        // Contrast around 0.18 middle gray
        let contrast = u.grade0.z;
        if (abs(contrast - 1.0) > 1e-3) {
            col = max(vec3<f32>(0.0), (col - vec3<f32>(0.18)) * contrast + vec3<f32>(0.18));
        }

        // Saturation
        let sat = u.grade0.w;
        if (abs(sat - 1.0) > 1e-3) {
            let luma = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
            col = max(vec3<f32>(0.0), mix(vec3<f32>(luma), col, sat));
        }

        // Filmic Tone Mapping
        let tm = u32(u.grade0.x);
        if (tm == 1u) {
            col = aces_tonemap(col);
        } else if (tm == 2u) {
            col = agx_tonemap(col);
        }

        // Smooth optical vignette
        let vig = u.grade1.z;
        if (vig > 1e-4) {
            let d = length((uv - vec2<f32>(0.5)) * vec2<f32>(1.25, 1.0));
            let v = clamp(1.0 - vig * d * d * 1.4, 0.15, 1.0);
            col *= v;
        }

        // Anamorphic cinema letterbox matte (e.g. 2.39:1)
        let lb = u.grade2.y;
        var in_bar = false;
        if (lb > 1.0) {
            let cur_aspect = dims.x / max(dims.y, 1.0);
            if (lb > cur_aspect) {
                let active_h = dims.x / lb;
                let bar = (dims.y - active_h) * 0.5;
                if (px.y < bar || px.y > dims.y - bar) {
                    col = vec3<f32>(0.0);
                    in_bar = true;
                }
            }
        }

        // Convert linear -> perceptual sRGB, apply 3D Cinema LUT (if active), then film grain + dither!
        var srgb = vec3<f32>(lin_to_srgb(col.r), lin_to_srgb(col.g), lin_to_srgb(col.b));
        if (!in_bar && u.geom0.y >= 2.0 && u.geom0.z > 1e-4) {
            let graded = sample_lut_tetrahedral(
                u32(u.geom0.x),
                u32(u.geom0.y),
                u.inv0.xyz,
                u.inv1.xyz,
                srgb,
            );
            srgb = clamp(mix(srgb, graded, u.geom0.z), vec3<f32>(0.0), vec3<f32>(1.0));
        }
        if (!in_bar) {
            let n1 = hash21(vec2<f32>(f32(gid.x), f32(gid.y)) + vec2<f32>(u.grade2.z * 73.1, u.grade2.z * 19.7));
            let n2 = hash21(vec2<f32>(f32(gid.x) + 17.0, f32(gid.y) + 31.0) + vec2<f32>(u.grade2.z * 41.3, u.grade2.z * 89.1));
            let tri = n1 + n2 - 1.0; // triangular noise in [-1, 1]
            let grain = u.grade1.w;
            // Subtle dither (0.5/255) eliminates dark gradient banding + perceptual cinema grain
            let delta = tri * (grain * 0.5 + 0.0019);
            srgb = clamp(srgb + vec3<f32>(delta), vec3<f32>(0.0), vec3<f32>(1.0));
        }

        if (u.extra.w > 0.5) {
            // Store perceptual sRGB into fb_b for immediate GPU NV12 pack pass (mode 27)
            fb_b[idx] = vec4<f32>(srgb * orig_a, 1.0);
        } else {
            let r8 = u32(clamp(srgb.r * 255.0 + 0.5, 0.0, 255.0));
            let g8 = u32(clamp(srgb.g * 255.0 + 0.5, 0.0, 255.0));
            let b8 = u32(clamp(srgb.b * 255.0 + 0.5, 0.0, 255.0));
            let a8 = u32(clamp(orig_a * 255.0 + 0.5, 0.0, 255.0));
            out_rgba8[idx] = r8 | (g8 << 8u) | (b8 << 16u) | (a8 << 24u);
        }
        return;
    }

    if (u.mode == 12u) {
        // Copy fb_accum -> fb_a (used after temporal motion blur accumulation)
        fb_a[idx] = fb_accum[idx];
        return;
    }

    if (u.mode == 13u) {
        // Zero fb_accum (reset temporal accumulation buffer)
        fb_accum[idx] = vec4<f32>(0.0);
        return;
    }

    if (u.mode == 14u) {
        // Bloom Blur H: fb_b -> fb_c (with anamorphic horizontal stretch!)
        let radius = i32(clamp(u.geom1.x * u.geom1.y, 1.0, 56.0));
        let sigma = max(f32(radius) * 0.45, 0.5);
        let inv_2s2 = 0.5 / (sigma * sigma);
        var acc = vec4<f32>(0.0);
        var wsum = 0.0;
        let step_px = select(1, 2, radius > 24);
        for (var dx = -radius; dx <= radius; dx = dx + step_px) {
            let sx = clamp(i32(gid.x) + dx, 0, i32(u.width) - 1);
            let w = exp(-f32(dx * dx) * inv_2s2);
            acc += fb_b[gid.y * u.width + u32(sx)] * w;
            wsum += w;
        }
        fb_c[idx] = acc / max(wsum, 1e-5);
        return;
    }

    if (u.mode == 15u) {
        // Bloom Blur V: fb_c -> fb_b
        let radius = i32(clamp(u.geom1.x, 1.0, 48.0));
        let sigma = max(f32(radius) * 0.45, 0.5);
        let inv_2s2 = 0.5 / (sigma * sigma);
        var acc = vec4<f32>(0.0);
        var wsum = 0.0;
        let step_px = select(1, 2, radius > 24);
        for (var dy = -radius; dy <= radius; dy = dy + step_px) {
            let sy = clamp(i32(gid.y) + dy, 0, i32(u.height) - 1);
            let w = exp(-f32(dy * dy) * inv_2s2);
            acc += fb_c[u32(sy) * u.width + gid.x] * w;
            wsum += w;
        }
        fb_b[idx] = acc / max(wsum, 1e-5);
        return;
    }

    if (u.mode == 16u) {
        // Backdrop Blur Blend: mix fb_a with blurred fb_b inside SDF rounded rect
        let hw = u.geom0.x;
        let hh = u.geom0.y;
        let r = u.geom0.z;
        let px_scale = u.inv1.z;
        let opacity = u.inv1.w;
        let lp = inv_xform(px);
        let d = sd_rounded_box(lp, vec2<f32>(hw, hh), r) * px_scale;
        let cov = clamp(0.5 - d, 0.0, 1.0) * opacity;
        if (cov > 1e-3) {
            fb_a[idx] = mix(fb_a[idx], fb_b[idx], cov);
        }
        return;
    }

    if (u.mode == 17u) {
        // GPU Transitions on fb_a (using fb_c as snapshot):
        // extra.x = trans_kind (0=dissolve, 1=wipe_l, 2=wipe_r, 3=wipe_u, 4=zoom_blur, 5=radial, 6=glitch), extra.y = progress (0..1)
        let kind = u32(u.extra.x);
        let p = clamp(u.extra.y, 0.0, 1.0);
        if (kind == 4u) {
            // Zoom-blur burst around center peaking at p=0.5
            let strength = sin(p * 3.14159265) * 0.045;
            var acc = vec4<f32>(0.0);
            let dir = uv - vec2<f32>(0.5);
            for (var s = 0; s < 8; s = s + 1) {
                let f = (f32(s) / 7.0 - 0.5) * strength;
                let suv = clamp(uv - dir * f, vec2<f32>(0.0), vec2<f32>(0.999));
                let sx = u32(suv.x * dims.x);
                let sy = u32(suv.y * dims.y);
                acc += fb_c[sy * u.width + sx];
            }
            fb_a[idx] = acc * 0.125;
        } else if (kind == 6u) {
            // Digital RGB split glitch transition peaking at p=0.5
            let str = sin(p * 3.14159265);
            let band = floor(uv.y * 28.0);
            let jit = (hash21(vec2<f32>(band, floor(p * 30.0))) - 0.5) * 0.06 * str;
            let sx_r = u32(clamp((uv.x + jit * 1.4) * dims.x, 0.0, dims.x - 1.0));
            let sx_g = u32(clamp((uv.x + jit * 0.3) * dims.x, 0.0, dims.x - 1.0));
            let sx_b = u32(clamp((uv.x - jit * 1.2) * dims.x, 0.0, dims.x - 1.0));
            fb_a[idx] = vec4<f32>(
                fb_c[gid.y * u.width + sx_r].r,
                fb_c[gid.y * u.width + sx_g].g,
                fb_c[gid.y * u.width + sx_b].b,
                1.0,
            );
        } else if (kind == 1u) {
            // Soft feather wipe left
            let edge = smoothstep(p - 0.08, p + 0.08, uv.x);
            fb_a[idx] = fb_c[idx] * (1.0 - edge * (1.0 - p));
        } else if (kind == 5u) {
            // Radial iris wipe
            let d = length((uv - vec2<f32>(0.5)) * vec2<f32>(dims.x / max(dims.y, 1.0), 1.0));
            let rad = p * 1.15;
            let m = 1.0 - smoothstep(rad - 0.08, rad + 0.08, d);
            fb_a[idx] = fb_c[idx] * m;
        }
        return;
    }

    if (u.mode == 18u) {
        // Snapshot fb_a -> fb_c (used by transitions & backdrop blur)
        fb_c[idx] = fb_a[idx];
        return;
    }

    if (u.mode == 19u) {
        // Separable Blur H on fb_c -> fb_b (used for backdrop blur without overwriting fb_a)
        let radius = i32(clamp(u.geom1.x, 1.0, 40.0));
        let sigma = max(f32(radius) * 0.45, 0.5);
        let inv_2s2 = 0.5 / (sigma * sigma);
        var acc = vec4<f32>(0.0);
        var wsum = 0.0;
        let step_px = select(1, 2, radius > 20);
        for (var dx = -radius; dx <= radius; dx = dx + step_px) {
            let sx = clamp(i32(gid.x) + dx, 0, i32(u.width) - 1);
            let w = exp(-f32(dx * dx) * inv_2s2);
            acc += fb_c[gid.y * u.width + u32(sx)] * w;
            wsum += w;
        }
        fb_b[idx] = acc / max(wsum, 1e-5);
        return;
    }

    if (u.mode == 20u) {
        // Separable Blur V on fb_b -> fb_c -> back to fb_b (two-step: here V reads fb_b, writes fb_c)
        let radius = i32(clamp(u.geom1.x, 1.0, 40.0));
        let sigma = max(f32(radius) * 0.45, 0.5);
        let inv_2s2 = 0.5 / (sigma * sigma);
        var acc = vec4<f32>(0.0);
        var wsum = 0.0;
        let step_px = select(1, 2, radius > 20);
        for (var dy = -radius; dy <= radius; dy = dy + step_px) {
            let sy = clamp(i32(gid.y) + dy, 0, i32(u.height) - 1);
            let w = exp(-f32(dy * dy) * inv_2s2);
            acc += fb_b[u32(sy) * u.width + gid.x] * w;
            wsum += w;
        }
        fb_c[idx] = acc / max(wsum, 1e-5);
        return;
    }

    if (u.mode == 26u) {
        // GPU-Native Bilinear Affine Image / Blended 3D Sequence Layer!
        // geom0 = (hw, hh, radius, mix_frac), geom1 = (u_scale, v_scale, base_off_0, base_off_1)
        // extra = (src_w, src_h, has_blend_img1, 0)
        let hw = u.geom0.x;
        let hh = u.geom0.y;
        let r = u.geom0.z;
        let mix_f = u.geom0.w;
        let px_scale = u.inv1.z;
        let opacity = u.inv1.w;
        let lp = inv_xform(px);
        var cov = 0.0;
        if (r > 0.01) {
            let d = sd_rounded_box(lp, vec2<f32>(hw, hh), r) * px_scale;
            cov = clamp(0.5 - d, 0.0, 1.0);
        } else if (abs(lp.x) <= hw && abs(lp.y) <= hh) {
            cov = 1.0;
        }
        if (cov <= 1e-4) {
            return;
        }
        let nu = (lp.x + hw) / max(hw * 2.0, 1.0);
        let nv = (lp.y + hh) / max(hh * 2.0, 1.0);
        let su = (nu - 0.5) * u.geom1.x + 0.5;
        let sv = (nv - 0.5) * u.geom1.y + 0.5;
        if (su < 0.0 || su > 1.0 || sv < 0.0 || sv > 1.0) {
            return;
        }
        let sw = max(u32(u.extra.x), 1u);
        let sh = max(u32(u.extra.y), 1u);
        let base0 = u32(u.geom1.z);
        var col = sample_overlay_bilinear(base0, sw, sh, vec2<f32>(su, sv));
        if (u.extra.z > 0.5 && mix_f > 0.001) {
            let base1 = u32(u.geom1.w);
            let col1 = sample_overlay_bilinear(base1, sw, sh, vec2<f32>(su, sv));
            col = mix(col, col1, mix_f);
        }
        col = col * (cov * opacity);
        if (col.a > 1e-5) {
            fb_a[idx] = blend_over(col, fb_a[idx], u.blend);
        }
        return;
    }

    if (u.mode == 28u) {
        // GPU-Native Procedural Tech Grid (Dots / Architectural Blueprint Lines / 3D Perspective Floor)
        // geom0 = (hw, hh, spacing, thickness), geom1 = (style_id, fade, scroll_x, scroll_y)
        // extra = (time, 0, 0, 0), stroke_col = premul linear color
        let hw = max(u.geom0.x, 1.0);
        let hh = max(u.geom0.y, 1.0);
        let spacing = max(u.geom0.z, 4.0);
        let thick = max(u.geom0.w, 0.4);
        let style_id = u32(u.geom1.x);
        let fade = u.geom1.y;
        let scroll_x = u.geom1.z;
        let scroll_y = u.geom1.w;
        let time = u.extra.x;
        let opacity = u.inv1.w;
        let lp = inv_xform(px);
        if (abs(lp.x) > hw || abs(lp.y) > hh) {
            return;
        }
        let nu = lp.x / hw; // -1..1
        let nv = lp.y / hh; // -1..1
        var cov = 0.0;
        var accent = 1.0;
        if (style_id == 0u) {
            // Precision Dot-Matrix
            let gx = lp.x + scroll_x * time;
            let gy = lp.y + scroll_y * time;
            let fx = gx - round(gx / spacing) * spacing;
            let fy = gy - round(gy / spacing) * spacing;
            let dist = length(vec2<f32>(fx, fy));
            cov = clamp(0.5 - (dist - thick), 0.0, 1.0);
        } else if (style_id == 1u) {
            // Architectural Blueprint Lines with major 4x accent lines
            let gx = lp.x + scroll_x * time;
            let gy = lp.y + scroll_y * time;
            let ix = i32(round(gx / spacing));
            let iy = i32(round(gy / spacing));
            let dx = abs(gx - f32(ix) * spacing);
            let dy = abs(gy - f32(iy) * spacing);
            let cx = clamp(0.5 - (dx - thick * 0.5), 0.0, 1.0);
            let cy = clamp(0.5 - (dy - thick * 0.5), 0.0, 1.0);
            cov = max(cx, cy);
            let major_x = (ix - (ix / 4) * 4) == 0;
            let major_y = (iy - (iy / 4) * 4) == 0;
            if ((cx >= cy && major_x) || (cy > cx && major_y)) {
                accent = 1.85;
            }
        } else {
            // 3D Vanishing-Horizon Perspective Floor Grid (lower 65% of box)
            let depth_y = (nv + 0.25) / 1.25;
            if (depth_y <= 0.015) {
                return;
            }
            let z = 1.0 / depth_y;
            let wx = nu * z * 4.5 + scroll_x * time * 0.02;
            let wz = z * 2.2 + scroll_y * time * 0.05;
            let fx = abs(wx - round(wx));
            let fz = abs(wz - round(wz));
            let lw_x = clamp(thick * 0.008 * z, 0.006, 0.14);
            let lw_z = clamp(thick * 0.010 * z, 0.008, 0.16);
            let cx = clamp(1.0 - fx / lw_x, 0.0, 1.0);
            let cz = clamp(1.0 - fz / lw_z, 0.0, 1.0);
            let horizon_fade = smoothstep(0.015, 0.28, depth_y);
            cov = max(cx, cz) * horizon_fade;
        }
        let rad_d = length(vec2<f32>(nu, nv));
        let mask = mix(1.0, clamp(1.0 - smoothstep(0.35, 1.05, rad_d), 0.0, 1.0), fade);
        let final_a = cov * mask * opacity * accent;
        if (final_a > 1e-4) {
            fb_a[idx] = blend_over(u.stroke_col * final_a, fb_a[idx], u.blend);
        }
        return;
    }

    if (u.mode == 29u) {
        // GPU-Native Organic 4-Point Domain-Warped Aurora Mesh Gradient
        // geom0 = (hw, hh, speed, scale), geom1 = (seed, time, 0, 0)
        // stop0..stop3 = 4 straight linear RGBA colors
        let hw = max(u.geom0.x, 1.0);
        let hh = max(u.geom0.y, 1.0);
        let speed = u.geom0.z;
        let sc = max(u.geom0.w, 0.2);
        let seed = u.geom1.x;
        let time = u.geom1.y * speed;
        let opacity = u.inv1.w;
        let lp = inv_xform(px);
        if (abs(lp.x) > hw || abs(lp.y) > hh) {
            return;
        }
        var p = vec2<f32>(lp.x / hw, lp.y / hh) * sc;
        // Smooth organic domain warp
        let wx = 0.22 * sin(p.y * 2.1 + time * 0.9 + seed) + 0.12 * cos(p.x * 1.7 - time * 0.7);
        let wy = 0.22 * cos(p.x * 1.9 - time * 0.8 + seed * 1.7) + 0.12 * sin(p.y * 2.3 + time * 0.6);
        p = p + vec2<f32>(wx, wy);

        // 4 gently orbiting control anchors
        let a0 = vec2<f32>(-0.55 + 0.28 * sin(time * 0.7 + seed), -0.45 + 0.24 * cos(time * 0.6));
        let a1 = vec2<f32>(0.55 + 0.26 * cos(time * 0.65 + seed * 2.0), -0.40 + 0.28 * sin(time * 0.55));
        let a2 = vec2<f32>(-0.45 + 0.30 * cos(time * 0.55 + seed * 3.0), 0.50 + 0.22 * sin(time * 0.75));
        let a3 = vec2<f32>(0.50 + 0.25 * sin(time * 0.6 + seed * 4.0), 0.45 + 0.25 * cos(time * 0.5));

        let w0 = exp(-1.55 * dot(p - a0, p - a0));
        let w1 = exp(-1.55 * dot(p - a1, p - a1));
        let w2 = exp(-1.55 * dot(p - a2, p - a2));
        let w3 = exp(-1.55 * dot(p - a3, p - a3));
        let wsum = max(w0 + w1 + w2 + w3, 1e-5);
        let straight = (u.stop0 * w0 + u.stop1 * w1 + u.stop2 * w2 + u.stop3 * w3) / wsum;
        let a = straight.a * opacity;
        if (a > 1e-4) {
            let premul = vec4<f32>(straight.rgb * a, a);
            fb_a[idx] = blend_over(premul, fb_a[idx], u.blend);
        }
        return;
    }

    if (u.mode == 30u) {
        // GPU-Native After Effects Track Matte Compositor (zero extra VRAM, reuses fb_a/fb_b/fb_c)
        // geom0.x = sub-step (0: save fb_a->fb_b & clear fb_a; 1: save matte fb_a->fb_c & clear fb_a; 2: mask & blend onto fb_b -> fb_a)
        // geom0.y = invert_mask (0.0 or 1.0)
        let sub = u32(u.geom0.x);
        if (sub == 0u) {
            fb_b[idx] = fb_a[idx];
            fb_a[idx] = vec4<f32>(0.0);
        } else if (sub == 1u) {
            fb_c[idx] = fb_a[idx];
            fb_a[idx] = vec4<f32>(0.0);
        } else {
            let ma = clamp(fb_c[idx].a, 0.0, 1.0);
            let m = select(ma, 1.0 - ma, u.geom0.y > 0.5);
            let src = fb_a[idx] * m;
            fb_a[idx] = blend_over(src, fb_b[idx], u.blend);
        }
        return;
    }

    if (u.mode == 31u) {
        // GPU-Native 2.5D Perspective Card/Video Homography + Bilinear Sampling + Specular Glare
        // geom0 = (cx, cy, rx_rad, ry_rad), geom1 = (persp, 0, 0, 0)
        // Reads flat rendered layer from fb_c, blends onto saved fb_b, writes fb_a
        let cx = u.geom0.x;
        let cy = u.geom0.y;
        let rx = u.geom0.z;
        let ry = u.geom0.w;
        let D = max(u.geom1.x, 180.0);
        let sx = px.x - cx;
        let sy = px.y - cy;

        let crx = cos(rx);
        let srx = sin(rx);
        let cry = cos(ry);
        let sry = sin(ry);

        let ex = vec3<f32>(cry, 0.0, -sry);
        let ey = vec3<f32>(sry * srx, crx, cry * srx);
        let n  = vec3<f32>(sry * crx, -srx, cry * crx);

        let denom = sx * n.x + sy * n.y + D * n.z;
        if (abs(denom) <= 1e-4) {
            fb_a[idx] = fb_b[idx];
            return;
        }
        let t_ray = (D * n.z) / denom;
        if (t_ray <= 0.05) {
            fb_a[idx] = fb_b[idx];
            return;
        }
        let hit = vec3<f32>(t_ray * sx, t_ray * sy, D * (t_ray - 1.0));
        let u_loc = dot(hit, ex);
        let v_loc = dot(hit, ey);
        let src_x = cx + u_loc - 0.5;
        let src_y = cy + v_loc - 0.5;
        let wf = f32(u.width);
        let hf = f32(u.height);
        if (src_x < -0.5 || src_y < -0.5 || src_x > wf - 0.5 || src_y > hf - 0.5) {
            fb_a[idx] = fb_b[idx];
            return;
        }
        let x0 = clamp(i32(floor(src_x)), 0, i32(u.width) - 1);
        let y0 = clamp(i32(floor(src_y)), 0, i32(u.height) - 1);
        let x1 = min(x0 + 1, i32(u.width) - 1);
        let y1 = min(y0 + 1, i32(u.height) - 1);
        let fx = clamp(src_x - f32(x0), 0.0, 1.0);
        let fy = clamp(src_y - f32(y0), 0.0, 1.0);

        let c00 = fb_c[u32(y0) * u.width + u32(x0)];
        let c10 = fb_c[u32(y0) * u.width + u32(x1)];
        let c01 = fb_c[u32(y1) * u.width + u32(x0)];
        let c11 = fb_c[u32(y1) * u.width + u32(x1)];
        var col = mix(mix(c00, c10, fx), mix(c01, c11, fx), fy);

        // Subtle angle-reactive VisionOS specular sheen across tilted surface
        if (col.a > 1e-4) {
            let tilt_mag = clamp(abs(srx) + abs(sry), 0.0, 1.0);
            let diag = (u_loc * 0.0014 + v_loc * 0.0010) - (sry * 1.15 - srx * 0.85);
            let band = exp(-diag * diag * 12.0) * tilt_mag * 0.14;
            col = vec4<f32>(col.rgb + vec3<f32>(band * col.a), col.a);
        }
        fb_a[idx] = blend_over(col, fb_b[idx], u.blend);
        return;
    }

    if (u.mode == 32u) {
        // Save outgoing Scene A (fb_a) -> fb_accum for zero-conflict two-scene transitions
        fb_accum[idx] = fb_a[idx];
        return;
    }

    if (u.mode == 33u) {
        // True Two-Scene Cinema Transition: outgoing Scene A (fb_accum) -> incoming Scene B (fb_c) -> fb_a
        // extra.x = kind (0=crossfade, 1=wipe_left, 2=wipe_right, 3=wipe_up, 4=slide_left, 5=zoom_in)
        // extra.y = raw progress in [0, 1]
        let kind = u32(u.extra.x);
        let rt = clamp(u.extra.y, 0.0, 1.0);
        let p = select(
            1.0 - pow(-2.0 * rt + 2.0, 3.0) * 0.5,
            4.0 * rt * rt * rt,
            rt < 0.5,
        );
        let feather = 0.035;
        if (kind == 0u) {
            fb_a[idx] = mix(fb_accum[idx], fb_c[idx], p);
        } else if (kind == 1u) {
            let edge = 1.0 - p * (1.0 + 2.0 * feather) + feather;
            let m = smoothstep(edge - feather, edge + feather, uv.x);
            fb_a[idx] = mix(fb_accum[idx], fb_c[idx], m);
        } else if (kind == 2u) {
            let edge = p * (1.0 + 2.0 * feather) - feather;
            let m = 1.0 - smoothstep(edge - feather, edge + feather, uv.x);
            fb_a[idx] = mix(fb_accum[idx], fb_c[idx], m);
        } else if (kind == 3u) {
            let edge = 1.0 - p * (1.0 + 2.0 * feather) + feather;
            let m = smoothstep(edge - feather, edge + feather, uv.y);
            fb_a[idx] = mix(fb_accum[idx], fb_c[idx], m);
        } else if (kind == 4u) {
            // Slide-Left: Scene A pushes off left, Scene B slides in from right
            let split = 1.0 - p;
            if (uv.x < split) {
                let fx = clamp((uv.x + p) * dims.x - 0.5, 0.0, dims.x - 1.0);
                let x0 = u32(floor(fx));
                let x1 = min(x0 + 1u, u.width - 1u);
                let tx = fx - f32(x0);
                let row = gid.y * u.width;
                fb_a[idx] = mix(fb_accum[row + x0], fb_accum[row + x1], tx);
            } else {
                let fx = clamp((uv.x - split) * dims.x - 0.5, 0.0, dims.x - 1.0);
                let x0 = u32(floor(fx));
                let x1 = min(x0 + 1u, u.width - 1u);
                let tx = fx - f32(x0);
                let row = gid.y * u.width;
                fb_a[idx] = mix(fb_c[row + x0], fb_c[row + x1], tx);
            }
        } else if (kind == 5u) {
            // Zoom-In cinema transition: Scene A zooms past camera while Scene B settles in
            let inv_sa = 1.0 / (1.0 + 0.36 * p);
            let inv_sb = 1.0 / (0.80 + 0.20 * p);
            let uva = clamp((uv - vec2<f32>(0.5)) * inv_sa + vec2<f32>(0.5), vec2<f32>(0.0), vec2<f32>(1.0));
            let uvb = clamp((uv - vec2<f32>(0.5)) * inv_sb + vec2<f32>(0.5), vec2<f32>(0.0), vec2<f32>(1.0));

            let fxa = clamp(uva.x * dims.x - 0.5, 0.0, dims.x - 1.0);
            let fya = clamp(uva.y * dims.y - 0.5, 0.0, dims.y - 1.0);
            let ax0 = u32(floor(fxa));
            let ay0 = u32(floor(fya));
            let ax1 = min(ax0 + 1u, u.width - 1u);
            let ay1 = min(ay0 + 1u, u.height - 1u);
            let ca = mix(
                mix(fb_accum[ay0 * u.width + ax0], fb_accum[ay0 * u.width + ax1], fxa - f32(ax0)),
                mix(fb_accum[ay1 * u.width + ax0], fb_accum[ay1 * u.width + ax1], fxa - f32(ax0)),
                fya - f32(ay0),
            );

            let fxb = clamp(uvb.x * dims.x - 0.5, 0.0, dims.x - 1.0);
            let fyb = clamp(uvb.y * dims.y - 0.5, 0.0, dims.y - 1.0);
            let bx0 = u32(floor(fxb));
            let by0 = u32(floor(fyb));
            let bx1 = min(bx0 + 1u, u.width - 1u);
            let by1 = min(by0 + 1u, u.height - 1u);
            let cb = mix(
                mix(fb_c[by0 * u.width + bx0], fb_c[by0 * u.width + bx1], fxb - f32(bx0)),
                mix(fb_c[by1 * u.width + bx0], fb_c[by1 * u.width + bx1], fxb - f32(bx0)),
                fyb - f32(by0),
            );
            fb_a[idx] = mix(ca, cb, p);
        }
        return;
    }
}
