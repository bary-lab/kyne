use crate::framebuffer::{FrameBuffer, blur_framebuffer};
use kyne_core::{BlendMode, Fill, Layer, LayerKind, Scene, Shadow, Stroke};

/// Render a single frame at time `t` seconds using the pure-CPU linear-light engine.
pub fn render_frame(scene: &Scene, frame_index: u32) -> FrameBuffer {
    let t = frame_index as f32 / scene.canvas.fps.max(1) as f32;
    render_frame_at_time(scene, t)
}

pub fn render_frame_at_time(scene: &Scene, t: f32) -> FrameBuffer {
    let mut fb = FrameBuffer::new(scene.canvas.width, scene.canvas.height);
    fb.fill_background(&scene.canvas.background);

    let mut order: Vec<usize> = (0..scene.layers.len()).collect();
    order.sort_by_key(|&i| (scene.layers[i].z_index, i));

    for idx in order {
        let layer = &scene.layers[idx];
        if !layer.is_visible_at(t, scene.canvas.duration) || layer.opacity <= 1e-4 {
            continue;
        }
        render_layer(&mut fb, layer);
    }

    fb
}

/// Render a list of frame indices in parallel using `std::thread::scope` (zero extra deps).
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

fn render_layer(fb: &mut FrameBuffer, layer: &Layer) {
    match &layer.kind {
        LayerKind::Rect {
            w,
            h,
            radius,
            fill,
            stroke,
        } => {
            if let Some(sh) = layer.shadow {
                draw_rounded_rect_shadow(fb, layer, *w, *h, *radius, sh);
            }
            if layer.blur > 0.5 {
                let mut scratch = FrameBuffer::new(fb.width, fb.height);
                draw_rounded_rect(
                    &mut scratch,
                    layer.transform.x,
                    layer.transform.y,
                    *w * layer.transform.scale_x,
                    *h * layer.transform.scale_y,
                    *radius * layer.transform.scale_x.min(layer.transform.scale_y),
                    fill,
                    *stroke,
                    layer.opacity,
                    BlendMode::Normal,
                );
                blur_framebuffer(&mut scratch, layer.blur);
                composite_over(fb, &scratch, layer.blend);
            } else {
                draw_rounded_rect(
                    fb,
                    layer.transform.x,
                    layer.transform.y,
                    *w * layer.transform.scale_x,
                    *h * layer.transform.scale_y,
                    *radius * layer.transform.scale_x.min(layer.transform.scale_y),
                    fill,
                    *stroke,
                    layer.opacity,
                    layer.blend,
                );
            }
        }
        LayerKind::Circle {
            radius,
            fill,
            stroke,
            ..
        } => {
            let r = *radius * layer.transform.scale_x.max(layer.transform.scale_y);
            draw_rounded_rect(
                fb,
                layer.transform.x,
                layer.transform.y,
                r * 2.0,
                r * 2.0,
                r,
                fill,
                *stroke,
                layer.opacity,
                layer.blend,
            );
        }
        LayerKind::Line { x2, y2, stroke } => {
            draw_line(
                fb,
                layer.transform.x,
                layer.transform.y,
                *x2,
                *y2,
                *stroke,
                layer.opacity,
                layer.blend,
            );
        }
        _ => {}
    }
}

fn draw_rounded_rect_shadow(
    fb: &mut FrameBuffer,
    layer: &Layer,
    w: f32,
    h: f32,
    radius: f32,
    sh: Shadow,
) {
    let sw = w * layer.transform.scale_x;
    let sh_h = h * layer.transform.scale_y;
    let sr = radius * layer.transform.scale_x.min(layer.transform.scale_y);
    let cx = layer.transform.x + sh.dx;
    let cy = layer.transform.y + sh.dy;
    let spread = sh.blur.max(1.0);
    let half_w = sw * 0.5;
    let half_h = sh_h * 0.5;
    let x0 = ((cx - half_w - spread * 2.5).floor() as i32).max(0);
    let y0 = ((cy - half_h - spread * 2.5).floor() as i32).max(0);
    let x1 = ((cx + half_w + spread * 2.5).ceil() as i32).min(fb.width as i32 - 1);
    let y1 = ((cy + half_h + spread * 2.5).ceil() as i32).min(fb.height as i32 - 1);
    let base_col = sh.color.to_linear();
    let inv_sigma = 1.0 / (spread * 0.65).max(0.5);

    for py in y0..=y1 {
        let dy = (py as f32 + 0.5) - cy;
        for px in x0..=x1 {
            let dx = (px as f32 + 0.5) - cx;
            let d = sd_rounded_box(dx, dy, half_w, half_h, sr);
            // Smooth analytical Gaussian falloff outside rounded-box SDF.
            let falloff = if d <= 0.0 {
                1.0
            } else {
                let t = d * inv_sigma;
                (-0.5 * t * t).exp()
            };
            let cov = falloff * layer.opacity;
            if cov > 0.002 {
                fb.blend_pixel(px, py, base_col.scale_alpha(cov), BlendMode::Normal);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_rect(
    fb: &mut FrameBuffer,
    cx: f32,
    cy: f32,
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
    let half_w = w * 0.5;
    let half_h = h * 0.5;
    let r = radius.clamp(0.0, half_w.min(half_h));
    let pad = stroke.map_or(2.0, |s| s.width + 2.0);
    let x0 = ((cx - half_w - pad).floor() as i32).max(0);
    let y0 = ((cy - half_h - pad).floor() as i32).max(0);
    let x1 = ((cx + half_w + pad).ceil() as i32).min(fb.width as i32 - 1);
    let y1 = ((cy + half_h + pad).ceil() as i32).min(fb.height as i32 - 1);
    let inv_w = 1.0 / w;
    let inv_h = 1.0 / h;
    let stroke_lin = stroke.map(|s| (s.color.to_linear(), s.width));

    for py in y0..=y1 {
        let dy = (py as f32 + 0.5) - cy;
        let v = (dy + half_h) * inv_h;
        for px in x0..=x1 {
            let dx = (px as f32 + 0.5) - cx;
            let d = sd_rounded_box(dx, dy, half_w, half_h, r);
            let fill_cov = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if fill_cov > 1e-4 {
                let u = (dx + half_w) * inv_w;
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

fn composite_over(dst: &mut FrameBuffer, src: &FrameBuffer, mode: BlendMode) {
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
    fn renders_basic_rect_scene() {
        let scene = parse_scene(
            r#"
            canvas 320x180 @30 dur=1.0 bg=#0A0F1E
            rect card x=160 y=90 w=140 h=80 r=16 fill=linear(135,#3B82F6,#8B5CF6) stroke=#FFFFFF44:2 shadow=0:8:16:#00000099
            "#,
        )
        .unwrap();
        let fb = render_frame(&scene, 0);
        let center = fb.pixels[(90 * 320 + 160) as usize];
        assert!(center.b > 0.25, "expected bright blue-purple card at center");
    }
}
