use crate::framebuffer::{FrameBuffer, blur_framebuffer};
use kyne_core::{
    GradeConfig, LinearRgba, ToneMap, Transition, TransitionKind, linear_to_srgb, load_cached_lut,
    srgb_to_linear,
};

/// Apply cinema post-processing (bloom, chromatic aberration, color grade, ACES/AgX,
/// vignette, perceptual grain, letterbox) on CPU so `kyne-lite` matches `kyne` GPU quality.
pub fn apply_cpu_post_grade(fb: &mut FrameBuffer, g: &GradeConfig, frame_index: u32) {
    let w = fb.width as usize;
    let h = fb.height as usize;
    if w == 0 || h == 0 {
        return;
    }

    // 1. Quarter-Resolution Anamorphic HDR Bloom (64x fewer ALU ops & 16x less RAM, matches GPU!)
    if g.bloom_intensity > 1e-4 {
        let qw = fb.width.div_ceil(4).max(1);
        let qh = fb.height.div_ceil(4).max(1);
        let mut bloom = FrameBuffer::new(qw, qh);
        let thresh = g.bloom_threshold;
        let knee = (thresh * 0.5).max(1e-4);
        for qy in 0..qh as usize {
            let by = qy * 4;
            for qx in 0..qw as usize {
                let bx = qx * 4;
                let mut sr = 0.0f32;
                let mut sg = 0.0f32;
                let mut sb = 0.0f32;
                let mut cnt = 0.0f32;
                for dy in 0..4usize {
                    let sy = by + dy;
                    if sy >= h {
                        break;
                    }
                    let row = &fb.pixels[sy * w..sy * w + w];
                    for dx in 0..4usize {
                        let sx = bx + dx;
                        if sx >= w {
                            break;
                        }
                        let src = row[sx];
                        let luma = src.luma();
                        let soft = (luma - thresh + knee).clamp(0.0, 2.0 * knee);
                        let soft_c = (soft * soft) / (4.0 * knee);
                        let contrib = (luma - thresh).max(soft_c) / luma.max(1e-5);
                        if contrib > 0.0 {
                            sr += src.r * contrib;
                            sg += src.g * contrib;
                            sb += src.b * contrib;
                        }
                        cnt += 1.0;
                    }
                }
                if cnt > 0.0 {
                    let inv = 1.0 / cnt;
                    bloom.pixels[qy * qw as usize + qx] =
                        LinearRgba::new(sr * inv, sg * inv, sb * inv, 1.0);
                }
            }
        }
        blur_framebuffer(&mut bloom, (6.0 * g.bloom_anamorphic.clamp(0.5, 2.0)).max(1.5));
        let intensity = g.bloom_intensity;
        let inv_w = 1.0 / w.max(1) as f32;
        let inv_h = 1.0 / h.max(1) as f32;
        for y in 0..h {
            let v = (y as f32 + 0.5) * inv_h;
            let row = &mut fb.pixels[y * w..(y + 1) * w];
            for (x, dst) in row.iter_mut().enumerate() {
                let u = (x as f32 + 0.5) * inv_w;
                let glow = bloom.sample_bilinear(u, v);
                dst.r += glow.r * intensity;
                dst.g += glow.g * intensity;
                dst.b += glow.b * intensity;
            }
        }
    }

    // 2. Chromatic Aberration (subtle radial R/B shift)
    if g.chromatic_aberration > 1e-5 {
        let snap = fb.pixels.clone();
        let fw = w as f32;
        let fh = h as f32;
        for y in 0..h {
            let v = (y as f32 + 0.5) / fh;
            for x in 0..w {
                let u = (x as f32 + 0.5) / fw;
                let dx = (u - 0.5) * g.chromatic_aberration * fw;
                let dy = (v - 0.5) * g.chromatic_aberration * fh;
                let rx = ((x as f32 + dx).round() as i32).clamp(0, w as i32 - 1) as usize;
                let ry = ((y as f32 + dy).round() as i32).clamp(0, h as i32 - 1) as usize;
                let bx = ((x as f32 - dx).round() as i32).clamp(0, w as i32 - 1) as usize;
                let by = ((y as f32 - dy).round() as i32).clamp(0, h as i32 - 1) as usize;
                let idx = y * w + x;
                fb.pixels[idx].r = snap[ry * w + rx].r;
                fb.pixels[idx].b = snap[by * w + bx].b;
            }
        }
    }

    let active_lut = if g.lut_strength > 1e-4 {
        g.lut.as_deref().and_then(load_cached_lut)
    } else {
        None
    };

    let need_grade = g.tone_map != ToneMap::None
        || (g.exposure - 1.0).abs() > 1e-4
        || (g.contrast - 1.0).abs() > 1e-4
        || (g.saturation - 1.0).abs() > 1e-4
        || g.temperature.abs() > 1e-4
        || g.tint.abs() > 1e-4
        || g.vignette > 1e-4
        || g.grain > 1e-4
        || g.letterbox > 1.0
        || active_lut.is_some();

    if !need_grade {
        return;
    }

    let fw = w as f32;
    let fh = h as f32;
    let cur_aspect = fw / fh.max(1.0);
    let lb_bar = if g.letterbox > cur_aspect {
        (fh - fw / g.letterbox) * 0.5
    } else {
        0.0
    };

    for y in 0..h {
        let py = y as f32 + 0.5;
        let in_bar = lb_bar > 0.0 && (py < lb_bar || py > fh - lb_bar);
        let v = py / fh;
        let row = &mut fb.pixels[y * w..(y + 1) * w];
        for (x, px) in row.iter_mut().enumerate() {
            if in_bar {
                *px = LinearRgba::new(0.0, 0.0, 0.0, 1.0);
                continue;
            }
            let orig_a = px.a.clamp(0.0, 1.0);
            if orig_a <= 1e-4 {
                *px = LinearRgba::TRANSPARENT;
                continue;
            }
            let inv_a = if orig_a < 0.999 { 1.0 / orig_a } else { 1.0 };
            let mut r = px.r * inv_a * g.exposure * (1.0 + g.temperature * 0.14);
            let mut g_ch = px.g * inv_a * g.exposure * (1.0 + g.tint * 0.10);
            let mut b = px.b * inv_a * g.exposure * (1.0 - g.temperature * 0.14);

            if (g.contrast - 1.0).abs() > 1e-3 {
                r = ((r - 0.18) * g.contrast + 0.18).max(0.0);
                g_ch = ((g_ch - 0.18) * g.contrast + 0.18).max(0.0);
                b = ((b - 0.18) * g.contrast + 0.18).max(0.0);
            }
            if (g.saturation - 1.0).abs() > 1e-3 {
                let luma = 0.2126 * r + 0.7152 * g_ch + 0.0722 * b;
                r = (luma + (r - luma) * g.saturation).max(0.0);
                g_ch = (luma + (g_ch - luma) * g.saturation).max(0.0);
                b = (luma + (b - luma) * g.saturation).max(0.0);
            }

            match g.tone_map {
                ToneMap::None => {}
                ToneMap::Aces => {
                    r = aces_ch(r);
                    g_ch = aces_ch(g_ch);
                    b = aces_ch(b);
                }
                ToneMap::Agx => {
                    let out = agx_rgb(r, g_ch, b);
                    r = out[0];
                    g_ch = out[1];
                    b = out[2];
                }
            }

            if g.vignette > 1e-4 {
                let u = (x as f32 + 0.5) / fw;
                let dx = (u - 0.5) * 1.25;
                let dy = v - 0.5;
                let d2 = dx * dx + dy * dy;
                let vig = (1.0 - g.vignette * d2 * 1.4).clamp(0.15, 1.0);
                r *= vig;
                g_ch *= vig;
                b *= vig;
            }

            // 3D Cinema LUT (Adobe .cube or preset) + perceptual sRGB film grain (matches GPU!)
            if active_lut.is_some() || g.grain > 1e-4 {
                let mut sr = linear_to_srgb(r);
                let mut sg = linear_to_srgb(g_ch);
                let mut sb = linear_to_srgb(b);
                if let Some(ref lut) = active_lut {
                    let s = g.lut_strength.clamp(0.0, 1.0);
                    let graded = lut.sample_tetrahedral(sr, sg, sb);
                    sr = (sr + (graded[0] - sr) * s).clamp(0.0, 1.0);
                    sg = (sg + (graded[1] - sg) * s).clamp(0.0, 1.0);
                    sb = (sb + (graded[2] - sb) * s).clamp(0.0, 1.0);
                }
                if g.grain > 1e-4 {
                    let n = (hash_noise(x as u32, y as u32, frame_index) - 0.5) * g.grain;
                    sr = (sr + n).clamp(0.0, 1.0);
                    sg = (sg + n).clamp(0.0, 1.0);
                    sb = (sb + n).clamp(0.0, 1.0);
                }
                r = srgb_to_linear(sr);
                g_ch = srgb_to_linear(sg);
                b = srgb_to_linear(sb);
            }

            *px = LinearRgba::new(r * orig_a, g_ch * orig_a, b * orig_a, orig_a);
        }
    }
}

/// Blend two rendered scene framebuffers (outgoing `fb_a` -> incoming `fb_b`)
/// using cinema smooth-cubic multi-scene transitions (matching GPU mode 33).
pub fn blend_two_scene_transition(
    fb_a: &FrameBuffer,
    fb_b: &FrameBuffer,
    kind: TransitionKind,
    raw_progress: f32,
) -> FrameBuffer {
    let w = fb_a.width.min(fb_b.width) as usize;
    let h = fb_a.height.min(fb_b.height) as usize;
    let mut out = FrameBuffer::new(w as u32, h as u32);
    if w == 0 || h == 0 {
        return out;
    }
    let t = raw_progress.clamp(0.0, 1.0);
    // Smooth in-out cubic easing
    let p = if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    };
    let fw = w as f32;
    let fh = h as f32;
    let feather = 0.035f32;

    match kind {
        TransitionKind::Dissolve => {
            for i in 0..w * h {
                out.pixels[i] = fb_a.pixels[i].lerp(fb_b.pixels[i], p);
            }
        }
        TransitionKind::WipeLeft => {
            let edge = 1.0 - p * (1.0 + 2.0 * feather) + feather;
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / fw;
                    let m = smoothstep(edge - feather, edge + feather, u);
                    out.pixels[row + x] = fb_a.pixels[row + x].lerp(fb_b.pixels[row + x], m);
                }
            }
        }
        TransitionKind::WipeRight => {
            let edge = p * (1.0 + 2.0 * feather) - feather;
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / fw;
                    let m = 1.0 - smoothstep(edge - feather, edge + feather, u);
                    out.pixels[row + x] = fb_a.pixels[row + x].lerp(fb_b.pixels[row + x], m);
                }
            }
        }
        TransitionKind::WipeUp => {
            let edge = 1.0 - p * (1.0 + 2.0 * feather) + feather;
            for y in 0..h {
                let v = (y as f32 + 0.5) / fh;
                let m = smoothstep(edge - feather, edge + feather, v);
                let row = y * w;
                for x in 0..w {
                    out.pixels[row + x] = fb_a.pixels[row + x].lerp(fb_b.pixels[row + x], m);
                }
            }
        }
        TransitionKind::SlideLeft => {
            let split = 1.0 - p;
            for y in 0..h {
                let v = (y as f32 + 0.5) / fh;
                let row = y * w;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / fw;
                    out.pixels[row + x] = if u < split {
                        fb_a.sample_bilinear((u + p).clamp(0.0, 1.0), v)
                    } else {
                        fb_b.sample_bilinear((u - split).clamp(0.0, 1.0), v)
                    };
                }
            }
        }
        TransitionKind::ZoomIn => {
            let inv_sa = 1.0 / (1.0 + 0.36 * p);
            let inv_sb = 1.0 / (0.80 + 0.20 * p);
            for y in 0..h {
                let v = (y as f32 + 0.5) / fh;
                let va = ((v - 0.5) * inv_sa + 0.5).clamp(0.0, 1.0);
                let vb = ((v - 0.5) * inv_sb + 0.5).clamp(0.0, 1.0);
                let row = y * w;
                for x in 0..w {
                    let u = (x as f32 + 0.5) / fw;
                    let ua = ((u - 0.5) * inv_sa + 0.5).clamp(0.0, 1.0);
                    let ub = ((u - 0.5) * inv_sb + 0.5).clamp(0.0, 1.0);
                    let ca = fb_a.sample_bilinear(ua, va);
                    let cb = fb_b.sample_bilinear(ub, vb);
                    out.pixels[row + x] = ca.lerp(cb, p);
                }
            }
        }
        _ => {
            out.pixels.copy_from_slice(&fb_b.pixels[..w * h]);
        }
    }
    out
}

/// Apply active single-frame CPU transitions (`ZoomBlur`, `Glitch`, `Radial`) matching GPU mode 17.
pub fn apply_cpu_transitions(fb: &mut FrameBuffer, transitions: &[Transition], t: f32) {
    let w = fb.width as usize;
    let h = fb.height as usize;
    if w == 0 || h == 0 {
        return;
    }
    for tr in transitions {
        if t < tr.start || t > tr.end {
            continue;
        }
        let prog = ((t - tr.start) / (tr.end - tr.start).max(1e-4)).clamp(0.0, 1.0);
        match tr.kind {
            TransitionKind::ZoomBlur => {
                let snap = fb.pixels.clone();
                let strength = (prog * std::f32::consts::PI).sin() * 0.045;
                let fw = w as f32;
                let fh = h as f32;
                for y in 0..h {
                    let v = (y as f32 + 0.5) / fh;
                    for x in 0..w {
                        let u = (x as f32 + 0.5) / fw;
                        let du = u - 0.5;
                        let dv = v - 0.5;
                        let mut acc = LinearRgba::TRANSPARENT;
                        for s in 0..8 {
                            let f = (s as f32 / 7.0 - 0.5) * strength;
                            let sx = ((u - du * f).clamp(0.0, 0.999) * fw) as usize;
                            let sy = ((v - dv * f).clamp(0.0, 0.999) * fh) as usize;
                            let c = snap[sy * w + sx];
                            acc.r += c.r * 0.125;
                            acc.g += c.g * 0.125;
                            acc.b += c.b * 0.125;
                            acc.a += c.a * 0.125;
                        }
                        fb.pixels[y * w + x] = acc;
                    }
                }
            }
            TransitionKind::Glitch => {
                let snap = fb.pixels.clone();
                let str_amt = (prog * std::f32::consts::PI).sin();
                for y in 0..h {
                    let band = ((y as f32 / h as f32) * 28.0).floor() as u32;
                    let jit = (hash_noise(band, (prog * 30.0) as u32, 7) - 0.5) * 0.06 * str_amt * w as f32;
                    for x in 0..w {
                        let rx = ((x as f32 + jit * 1.4).round() as i32).clamp(0, w as i32 - 1) as usize;
                        let gx = ((x as f32 + jit * 0.3).round() as i32).clamp(0, w as i32 - 1) as usize;
                        let bx = ((x as f32 - jit * 1.2).round() as i32).clamp(0, w as i32 - 1) as usize;
                        fb.pixels[y * w + x] = LinearRgba::new(
                            snap[y * w + rx].r,
                            snap[y * w + gx].g,
                            snap[y * w + bx].b,
                            1.0,
                        );
                    }
                }
            }
            TransitionKind::Radial => {
                let aspect = w as f32 / h as f32;
                let rad = prog * 1.15;
                for y in 0..h {
                    let dy = (y as f32 + 0.5) / h as f32 - 0.5;
                    for x in 0..w {
                        let dx = ((x as f32 + 0.5) / w as f32 - 0.5) * aspect;
                        let d = dx.hypot(dy);
                        let m = 1.0 - smoothstep(rad - 0.08, rad + 0.08, d);
                        let p = &mut fb.pixels[y * w + x];
                        p.r *= m;
                        p.g *= m;
                        p.b *= m;
                    }
                }
            }
            _ => {}
        }
    }
}

#[inline]
fn aces_ch(x: f32) -> f32 {
    let x = x.max(0.0);
    ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
}

fn agx_rgb(r: f32, g: f32, b: f32) -> [f32; 3] {
    let c = [r.max(0.0), g.max(0.0), b.max(0.0)];
    let inset = [
        0.842_479_06 * c[0] + 0.078_433_6 * c[1] + 0.079_223_75 * c[2],
        0.042_328_24 * c[0] + 0.878_468_64 * c[1] + 0.079_166_13 * c[2],
        0.042_375_65 * c[0] + 0.078_433_6 * c[1] + 0.879_143 * c[2],
    ];
    let mut fitted = [0.0f32; 3];
    for i in 0..3 {
        let lv = ((inset[i].max(1e-6).log2() + 12.473_93) / 16.5).clamp(0.0, 1.0);
        let x2 = lv * lv;
        let x4 = x2 * x2;
        fitted[i] = (15.5 * x4 * x2 - 40.14 * x4 * lv + 31.96 * x4 - 6.868 * x2 * lv
            + 0.4298 * x2
            + 0.1191 * lv
            - 0.00232)
            .clamp(0.0, 1.0);
    }
    let out_srgb = [
        (1.196_879 * fitted[0] - 0.098_020_88 * fitted[1] - 0.099_029_74 * fitted[2]).clamp(0.0, 1.0),
        (-0.052_896_85 * fitted[0] + 1.151_903_1 * fitted[1] - 0.098_961_18 * fitted[2]).clamp(0.0, 1.0),
        (-0.052_971_63 * fitted[0] - 0.098_043_45 * fitted[1] + 1.151_073_7 * fitted[2]).clamp(0.0, 1.0),
    ];
    [
        srgb_to_linear(out_srgb[0]),
        srgb_to_linear(out_srgb[1]),
        srgb_to_linear(out_srgb[2]),
    ]
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn hash_noise(x: u32, y: u32, frame: u32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(frame.wrapping_mul(2_246_822_519));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
}
