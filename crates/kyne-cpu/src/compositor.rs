use crate::framebuffer::{FrameBuffer, blur_framebuffer};
use kyne_core::{
    Affine2D, BlendMode, EvaluatedLayer, Fill, LayerKind, Scene, Shadow, Stroke, evaluate_scene,
};

/// Render a single frame at `frame_index`, including shutter-angle temporal motion blur when enabled.
pub fn render_frame(scene: &Scene, frame_index: u32) -> FrameBuffer {
    let fps = scene.canvas.fps.max(1) as f32;
    let base_t = frame_index as f32 / fps;
    let samples = if scene.canvas.shutter_angle > 1.0 && scene.canvas.motion_samples > 1 {
        scene.canvas.motion_samples.min(16)
    } else {
        1
    };

    if samples == 1 {
        return render_frame_at_time(scene, base_t);
    }

    let shutter_dur = (scene.canvas.shutter_angle / 360.0) / fps;
    let mut accum = FrameBuffer::new(scene.canvas.width, scene.canvas.height);
    let weight = 1.0 / samples as f32;
    for s in 0..samples {
        let frac = (s as f32 + 0.5) / samples as f32 - 0.5;
        let t = (base_t + frac * shutter_dur).clamp(0.0, scene.canvas.duration);
        let sub = render_frame_at_time(scene, t);
        for (acc, &px) in accum.pixels.iter_mut().zip(sub.pixels.iter()) {
            acc.r += px.r * weight;
            acc.g += px.g * weight;
            acc.b += px.b * weight;
            acc.a += px.a * weight;
        }
    }
    accum
}

pub fn render_frame_at_time(scene: &Scene, t: f32) -> FrameBuffer {
    let eval = evaluate_scene(scene, t);
    let mut fb = FrameBuffer::new(scene.canvas.width, scene.canvas.height);
    fb.fill_background(&scene.canvas.background);

    for ev_layer in &eval.layers {
        if !ev_layer.layer.is_visible_at(t, scene.canvas.duration) || ev_layer.world_opacity <= 1e-4
        {
            continue;
        }
        render_evaluated_layer(&mut fb, ev_layer, t);
    }

    fb
}

/// Render a list of frame indices in parallel using `std::thread::scope`.
pub fn render_frames_parallel(scene: &Scene, frame_indices: &[u32]) -> Vec<FrameBuffer> {
    if frame_indices.len() <= 1 {
        return frame_indices.iter().map(|&i| render_frame(scene, i)).collect();
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(frame_indices.len());
    let chunk_size = frame_indices.len().div_ceil(threads);
    let mut chunks_out: Vec<Vec<FrameBuffer>> = Vec::with_capacity(threads);

    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for chunk in frame_indices.chunks(chunk_size) {
            handles.push(s.spawn(move || {
                chunk
                    .iter()
                    .map(|&fi| render_frame(scene, fi))
                    .collect::<Vec<_>>()
            }));
        }
        for h in handles {
            chunks_out.push(h.join().unwrap_or_default());
        }
    });

    chunks_out.into_iter().flatten().collect()
}

fn render_evaluated_layer(fb: &mut FrameBuffer, ev: &EvaluatedLayer, t: f32) {
    let layer = &ev.layer;
    let xform = ev.world_transform;
    let opacity = ev.world_opacity;

    match &layer.kind {
        LayerKind::Group => {}
        LayerKind::Rect {
            w,
            h,
            radius,
            fill,
            stroke,
        } => {
            if layer.backdrop_blur > 0.5 {
                apply_backdrop_blur_rect(fb, xform, *w, *h, *radius, layer.backdrop_blur, opacity);
            }
            if let Some(sh) = layer.shadow {
                draw_rounded_rect_shadow(fb, xform, *w, *h, *radius, sh, opacity);
            }
            if layer.blur > 0.5 {
                let mut scratch = FrameBuffer::new(fb.width, fb.height);
                draw_rounded_rect_xform(
                    &mut scratch,
                    xform,
                    *w,
                    *h,
                    *radius,
                    fill,
                    *stroke,
                    opacity,
                    BlendMode::Normal,
                );
                blur_framebuffer(&mut scratch, layer.blur);
                composite_over(fb, &scratch, layer.blend);
            } else {
                draw_rounded_rect_xform(
                    fb,
                    xform,
                    *w,
                    *h,
                    *radius,
                    fill,
                    *stroke,
                    opacity,
                    layer.blend,
                );
            }
        }
        LayerKind::Circle {
            radius,
            fill,
            stroke,
            arc_start_deg,
            arc_sweep_deg,
        } => {
            if let Some(sh) = layer.shadow {
                draw_rounded_rect_shadow(fb, xform, radius * 2.0, radius * 2.0, *radius, sh, opacity);
            }
            if (*arc_sweep_deg - 360.0).abs() < 0.01 {
                draw_rounded_rect_xform(
                    fb,
                    xform,
                    radius * 2.0,
                    radius * 2.0,
                    *radius,
                    fill,
                    *stroke,
                    opacity,
                    layer.blend,
                );
            } else {
                draw_arc_ring(
                    fb,
                    xform,
                    *radius,
                    *arc_start_deg,
                    *arc_sweep_deg,
                    fill,
                    *stroke,
                    opacity,
                    layer.blend,
                );
            }
        }
        LayerKind::Line { x2, y2, stroke } => {
            let (sx1, sy1) = xform.transform_point(0.0, 0.0);
            let (sx2, sy2) = xform.transform_point(*x2 - layer.transform.x, *y2 - layer.transform.y);
            draw_line(fb, sx1, sy1, sx2, sy2, *stroke, opacity, layer.blend);
        }
        LayerKind::Particles { w, h, config } => {
            draw_particles(fb, xform, *w, *h, config, t, opacity, layer.blend);
        }
        _ => {}
    }
}

fn apply_backdrop_blur_rect(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    w: f32,
    h: f32,
    radius: f32,
    blur_radius: f32,
    opacity: f32,
) {
    let Some(inv) = xform.inverse() else { return };
    let hw = w * 0.5;
    let hh = h * 0.5;
    let (bx0, by0, bx1, by1) = xform.transform_aabb(-hw, -hh, hw, hh);
    let pad = (blur_radius * 1.5).ceil() as i32;
    let x0 = (bx0.floor() as i32 - pad).max(0);
    let y0 = (by0.floor() as i32 - pad).max(0);
    let x1 = (bx1.ceil() as i32 + pad).min(fb.width as i32 - 1);
    let y1 = (by1.ceil() as i32 + pad).min(fb.height as i32 - 1);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let rw = (x1 - x0 + 1) as u32;
    let rh = (y1 - y0 + 1) as u32;
    let mut patch = FrameBuffer::new(rw, rh);
    for py in 0..rh {
        let src_y = (y0 as u32 + py) as usize;
        let src_start = src_y * fb.width as usize + x0 as usize;
        let dst_start = (py * rw) as usize;
        patch.pixels[dst_start..dst_start + rw as usize]
            .copy_from_slice(&fb.pixels[src_start..src_start + rw as usize]);
    }
    blur_framebuffer(&mut patch, blur_radius);

    let r = radius.clamp(0.0, hw.min(hh));
    let px_scale = xform.approx_scale();
    for py in y0..=y1 {
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, py as f32 + 0.5);
            let d = sd_rounded_box(lx, ly, hw, hh, r) * px_scale;
            let cov = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if cov > 1e-3 {
                let p_idx = ((py - y0) as usize) * (rw as usize) + ((px - x0) as usize);
                let blurred = patch.pixels[p_idx];
                let d_idx = (py as usize) * (fb.width as usize) + (px as usize);
                fb.pixels[d_idx] = fb.pixels[d_idx].lerp(blurred, cov);
            }
        }
    }
}

fn draw_rounded_rect_shadow(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    w: f32,
    h: f32,
    radius: f32,
    sh: Shadow,
    opacity: f32,
) {
    let shifted = Affine2D::translate(sh.dx, sh.dy).concat(xform);
    let Some(inv) = shifted.inverse() else { return };
    let hw = w * 0.5;
    let hh = h * 0.5;
    let spread = sh.blur.max(1.0);
    let px_scale = shifted.approx_scale();
    let pad = spread * 2.4;
    let (bx0, by0, bx1, by1) = shifted.transform_aabb(-hw, -hh, hw, hh);
    let x0 = ((bx0 - pad).floor() as i32).max(0);
    let y0 = ((by0 - pad).floor() as i32).max(0);
    let x1 = ((bx1 + pad).ceil() as i32).min(fb.width as i32 - 1);
    let y1 = ((by1 + pad).ceil() as i32).min(fb.height as i32 - 1);
    let r = radius.clamp(0.0, hw.min(hh));
    let base_col = sh.color.to_linear();
    let inv_sigma = 1.0 / (spread * 0.65).max(0.5);

    for py in y0..=y1 {
        let fpy = py as f32 + 0.5;
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, fpy);
            let d = sd_rounded_box(lx, ly, hw, hh, r) * px_scale;
            let falloff = if d <= 0.0 {
                1.0
            } else {
                let u = d * inv_sigma;
                (-0.5 * u * u).exp()
            };
            let cov = falloff * opacity;
            if cov > 0.002 {
                fb.blend_pixel(px, py, base_col.scale_alpha(cov), BlendMode::Normal);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_rect_xform(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    w: f32,
    h: f32,
    radius: f32,
    fill: &Fill,
    stroke: Option<Stroke>,
    opacity: f32,
    blend: BlendMode,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let Some(inv) = xform.inverse() else { return };
    let hw = w * 0.5;
    let hh = h * 0.5;
    let r = radius.clamp(0.0, hw.min(hh));
    let px_scale = xform.approx_scale();
    let pad = stroke.map_or(2.0, |s| s.width * px_scale + 2.0);
    let (bx0, by0, bx1, by1) = xform.transform_aabb(-hw, -hh, hw, hh);
    let x0 = ((bx0 - pad).floor() as i32).max(0);
    let y0 = ((by0 - pad).floor() as i32).max(0);
    let x1 = ((bx1 + pad).ceil() as i32).min(fb.width as i32 - 1);
    let y1 = ((by1 + pad).ceil() as i32).min(fb.height as i32 - 1);
    let inv_w = 1.0 / w;
    let inv_h = 1.0 / h;
    let stroke_lin = stroke.map(|s| (s.color.to_linear(), s.width * px_scale));

    for py in y0..=y1 {
        let fpy = py as f32 + 0.5;
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, fpy);
            let d = sd_rounded_box(lx, ly, hw, hh, r) * px_scale;
            let fill_cov = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if fill_cov > 1e-4 {
                let u = ((lx + hw) * inv_w).clamp(0.0, 1.0);
                let v = ((ly + hh) * inv_h).clamp(0.0, 1.0);
                let col = fill.sample_uv(u, v).scale_alpha(fill_cov);
                fb.blend_pixel(px, py, col, blend);
            }
            if let Some((scol, sw)) = stroke_lin {
                let sd = d.abs() - sw * 0.5;
                let scov = (0.5 - sd).clamp(0.0, 1.0) * opacity;
                if scov > 1e-4 {
                    fb.blend_pixel(px, py, scol.scale_alpha(scov), blend);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_arc_ring(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    radius: f32,
    start_deg: f32,
    sweep_deg: f32,
    fill: &Fill,
    stroke: Option<Stroke>,
    opacity: f32,
    blend: BlendMode,
) {
    if radius <= 0.5 || sweep_deg.abs() < 0.01 {
        return;
    }
    let Some(inv) = xform.inverse() else { return };
    let sw = stroke.map_or((radius * 0.18).max(4.0), |s| s.width);
    let px_scale = xform.approx_scale();
    let pad = sw * px_scale + 3.0;
    let (bx0, by0, bx1, by1) = xform.transform_aabb(-radius, -radius, radius, radius);
    let x0 = ((bx0 - pad).floor() as i32).max(0);
    let y0 = ((by0 - pad).floor() as i32).max(0);
    let x1 = ((bx1 + pad).ceil() as i32).min(fb.width as i32 - 1);
    let y1 = ((by1 + pad).ceil() as i32).min(fb.height as i32 - 1);
    let col_base = stroke
        .map(|s| s.color.to_linear())
        .unwrap_or_else(|| fill.sample_uv(0.5, 0.5));
    let start_rad = start_deg.to_radians();
    let sweep_rad = sweep_deg.clamp(-360.0, 360.0).to_radians();

    for py in y0..=y1 {
        let fpy = py as f32 + 0.5;
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, fpy);
            let dist = (lx * lx + ly * ly).sqrt();
            let ring_d = ((dist - radius).abs() - sw * 0.5) * px_scale;
            if ring_d > 1.0 {
                continue;
            }
            let ang = ly.atan2(lx);
            let mut rel = (ang - start_rad).rem_euclid(std::f32::consts::TAU);
            if sweep_rad < 0.0 {
                rel = (start_rad - ang).rem_euclid(std::f32::consts::TAU);
            }
            if rel <= sweep_rad.abs() {
                let cov = (0.5 - ring_d).clamp(0.0, 1.0) * opacity;
                if cov > 1e-4 {
                    fb.blend_pixel(px, py, col_base.scale_alpha(cov), blend);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_particles(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    w: f32,
    h: f32,
    cfg: &kyne_core::ParticlesConfig,
    t: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let base = cfg.color.to_linear();
    let hw = w * 0.5;
    let hh = h * 0.5;
    for i in 0..cfg.count {
        let h1 = splitmix64(cfg.seed.wrapping_add(i as u64 * 3 + 1));
        let h2 = splitmix64(cfg.seed.wrapping_add(i as u64 * 3 + 2));
        let h3 = splitmix64(cfg.seed.wrapping_add(i as u64 * 3 + 3));
        let u0 = (h1 & 0xFFFF) as f32 / 65535.0;
        let v0 = ((h1 >> 16) & 0xFFFF) as f32 / 65535.0;
        let r_frac = (h2 & 0xFFFF) as f32 / 65535.0;
        let phase = ((h2 >> 16) & 0xFFFF) as f32 / 65535.0 * std::f32::consts::TAU;
        let speed_mul = 0.4 + ((h3 & 0xFFFF) as f32 / 65535.0) * 1.2;

        let radius = cfg.min_radius + (cfg.max_radius - cfg.min_radius) * r_frac;
        let drift_y = (v0 * h - t * cfg.speed * speed_mul).rem_euclid(h) - hh;
        let drift_x = u0 * w - hw + (t * 0.8 + phase).sin() * (12.0 + radius * 1.5);
        let (sx, sy) = xform.transform_point(drift_x, drift_y);
        let pulse = 0.55 + 0.45 * (t * 1.6 + phase).sin();
        let rad = radius * xform.approx_scale();
        let x0 = ((sx - rad * 1.5).floor() as i32).max(0);
        let y0 = ((sy - rad * 1.5).floor() as i32).max(0);
        let x1 = ((sx + rad * 1.5).ceil() as i32).min(fb.width as i32 - 1);
        let y1 = ((sy + rad * 1.5).ceil() as i32).min(fb.height as i32 - 1);
        let inv_r = 1.0 / rad.max(0.5);
        for py in y0..=y1 {
            let dy = (py as f32 + 0.5) - sy;
            for px in x0..=x1 {
                let dx = (px as f32 + 0.5) - sx;
                let d = (dx * dx + dy * dy).sqrt() * inv_r;
                if d < 1.35 {
                    let soft = ((1.35 - d) / 1.35).powi(2) * pulse * opacity;
                    fb.blend_pixel(px, py, base.scale_alpha(soft), blend);
                }
            }
        }
    }
}

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[allow(clippy::too_many_arguments)]
fn draw_line(
    fb: &mut FrameBuffer,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    stroke: Stroke,
    opacity: f32,
    blend: BlendMode,
) {
    let half_w = stroke.width * 0.5;
    let min_x = ((x1.min(x2) - half_w - 2.0).floor() as i32).max(0);
    let min_y = ((y1.min(y2) - half_w - 2.0).floor() as i32).max(0);
    let max_x = ((x1.max(x2) + half_w + 2.0).ceil() as i32).min(fb.width as i32 - 1);
    let max_y = ((y1.max(y2) + half_w + 2.0).ceil() as i32).min(fb.height as i32 - 1);
    let vx = x2 - x1;
    let vy = y2 - y1;
    let len2 = (vx * vx + vy * vy).max(1e-6);
    let col = stroke.color.to_linear();

    for py in min_y..=max_y {
        let p_y = py as f32 + 0.5;
        for px in min_x..=max_x {
            let p_x = px as f32 + 0.5;
            let t = (((p_x - x1) * vx + (p_y - y1) * vy) / len2).clamp(0.0, 1.0);
            let cx = x1 + vx * t;
            let cy = y1 + vy * t;
            let dist = ((p_x - cx).powi(2) + (p_y - cy).powi(2)).sqrt();
            let cov = (0.5 - (dist - half_w)).clamp(0.0, 1.0) * opacity;
            if cov > 1e-4 {
                fb.blend_pixel(px, py, col.scale_alpha(cov), blend);
            }
        }
    }
}

pub fn composite_over(dst: &mut FrameBuffer, src: &FrameBuffer, mode: BlendMode) {
    for (d, &s) in dst.pixels.iter_mut().zip(src.pixels.iter()) {
        if s.a > 1e-5 {
            *d = s.blend_over(*d, mode);
        }
    }
}

#[inline]
pub fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - (bx - r);
    let qy = py.abs() - (by - r);
    let out_dist = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let in_dist = qx.max(qy).min(0.0);
    out_dist + in_dist - r
}

#[cfg(test)]
mod tests {
    use super::*;
    use kyne_core::parse_scene;

    #[test]
    fn renders_animated_rotated_card_with_motion_blur() {
        let scene = parse_scene(
            r#"
            canvas 320x180 @60 dur=1.0 bg=#0A0F1E shutter=180 samples=4
            rect card x=80 y=90 w=100 h=60 r=14 fill=linear(135,#3B82F6,#8B5CF6) stroke=#FFFFFF44:2 shadow=0:8:16:#00000099
            anim card.x 80 -> 240 t=0..1 ease=spring(180,18,1)
            anim card.rot 0 -> 15 t=0..1 ease=out_cubic
            "#,
        )
        .unwrap();
        let f0 = render_frame(&scene, 0);
        let f30 = render_frame(&scene, 30);
        // Card should have moved significantly from left toward right.
        let left_0 = f0.pixels[(90 * 320 + 80) as usize].b;
        let left_30 = f30.pixels[(90 * 320 + 80) as usize].b;
        assert!(left_0 > left_30 + 0.1, "expected animated motion across frames");
    }

    #[test]
    fn renders_glassmorphism_backdrop_blur() {
        let scene = parse_scene(
            r#"
            canvas 240x160 @30 dur=1.0 bg=#080C18
            circle orb x=120 y=80 r=50 fill=#6366F1
            rect glass x=120 y=80 w=140 h=90 r=18 fill=#FFFFFF1A stroke=#FFFFFF33:1.5 backdrop_blur=14
            "#,
        )
        .unwrap();
        let fb = render_frame(&scene, 0);
        let px = fb.pixels[(80 * 240 + 120) as usize];
        assert!(px.b > 0.15, "backdrop blur glass card should preserve tinted glow");
    }
}
