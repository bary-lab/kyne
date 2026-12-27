use crate::assets::{list_sequence_frames, load_cached_image};
use crate::charts::draw_chart_layer;
use crate::framebuffer::{FrameBuffer, blur_framebuffer};
use crate::post::{apply_cpu_post_grade, apply_cpu_transitions, blend_two_scene_transition};
use crate::video::load_video_frame_rgba8;
use kyne_audio::{AudioBuffer, analyze_scene_beats_cached, mix_scene_audio_cached};
use kyne_core::{
    Affine2D, AudioVizStyle, BlendMode, CodeLanguage, DiffMark, EvaluatedFrame, EvaluatedLayer,
    Fill, FitMode, GridStyle, LayerKind, LinearRgba, LottieGeometry, Rgba8, Scene, Shadow, Stroke,
    TextAlign, TextStagger, Transition, count_code_chars, evaluate_scene,
    evaluate_scene_with_audio, highlight_code, load_cached_lottie,
};
use kyne_vector::{
    CoverageMask, FillRule, Path, TextStyle, ellipse_path, layout_text, morph_svg_documents,
    parse_svg_source, rasterize_path, rounded_rect_path,
};

/// Evaluate a scene at time `t`, automatically applying cached beat/bass/energy audio reactions
/// whenever `scene.reactions` is non-empty (zero overhead when empty).
pub fn evaluate_scene_reactive(scene: &Scene, t: f32) -> EvaluatedFrame {
    if scene.reactions.is_empty() {
        evaluate_scene(scene, t)
    } else {
        let beats = analyze_scene_beats_cached(scene);
        evaluate_scene_with_audio(scene, t, |src, ts, sm| beats.sample_source(src, ts, sm))
    }
}

/// Return the active two-scene transition `(transition, raw_progress, t_a, t_b)` at time `t`, if any.
pub fn active_two_scene_transition(scene: &Scene, t: f32) -> Option<(&Transition, f32, f32, f32)> {
    for tr in &scene.transitions {
        if !tr.kind.is_two_scene() {
            continue;
        }
        if t >= tr.start && t <= tr.end && tr.end > tr.start + 1e-5 {
            let raw_p = ((t - tr.start) / (tr.end - tr.start)).clamp(0.0, 1.0);
            let cut = tr.cut_time();
            let t_a = t.min((cut - 0.002).max(0.0));
            let t_b = t.max((cut + 0.002).min(scene.canvas.duration));
            return Some((tr, raw_p, t_a, t_b));
        }
    }
    None
}

/// Render a single frame at `frame_index`, including two-scene cinema transitions & shutter motion blur.
pub fn render_frame(scene: &Scene, frame_index: u32) -> FrameBuffer {
    let fps = scene.canvas.fps.max(1) as f32;
    let base_t = frame_index as f32 / fps;
    let samples = scene.canvas.effective_motion_samples();

    let mut fb = if let Some((tr, raw_p, t_a, t_b)) = active_two_scene_transition(scene, base_t) {
        let fb_a = render_frame_at_time(scene, t_a);
        let fb_b = render_frame_at_time(scene, t_b);
        blend_two_scene_transition(&fb_a, &fb_b, tr.kind, raw_p)
    } else if samples == 1 {
        render_frame_at_time(scene, base_t)
    } else {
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
    };

    let eval_center = evaluate_scene_reactive(scene, base_t);
    apply_cpu_transitions(&mut fb, &scene.transitions, base_t);
    apply_cpu_post_grade(&mut fb, &eval_center.grade, frame_index);
    fb
}

pub fn render_frame_at_time(scene: &Scene, t: f32) -> FrameBuffer {
    let eval = evaluate_scene_reactive(scene, t);
    let mut fb = FrameBuffer::new(scene.canvas.width, scene.canvas.height);
    fb.fill_background(&scene.canvas.background);
    let scene_audio = if eval
        .layers
        .iter()
        .any(|ev| matches!(ev.layer.kind, LayerKind::AudioViz { .. }))
    {
        Some(mix_scene_audio_cached(scene))
    } else {
        None
    };

    // Collect matte source IDs referenced by any visible layer (hidden from direct paint, AE Track Matte semantics)
    let matte_ids: std::collections::HashSet<&str> = eval
        .layers
        .iter()
        .filter(|ev| ev.layer.is_visible_at(t, scene.canvas.duration) && ev.world_opacity > 1e-4)
        .filter_map(|ev| ev.layer.mask.as_deref())
        .collect();

    for ev_layer in &eval.layers {
        if !ev_layer.layer.is_visible_at(t, scene.canvas.duration) || ev_layer.world_opacity <= 1e-4
        {
            continue;
        }
        if matte_ids.contains(ev_layer.layer.id.as_str()) {
            continue;
        }
        if let Some(ref mask_id) = ev_layer.layer.mask
            && let Some(matte_ev) = eval.layers.iter().find(|l| l.layer.id == *mask_id)
        {
            let mut matte_fb = FrameBuffer::new(fb.width, fb.height);
            if matte_ev.layer.is_visible_at(t, scene.canvas.duration)
                && matte_ev.world_opacity > 1e-4
            {
                render_evaluated_layer(&mut matte_fb, matte_ev, t, scene_audio.as_deref());
            }
            let mut fill_fb = FrameBuffer::new(fb.width, fb.height);
            let mut unblended = ev_layer.clone();
            unblended.layer.blend = BlendMode::Normal;
            render_evaluated_layer(&mut fill_fb, &unblended, t, scene_audio.as_deref());
            let inv = ev_layer.layer.invert_mask;
            for (fp, mp) in fill_fb.pixels.iter_mut().zip(matte_fb.pixels.iter()) {
                let m = if inv {
                    (1.0 - mp.a).clamp(0.0, 1.0)
                } else {
                    mp.a.clamp(0.0, 1.0)
                };
                fp.r *= m;
                fp.g *= m;
                fp.b *= m;
                fp.a *= m;
            }
            composite_over(&mut fb, &fill_fb, ev_layer.layer.blend);
        } else if ev_layer.layer.transform.rot_x_deg.abs() > 0.05
            || ev_layer.layer.transform.rot_y_deg.abs() > 0.05
        {
            let mut flat_fb = FrameBuffer::new(fb.width, fb.height);
            let mut unblended = ev_layer.clone();
            unblended.layer.blend = BlendMode::Normal;
            unblended.layer.backdrop_blur = 0.0;
            render_evaluated_layer(&mut flat_fb, &unblended, t, scene_audio.as_deref());
            composite_perspective_25d(
                &mut fb,
                &flat_fb,
                ev_layer.world_transform.tx,
                ev_layer.world_transform.ty,
                ev_layer.layer.transform.rot_x_deg,
                ev_layer.layer.transform.rot_y_deg,
                ev_layer.layer.transform.perspective,
                ev_layer.layer.blend,
            );
        } else {
            render_evaluated_layer(&mut fb, ev_layer, t, scene_audio.as_deref());
        }
    }

    fb
}

#[allow(clippy::too_many_arguments)]
fn composite_perspective_25d(
    dst: &mut FrameBuffer,
    src: &FrameBuffer,
    cx: f32,
    cy: f32,
    rx_deg: f32,
    ry_deg: f32,
    persp: f32,
    blend: BlendMode,
) {
    let w = dst.width as usize;
    let h = dst.height as usize;
    let wf = w as f32;
    let hf = h as f32;
    let d = persp.max(180.0);
    let rx = rx_deg.to_radians();
    let ry = ry_deg.to_radians();
    let (srx, crx) = rx.sin_cos();
    let (sry, cry) = ry.sin_cos();
    let ex = (cry, 0.0, -sry);
    let ey = (sry * srx, crx, cry * srx);
    let n = (sry * crx, -srx, cry * crx);
    let tilt_mag = (srx.abs() + sry.abs()).clamp(0.0, 1.0);

    for y in 0..h {
        let sy = (y as f32 + 0.5) - cy;
        for x in 0..w {
            let sx = (x as f32 + 0.5) - cx;
            let denom = sx * n.0 + sy * n.1 + d * n.2;
            if denom.abs() <= 1e-4 {
                continue;
            }
            let t_ray = (d * n.2) / denom;
            if t_ray <= 0.05 {
                continue;
            }
            let hx = t_ray * sx;
            let hy = t_ray * sy;
            let hz = d * (t_ray - 1.0);
            let u_loc = hx * ex.0 + hy * ex.1 + hz * ex.2;
            let v_loc = hx * ey.0 + hy * ey.1 + hz * ey.2;
            let src_x = cx + u_loc - 0.5;
            let src_y = cy + v_loc - 0.5;
            if src_x < -0.5 || src_y < -0.5 || src_x > wf - 0.5 || src_y > hf - 0.5 {
                continue;
            }
            let x0 = (src_x.floor() as i32).clamp(0, w as i32 - 1) as usize;
            let y0 = (src_y.floor() as i32).clamp(0, h as i32 - 1) as usize;
            let x1 = (x0 + 1).min(w - 1);
            let y1 = (y0 + 1).min(h - 1);
            let fx = (src_x - x0 as f32).clamp(0.0, 1.0);
            let fy = (src_y - y0 as f32).clamp(0.0, 1.0);

            let c00 = src.pixels[y0 * w + x0];
            let c10 = src.pixels[y0 * w + x1];
            let c01 = src.pixels[y1 * w + x0];
            let c11 = src.pixels[y1 * w + x1];
            let ix0 = (1.0 - fx) * (1.0 - fy);
            let ix1 = fx * (1.0 - fy);
            let iy0 = (1.0 - fx) * fy;
            let iy1 = fx * fy;
            let mut col = LinearRgba::new(
                c00.r * ix0 + c10.r * ix1 + c01.r * iy0 + c11.r * iy1,
                c00.g * ix0 + c10.g * ix1 + c01.g * iy0 + c11.g * iy1,
                c00.b * ix0 + c10.b * ix1 + c01.b * iy0 + c11.b * iy1,
                c00.a * ix0 + c10.a * ix1 + c01.a * iy0 + c11.a * iy1,
            );
            if col.a <= 1e-4 {
                continue;
            }
            let diag = (u_loc * 0.0014 + v_loc * 0.0010) - (sry * 1.15 - srx * 0.85);
            let band = (-diag * diag * 12.0).exp() * tilt_mag * 0.14 * col.a;
            col.r += band;
            col.g += band;
            col.b += band;
            let idx = y * w + x;
            dst.pixels[idx] = col.blend_over(dst.pixels[idx], blend);
        }
    }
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

/// Render a batch of frames in parallel straight to compact sRGB RGBA8 bytes (4x smaller RAM
/// footprint than holding HDR `FrameBuffer`s across threads!).
pub fn render_frames_rgba8_parallel(scene: &Scene, frame_indices: &[u32]) -> Vec<Vec<u8>> {
    if frame_indices.len() <= 1 {
        return frame_indices
            .iter()
            .map(|&i| render_frame(scene, i).to_rgba8_bytes())
            .collect();
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(frame_indices.len());
    let chunk_size = frame_indices.len().div_ceil(threads);
    let mut chunks_out: Vec<Vec<Vec<u8>>> = Vec::with_capacity(threads);

    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for chunk in frame_indices.chunks(chunk_size) {
            handles.push(s.spawn(move || {
                chunk
                    .iter()
                    .map(|&fi| render_frame(scene, fi).to_rgba8_bytes())
                    .collect::<Vec<_>>()
            }));
        }
        for h in handles {
            chunks_out.push(h.join().unwrap_or_default());
        }
    });

    chunks_out.into_iter().flatten().collect()
}

pub fn render_single_layer_into(fb: &mut FrameBuffer, ev: &EvaluatedLayer, t: f32) {
    render_evaluated_layer(fb, ev, t, None);
}

/// Rasterize a single layer into a tight clipped bounding patch `(ox, oy, w, h, rgba8)` for
/// minimal-bandwidth GPU overlay upload (typically 20x-60x smaller than a full 1080p frame!).
pub fn render_layer_tight_rgba8(
    ev: &EvaluatedLayer,
    canvas_w: u32,
    canvas_h: u32,
    t: f32,
) -> Option<(i32, i32, u32, u32, Vec<u8>)> {
    render_layer_tight_rgba8_with_audio(ev, canvas_w, canvas_h, t, None)
}

pub fn render_layer_tight_rgba8_with_audio(
    ev: &EvaluatedLayer,
    canvas_w: u32,
    canvas_h: u32,
    t: f32,
    scene_audio: Option<&AudioBuffer>,
) -> Option<(i32, i32, u32, u32, Vec<u8>)> {
    let bounds = estimate_layer_screen_bounds(ev, canvas_w, canvas_h)?;
    let (x0, y0, x1, y1) = bounds;
    let w = (x1 - x0).max(0) as u32;
    let h = (y1 - y0).max(0) as u32;
    if w == 0 || h == 0 {
        return None;
    }
    let mut shifted_ev = ev.clone();
    shifted_ev.world_transform =
        Affine2D::translate(-(x0 as f32), -(y0 as f32)).concat(ev.world_transform);
    let mut patch = FrameBuffer::new(w, h);
    render_evaluated_layer(&mut patch, &shifted_ev, t, scene_audio);
    Some((x0, y0, w, h, patch.to_rgba8_bytes()))
}

fn estimate_layer_screen_bounds(
    ev: &EvaluatedLayer,
    canvas_w: u32,
    canvas_h: u32,
) -> Option<(i32, i32, i32, i32)> {
    let layer = &ev.layer;
    let pad = (layer.blur * 2.5
        + layer
            .shadow
            .map_or(0.0, |s| s.blur * 2.5 + s.dx.abs() + s.dy.abs())
        + 14.0)
        .ceil();
    let local_rect = match &layer.kind {
        LayerKind::Text {
            content,
            size,
            weight,
            align,
            tracking,
            line_height,
            max_width,
            font,
            mono,
            tabular,
            stagger,
            active_pill,
            glow,
            ..
        } => {
            if content.is_empty() {
                return None;
            }
            let style = TextStyle {
                size: *size,
                weight: *weight,
                align: *align,
                tracking: *tracking,
                line_height: *line_height,
                max_width: *max_width,
                font_path: font.as_deref(),
                mono: *mono,
                tabular: *tabular,
            };
            let m = layout_text(content, &style, false);
            let extra_y = if *stagger != TextStagger::None { *size * 0.9 } else { 0.0 };
            let glow_pad = glow.map_or(0.0, |g| g.blur * 2.5 + 8.0);
            let pill_pad = if active_pill.is_some() { *size * 0.36 } else { 0.0 };
            (
                m.min_x - *size * 0.25 - glow_pad - pill_pad,
                m.min_y - *size * 0.30 - glow_pad - pill_pad,
                m.max_x + *size * 0.25 + glow_pad + pill_pad,
                m.max_y + *size * 0.25 + extra_y + glow_pad + pill_pad,
            )
        }
        LayerKind::Svg { w, h, .. }
        | LayerKind::Lottie { w, h, .. }
        | LayerKind::CodeBlock { w, h, .. }
        | LayerKind::Image { w, h, .. }
        | LayerKind::Sequence { w, h, .. }
        | LayerKind::Video { w, h, .. }
        | LayerKind::Chart { w, h, .. }
        | LayerKind::AudioViz { w, h, .. }
        | LayerKind::Rect { w, h, .. } => (-*w * 0.5, -*h * 0.5, *w * 0.5, *h * 0.5),
        LayerKind::Circle { radius, .. } => (-*radius, -*radius, *radius, *radius),
        _ => return Some((0, 0, canvas_w as i32, canvas_h as i32)),
    };

    let (bx0, by0, bx1, by1) =
        ev.world_transform
            .transform_aabb(local_rect.0, local_rect.1, local_rect.2, local_rect.3);
    let x0 = ((bx0 - pad).floor() as i32).max(0);
    let y0 = ((by0 - pad).floor() as i32).max(0);
    let x1 = ((bx1 + pad).ceil() as i32).min(canvas_w as i32);
    let y1 = ((by1 + pad).ceil() as i32).min(canvas_h as i32);
    if x1 <= x0 || y1 <= y0 {
        None
    } else {
        Some((x0, y0, x1, y1))
    }
}

fn render_evaluated_layer(
    fb: &mut FrameBuffer,
    ev: &EvaluatedLayer,
    t: f32,
    scene_audio: Option<&AudioBuffer>,
) {
    let layer = &ev.layer;
    let xform = ev.world_transform;
    let opacity = ev.world_opacity;

    match &layer.kind {
        LayerKind::Group | LayerKind::Stack { .. } => {}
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
        LayerKind::Text {
            content,
            size,
            weight,
            fill,
            align,
            tracking,
            line_height,
            max_width,
            font,
            mono,
            tabular,
            reveal,
            stagger,
            karaoke,
            highlight,
            active_pill,
            glow,
        } => {
            let style = TextStyle {
                size: *size,
                weight: *weight,
                align: *align,
                tracking: *tracking,
                line_height: *line_height,
                max_width: *max_width,
                font_path: font.as_deref(),
                mono: *mono,
                tabular: *tabular,
            };
            draw_text_layer(
                fb,
                xform,
                content,
                &style,
                fill,
                layer.shadow,
                *glow,
                layer.blur,
                *reveal,
                *stagger,
                *karaoke,
                highlight.as_ref(),
                *active_pill,
                opacity,
                layer.blend,
            );
        }
        LayerKind::Svg {
            w,
            h,
            source,
            is_path_only,
            fill,
            stroke,
            trim_start,
            trim_end,
            tip_glow,
            morph_to,
            morph,
        } => {
            draw_svg_layer(
                fb,
                xform,
                *w,
                *h,
                source,
                *is_path_only,
                fill.as_ref(),
                *stroke,
                *trim_start,
                *trim_end,
                *tip_glow,
                morph_to.as_deref(),
                *morph,
                opacity,
                layer.blend,
            );
        }
        LayerKind::Image {
            src,
            w,
            h,
            radius,
            fit,
        } => {
            if let Some(img) = load_cached_image(src) {
                draw_image_layer(fb, &img, xform, *w, *h, *radius, *fit, layer.shadow, opacity, layer.blend);
            }
        }
        LayerKind::Sequence {
            dir,
            pattern,
            fps,
            loop_seq,
            speed,
            w,
            h,
            radius,
            fit,
        } => {
            let frames = list_sequence_frames(dir, pattern.as_deref());
            if !frames.is_empty() {
                let local_t = (t - layer.start).max(0.0) * speed.max(0.01);
                let exact_pos = local_t * fps.max(1.0);
                let base_idx = exact_pos.floor() as usize;
                let frac = exact_pos - exact_pos.floor();
                let n = frames.len();
                let idx0 = if *loop_seq { base_idx % n } else { base_idx.min(n - 1) };
                let idx1 = if *loop_seq {
                    (base_idx + 1) % n
                } else {
                    (base_idx + 1).min(n - 1)
                };
                if let Some(p0) = frames[idx0].to_str()
                    && let Some(img0) = load_cached_image(p0)
                {
                    if idx0 != idx1
                        && frac > 0.04
                        && frac < 0.96
                        && let Some(p1) = frames[idx1].to_str()
                        && let Some(img1) = load_cached_image(p1)
                    {
                        draw_image_layer_blended(
                            fb,
                            &img0,
                            &img1,
                            frac,
                            xform,
                            *w,
                            *h,
                            *radius,
                            *fit,
                            layer.shadow,
                            opacity,
                            layer.blend,
                        );
                    } else {
                        draw_image_layer(
                            fb,
                            &img0,
                            xform,
                            *w,
                            *h,
                            *radius,
                            *fit,
                            layer.shadow,
                            opacity,
                            layer.blend,
                        );
                    }
                }
            }
        }
        LayerKind::Video {
            src,
            trim_start,
            trim_end,
            speed,
            loop_video,
            w,
            h,
            radius,
            fit,
        } => {
            if let Some((raw, _frame_id)) = load_video_frame_rgba8(
                src,
                t,
                layer.start,
                *trim_start,
                *trim_end,
                *speed,
                *loop_video,
            ) {
                let img = FrameBuffer::from_rgba8(raw.width, raw.height, &raw.rgba);
                draw_image_layer(
                    fb,
                    &img,
                    xform,
                    *w,
                    *h,
                    *radius,
                    *fit,
                    layer.shadow,
                    opacity,
                    layer.blend,
                );
            }
        }
        LayerKind::Chart {
            chart_kind,
            w,
            h,
            title,
            unit,
            series,
            time_labels,
        } => {
            draw_chart_layer(
                fb,
                xform,
                *chart_kind,
                *w,
                *h,
                title,
                unit,
                series,
                time_labels,
                ev.local_progress,
                opacity,
                layer.blend,
            );
        }
        LayerKind::Grid {
            style,
            w,
            h,
            spacing,
            thickness,
            color,
            fade,
            scroll_x,
            scroll_y,
        } => {
            draw_grid_layer(
                fb,
                xform,
                *style,
                *w,
                *h,
                *spacing,
                *thickness,
                *color,
                *fade,
                *scroll_x,
                *scroll_y,
                t,
                opacity,
                layer.blend,
            );
        }
        LayerKind::MeshGradient {
            w,
            h,
            colors,
            speed,
            scale,
            seed,
        } => {
            draw_mesh_gradient_layer(
                fb,
                xform,
                *w,
                *h,
                *colors,
                *speed,
                *scale,
                *seed,
                t,
                opacity,
                layer.blend,
            );
        }
        LayerKind::AudioViz {
            style,
            w,
            h,
            bars,
            fill,
            mirror,
            gain,
        } => {
            draw_audio_viz_layer(
                fb,
                xform,
                *style,
                *w,
                *h,
                *bars,
                fill,
                *mirror,
                *gain,
                t,
                scene_audio,
                opacity,
                layer.blend,
            );
        }
        LayerKind::Lottie {
            src,
            w,
            h,
            loop_anim,
            speed,
        } => {
            let local_t = (t - layer.start).max(0.0);
            draw_lottie_layer(
                fb,
                xform,
                src,
                *w,
                *h,
                local_t,
                *speed,
                *loop_anim,
                opacity,
                layer.blend,
            );
        }
        LayerKind::CodeBlock {
            code,
            lang,
            title,
            w,
            h,
            size,
            radius,
            bg,
            stroke,
            type_progress,
            cursor,
            line_numbers,
            chrome,
            focus_lines,
            diff,
            diff_lines,
        } => {
            draw_code_block_layer(
                fb,
                xform,
                code,
                *lang,
                title.as_deref(),
                *w,
                *h,
                *size,
                *radius,
                bg,
                *stroke,
                layer.shadow,
                *type_progress,
                *cursor,
                *line_numbers,
                *chrome,
                focus_lines.as_deref(),
                *diff,
                diff_lines.as_deref(),
                t,
                opacity,
                layer.blend,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_audio_viz_layer(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    style: AudioVizStyle,
    w: f32,
    h: f32,
    bars: u32,
    fill: &Fill,
    mirror: bool,
    gain: f32,
    t: f32,
    scene_audio: Option<&AudioBuffer>,
    opacity: f32,
    blend: BlendMode,
) {
    if w <= 8.0 || h <= 8.0 || opacity <= 1e-4 {
        return;
    }
    let scale = xform.approx_scale();
    let sw = w * scale;
    let sh = h * scale;
    let (cx, cy) = xform.transform_point(0.0, 0.0);
    let n = (bars as usize).clamp(4, 128);

    match style {
        AudioVizStyle::Bars => {
            let energies = match scene_audio {
                Some(buf) => buf.spectrum_bands_at(t, n, gain),
                None => (0..n)
                    .map(|i| {
                        let u = i as f32 / n as f32;
                        (0.25 + 0.55 * (t * 5.0 + u * 6.0).sin().abs()).clamp(0.08, 1.0)
                    })
                    .collect(),
            };
            let left = cx - sw * 0.5;
            let slot_w = sw / n as f32;
            let bar_w = (slot_w * 0.62).max(2.0);
            let bar_r = (bar_w * 0.5).min(12.0);
            for (i, &e) in energies.iter().enumerate() {
                let u = (i as f32 + 0.5) / n as f32;
                let col_lin = fill.sample_uv(u, 0.5);
                let col_srgb = col_lin.to_srgb_u8();
                let bar_fill = Fill::solid(col_srgb);
                let bx = left + (i as f32 + 0.5) * slot_w;
                let bh = (e * sh * 0.92).max(bar_w);
                let by = if mirror { cy } else { cy + sh * 0.5 - bh * 0.5 };
                draw_rounded_rect_direct(fb, bx, by, bar_w, bh, bar_r, &bar_fill, None, opacity, blend);
            }
        }
        AudioVizStyle::Wave => {
            let pts = match scene_audio {
                Some(buf) => buf.waveform_at(t, n.max(32), gain),
                None => (0..n.max(32))
                    .map(|i| {
                        let u = i as f32 / n.max(32) as f32;
                        (u * std::f32::consts::TAU * 3.0 + t * 8.0).sin() * 0.5
                    })
                    .collect(),
            };
            let left = cx - sw * 0.5;
            let step = sw / (pts.len().saturating_sub(1).max(1)) as f32;
            let amp = sh * 0.44;
            for i in 0..(pts.len().saturating_sub(1)) {
                let u = i as f32 / pts.len().max(1) as f32;
                let col = fill.sample_uv(u, 0.5).to_srgb_u8();
                let x0 = left + i as f32 * step;
                let y0 = cy - pts[i] * amp;
                let x1 = left + (i + 1) as f32 * step;
                let y1 = cy - pts[i + 1] * amp;
                // Soft wide halo + crisp core stroke
                let halo_col = Rgba8::new(col.r, col.g, col.b, (col.a as f32 * 0.28) as u8);
                draw_line(
                    fb,
                    x0,
                    y0,
                    x1,
                    y1,
                    Stroke {
                        color: halo_col,
                        width: (10.0 * scale).max(4.0),
                    },
                    opacity,
                    BlendMode::Screen,
                );
                draw_line(
                    fb,
                    x0,
                    y0,
                    x1,
                    y1,
                    Stroke {
                        color: col,
                        width: (3.2 * scale).max(1.5),
                    },
                    opacity,
                    blend,
                );
            }
        }
        AudioVizStyle::Ring => {
            let half_n = (n / 2).max(4);
            let half_e = match scene_audio {
                Some(buf) => buf.spectrum_bands_at(t, half_n, gain),
                None => (0..half_n)
                    .map(|i| 0.25 + 0.55 * (t * 4.5 + i as f32 * 0.4).sin().abs())
                    .collect(),
            };
            // Mirror symmetrically around 360° circle for balanced Apple Music / Siri radial halo
            let energies: Vec<f32> = (0..n)
                .map(|i| {
                    let idx = if i < half_n {
                        i
                    } else {
                        (n - 1 - i).min(half_n - 1)
                    };
                    half_e[idx]
                })
                .collect();
            let base_r = sw.min(sh) * 0.28;
            let max_ext = sw.min(sh) * 0.20;
            let stroke_w = ((std::f32::consts::TAU * base_r / n as f32) * 0.52).clamp(2.5, 14.0);
            for (i, &e) in energies.iter().enumerate() {
                let u = i as f32 / n as f32;
                let ang = -std::f32::consts::FRAC_PI_2 + u * std::f32::consts::TAU;
                let (sa, ca) = ang.sin_cos();
                let ext = (e * max_ext).max(4.0);
                let r0 = if mirror { base_r - ext * 0.35 } else { base_r };
                let r1 = base_r + ext;
                let col = fill.sample_uv(u, 0.5).to_srgb_u8();
                draw_line(
                    fb,
                    cx + ca * r0,
                    cy + sa * r0,
                    cx + ca * r1,
                    cy + sa * r1,
                    Stroke {
                        color: col,
                        width: stroke_w,
                    },
                    opacity,
                    blend,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_grid_layer(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    style: GridStyle,
    w: f32,
    h: f32,
    spacing: f32,
    thickness: f32,
    color: Rgba8,
    fade: f32,
    scroll_x: f32,
    scroll_y: f32,
    t: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let Some(inv) = xform.inverse() else { return };
    let hw = (w * 0.5).max(1.0);
    let hh = (h * 0.5).max(1.0);
    let (bx0, by0, bx1, by1) = xform.transform_aabb(-hw, -hh, hw, hh);
    let x0 = (bx0.floor() as i32).max(0);
    let y0 = (by0.floor() as i32).max(0);
    let x1 = (bx1.ceil() as i32).min(fb.width as i32 - 1);
    let y1 = (by1.ceil() as i32).min(fb.height as i32 - 1);
    let sp = spacing.max(4.0);
    let thick = thickness.max(0.4);
    let base_col = color.to_linear();
    let smoothstep = |e0: f32, e1: f32, x: f32| -> f32 {
        let u = ((x - e0) / (e1 - e0).max(1e-5)).clamp(0.0, 1.0);
        u * u * (3.0 - 2.0 * u)
    };

    for py in y0..=y1 {
        let fpy = py as f32 + 0.5;
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, fpy);
            if lx.abs() > hw || ly.abs() > hh {
                continue;
            }
            let nu = lx / hw;
            let nv = ly / hh;
            let mut accent = 1.0f32;
            let cov = match style {
                GridStyle::Dots => {
                    let gx = lx + scroll_x * t;
                    let gy = ly + scroll_y * t;
                    let fx = gx - (gx / sp).round() * sp;
                    let fy = gy - (gy / sp).round() * sp;
                    let dist = (fx * fx + fy * fy).sqrt();
                    (0.5 - (dist - thick)).clamp(0.0, 1.0)
                }
                GridStyle::Lines => {
                    let gx = lx + scroll_x * t;
                    let gy = ly + scroll_y * t;
                    let ix = (gx / sp).round() as i32;
                    let iy = (gy / sp).round() as i32;
                    let dx = (gx - ix as f32 * sp).abs();
                    let dy = (gy - iy as f32 * sp).abs();
                    let cx = (0.5 - (dx - thick * 0.5)).clamp(0.0, 1.0);
                    let cy = (0.5 - (dy - thick * 0.5)).clamp(0.0, 1.0);
                    if (cx >= cy && ix % 4 == 0) || (cy > cx && iy % 4 == 0) {
                        accent = 1.85;
                    }
                    cx.max(cy)
                }
                GridStyle::Perspective => {
                    let depth_y = (nv + 0.25) / 1.25;
                    if depth_y <= 0.015 {
                        continue;
                    }
                    let z = 1.0 / depth_y;
                    let wx = nu * z * 4.5 + scroll_x * t * 0.02;
                    let wz = z * 2.2 + scroll_y * t * 0.05;
                    let fx = (wx - wx.round()).abs();
                    let fz = (wz - wz.round()).abs();
                    let lw_x = (thick * 0.008 * z).clamp(0.006, 0.14);
                    let lw_z = (thick * 0.010 * z).clamp(0.008, 0.16);
                    let cx = (1.0 - fx / lw_x).clamp(0.0, 1.0);
                    let cz = (1.0 - fz / lw_z).clamp(0.0, 1.0);
                    cx.max(cz) * smoothstep(0.015, 0.28, depth_y)
                }
            };
            let rad_d = (nu * nu + nv * nv).sqrt();
            let mask = 1.0 + ((1.0 - smoothstep(0.35, 1.05, rad_d)) - 1.0) * fade;
            let a = (cov * mask * opacity * accent).clamp(0.0, 1.0);
            if a > 1e-4 {
                fb.blend_pixel(px, py, base_col.scale_alpha(a), blend);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_mesh_gradient_layer(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    w: f32,
    h: f32,
    colors: [Rgba8; 4],
    speed: f32,
    scale: f32,
    seed: f32,
    t: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let Some(inv) = xform.inverse() else { return };
    let hw = (w * 0.5).max(1.0);
    let hh = (h * 0.5).max(1.0);
    let (bx0, by0, bx1, by1) = xform.transform_aabb(-hw, -hh, hw, hh);
    let x0 = (bx0.floor() as i32).max(0);
    let y0 = (by0.floor() as i32).max(0);
    let x1 = (bx1.ceil() as i32).min(fb.width as i32 - 1);
    let y1 = (by1.ceil() as i32).min(fb.height as i32 - 1);
    let c0 = colors[0].to_linear_straight();
    let c1 = colors[1].to_linear_straight();
    let c2 = colors[2].to_linear_straight();
    let c3 = colors[3].to_linear_straight();
    let time = t * speed;
    let sc = scale.max(0.2);

    let a0 = (-0.55 + 0.28 * (time * 0.7 + seed).sin(), -0.45 + 0.24 * (time * 0.6).cos());
    let a1 = (0.55 + 0.26 * (time * 0.65 + seed * 2.0).cos(), -0.40 + 0.28 * (time * 0.55).sin());
    let a2 = (-0.45 + 0.30 * (time * 0.55 + seed * 3.0).cos(), 0.50 + 0.22 * (time * 0.75).sin());
    let a3 = (0.50 + 0.25 * (time * 0.6 + seed * 4.0).sin(), 0.45 + 0.25 * (time * 0.5).cos());

    for py in y0..=y1 {
        let fpy = py as f32 + 0.5;
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, fpy);
            if lx.abs() > hw || ly.abs() > hh {
                continue;
            }
            let ux = (lx / hw) * sc;
            let uy = (ly / hh) * sc;
            let wx = 0.22 * (uy * 2.1 + time * 0.9 + seed).sin() + 0.12 * (ux * 1.7 - time * 0.7).cos();
            let wy = 0.22 * (ux * 1.9 - time * 0.8 + seed * 1.7).cos() + 0.12 * (uy * 2.3 + time * 0.6).sin();
            let gx = ux + wx;
            let gy = uy + wy;

            let d0 = (gx - a0.0) * (gx - a0.0) + (gy - a0.1) * (gy - a0.1);
            let d1 = (gx - a1.0) * (gx - a1.0) + (gy - a1.1) * (gy - a1.1);
            let d2 = (gx - a2.0) * (gx - a2.0) + (gy - a2.1) * (gy - a2.1);
            let d3 = (gx - a3.0) * (gx - a3.0) + (gy - a3.1) * (gy - a3.1);
            let w0 = (-1.55 * d0).exp();
            let w1 = (-1.55 * d1).exp();
            let w2 = (-1.55 * d2).exp();
            let w3 = (-1.55 * d3).exp();
            let inv_sum = 1.0 / (w0 + w1 + w2 + w3).max(1e-5);
            let sr = (c0[0] * w0 + c1[0] * w1 + c2[0] * w2 + c3[0] * w3) * inv_sum;
            let sg = (c0[1] * w0 + c1[1] * w1 + c2[1] * w2 + c3[1] * w3) * inv_sum;
            let sb = (c0[2] * w0 + c1[2] * w1 + c2[2] * w2 + c3[2] * w3) * inv_sum;
            let sa = (c0[3] * w0 + c1[3] * w1 + c2[3] * w2 + c3[3] * w3) * inv_sum * opacity;
            if sa > 1e-4 {
                fb.blend_pixel(px, py, LinearRgba::new(sr * sa, sg * sa, sb * sa, sa), blend);
            }
        }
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
    // Quarter-res frosted glass blur (64x fewer ALU ops & 16x less RAM, matches GPU shader!)
    let qw = rw.div_ceil(4).max(1);
    let qh = rh.div_ceil(4).max(1);
    let mut patch = FrameBuffer::new(qw, qh);
    let fb_w = fb.width as usize;
    for qy in 0..qh as usize {
        let by = qy * 4;
        for qx in 0..qw as usize {
            let bx = qx * 4;
            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;
            let mut sa = 0.0f32;
            let mut cnt = 0.0f32;
            for dy in 0..4usize {
                let py = by + dy;
                if py >= rh as usize {
                    break;
                }
                let src_row = &fb.pixels[(y0 as usize + py) * fb_w..];
                for dx in 0..4usize {
                    let px = bx + dx;
                    if px >= rw as usize {
                        break;
                    }
                    let c = src_row[x0 as usize + px];
                    sr += c.r;
                    sg += c.g;
                    sb += c.b;
                    sa += c.a;
                    cnt += 1.0;
                }
            }
            if cnt > 0.0 {
                let inv_c = 1.0 / cnt;
                patch.pixels[qy * qw as usize + qx] =
                    kyne_core::LinearRgba::new(sr * inv_c, sg * inv_c, sb * inv_c, sa * inv_c);
            }
        }
    }
    blur_framebuffer(&mut patch, (blur_radius * 0.30).clamp(1.25, 16.0));

    let r = radius.clamp(0.0, hw.min(hh));
    let px_scale = xform.approx_scale();
    let inv_rw = 1.0 / rw.max(1) as f32;
    let inv_rh = 1.0 / rh.max(1) as f32;
    for py in y0..=y1 {
        let v = ((py - y0) as f32 + 0.5) * inv_rh;
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, py as f32 + 0.5);
            let d = sd_rounded_box(lx, ly, hw, hh, r) * px_scale;
            let cov = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if cov > 1e-3 {
                let u = ((px - x0) as f32 + 0.5) * inv_rw;
                let blurred = patch.sample_bilinear(u, v);
                let d_idx = (py as usize) * fb_w + (px as usize);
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
pub fn draw_rounded_rect_direct(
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
    draw_rounded_rect_xform(
        fb,
        Affine2D::translate(cx, cy),
        w,
        h,
        radius,
        fill,
        stroke,
        opacity,
        blend,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_line_direct(
    fb: &mut FrameBuffer,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    stroke: Stroke,
    opacity: f32,
    blend: BlendMode,
) {
    draw_line(fb, x1, y1, x2, y2, stroke, opacity, blend);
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
        let is_simple_axis = inv.b.abs() < 1e-6 && inv.c.abs() < 1e-6 && stroke_lin.is_none();
        if is_simple_axis {
            let ly = inv.d * fpy + inv.ty;
            let v = ((ly + hh) * inv_h).clamp(0.0, 1.0);
            let inner_y = ly.abs() <= hh - r - 1.0;
            for px in x0..=x1 {
                let lx = inv.a * (px as f32 + 0.5) + inv.tx;
                let fill_cov = if inner_y && lx.abs() <= hw - r - 1.0 {
                    opacity
                } else {
                    let d = sd_rounded_box(lx, ly, hw, hh, r) * px_scale;
                    (0.5 - d).clamp(0.0, 1.0) * opacity
                };
                if fill_cov > 1e-4 {
                    let u = ((lx + hw) * inv_w).clamp(0.0, 1.0);
                    let col = fill.sample_uv(u, v).scale_alpha(fill_cov);
                    fb.blend_pixel(px, py, col, blend);
                }
            }
            continue;
        }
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

#[allow(clippy::too_many_arguments)]
pub fn blit_mask_with_fill(
    fb: &mut FrameBuffer,
    mask: &CoverageMask,
    dst_x: i32,
    dst_y: i32,
    fill: &Fill,
    grad_min_x: f32,
    grad_min_y: f32,
    grad_w: f32,
    grad_h: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let inv_w = 1.0 / grad_w.max(1.0);
    let inv_h = 1.0 / grad_h.max(1.0);
    let mw = mask.width as usize;
    let mh = mask.height as usize;

    for my in 0..mh {
        let py = dst_y + my as i32;
        if py < 0 || py >= fb.height as i32 {
            continue;
        }
        let v = ((py as f32 + 0.5 - grad_min_y) * inv_h).clamp(0.0, 1.0);
        let row = &mask.alpha[my * mw..(my + 1) * mw];
        for (mx, &a) in row.iter().enumerate() {
            if a <= 1e-4 {
                continue;
            }
            let px = dst_x + mx as i32;
            if px < 0 || px >= fb.width as i32 {
                continue;
            }
            // Subtle optical stem-contrast compensation (eliminates thin dark-mode washout).
            let optical_a = a.powf(0.90);
            let cov = optical_a * opacity;
            let u = ((px as f32 + 0.5 - grad_min_x) * inv_w).clamp(0.0, 1.0);
            let col = fill.sample_uv(u, v).scale_alpha(cov);
            fb.blend_pixel(px, py, col, blend);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_layer(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    content: &str,
    style: &TextStyle<'_>,
    fill: &Fill,
    shadow: Option<Shadow>,
    glow: Option<Shadow>,
    blur: f32,
    reveal: f32,
    stagger: TextStagger,
    karaoke: f32,
    highlight: Option<&Fill>,
    active_pill: Option<Rgba8>,
    opacity: f32,
    blend: BlendMode,
) {
    if content.is_empty() || reveal <= 1e-4 {
        return;
    }

    // Check if transform is pure translation (or uniform scale without rotation) for ultra-sharp fast path.
    let is_axis_aligned = xform.b.abs() < 1e-4 && xform.c.abs() < 1e-4 && xform.a > 0.0 && xform.d > 0.0;
    let uniform_scale = (xform.a - xform.d).abs() < 1e-3;

    if is_axis_aligned && uniform_scale && blur <= 0.5 {
        let scale = xform.a;
        let eff_size = style.size * scale;
        let scaled_style = TextStyle {
            size: eff_size,
            weight: style.weight,
            align: style.align,
            tracking: style.tracking * scale,
            line_height: style.line_height,
            max_width: style.max_width.map(|w| w * scale),
            font_path: style.font_path,
            mono: style.mono,
            tabular: style.tabular,
        };
        let layout = layout_text(content, &scaled_style, true);
        let word_map = compute_word_indices(&layout.glyphs);
        let total_words = word_map.iter().copied().max().unwrap_or(0) + 1;
        let grad_min_x = xform.tx + layout.min_x;
        let grad_min_y = xform.ty + layout.min_y;
        let grad_w = (layout.max_x - layout.min_x).max(1.0);
        let grad_h = (layout.max_y - layout.min_y).max(1.0);
        let total_chars = layout.total_chars.max(1) as f32;
        let pill_word_idx = if karaoke > 1e-4 && active_pill.is_some() {
            Some(((karaoke * total_words as f32).floor() as usize).min(total_words.saturating_sub(1)))
        } else {
            None
        };

        let glyph_kinematics = |idx: usize, g: &kyne_vector::PositionedGlyph| -> (f32, f32, Option<i32>, bool) {
            let (unit_idx, unit_total) = match stagger {
                TextStagger::Word => (word_map.get(idx).copied().unwrap_or(0), total_words.max(1) as f32),
                _ => (g.char_index, total_chars),
            };
            let (rev_alpha, rise_dy) = kinetic_reveal(unit_idx, unit_total, reveal, stagger, eff_size);
            let clip_bottom = if stagger == TextStagger::Mask {
                Some((xform.ty + g.baseline_y + eff_size * 0.24).round() as i32)
            } else {
                None
            };
            let mut k_active = false;
            let mut k_pop_dy = 0.0f32;
            let w_idx = word_map.get(idx).copied().unwrap_or(0);
            if let Some(target_w) = pill_word_idx {
                if w_idx == target_w {
                    k_active = true;
                    let w_pos = target_w as f32 / total_words.max(1) as f32;
                    let w_step = 1.0 / total_words.max(1) as f32;
                    let local_k = ((karaoke - w_pos) / w_step.max(0.05)).clamp(0.0, 1.0);
                    k_pop_dy = -(local_k * std::f32::consts::PI).sin() * (eff_size * 0.06);
                }
            } else if karaoke > 1e-4 && highlight.is_some() {
                let w_pos = w_idx as f32 / total_words.max(1) as f32;
                let w_step = 1.0 / total_words.max(1) as f32;
                if karaoke >= w_pos + w_step * 0.15 {
                    k_active = true;
                    let local_k = ((karaoke - w_pos) / w_step.max(0.05)).clamp(0.0, 1.0);
                    if local_k < 1.0 {
                        k_pop_dy = -(local_k * std::f32::consts::PI).sin() * (eff_size * 0.09);
                    }
                }
            }
            (rev_alpha, rise_dy + k_pop_dy, clip_bottom, k_active)
        };

        // Optional crisp drop shadow (skip active pill word so pill text stays razor-clean)
        if let Some(sh) = shadow {
            let sh_fill = Fill::solid(sh.color);
            if sh.blur > 0.8 {
                let mut sh_buf = FrameBuffer::new(fb.width, fb.height);
                for (gi, g) in layout.glyphs.iter().enumerate() {
                    let (rev_alpha, dy_off, clip_bot, k_active) = glyph_kinematics(gi, g);
                    if rev_alpha <= 1e-4 || (pill_word_idx.is_some() && k_active) {
                        continue;
                    }
                    if let Some(ref mask) = g.mask {
                        let dx = (xform.tx + g.x + sh.dx).floor() as i32 + mask.x;
                        let dy = (xform.ty + g.baseline_y + dy_off + sh.dy).round() as i32 + mask.y;
                        blit_mask_clipped(
                            &mut sh_buf,
                            mask,
                            dx,
                            dy,
                            clip_bot,
                            &sh_fill,
                            grad_min_x,
                            grad_min_y,
                            grad_w,
                            grad_h,
                            opacity * rev_alpha,
                            BlendMode::Normal,
                        );
                    }
                }
                blur_framebuffer(&mut sh_buf, sh.blur);
                composite_over(fb, &sh_buf, BlendMode::Normal);
            } else {
                for (gi, g) in layout.glyphs.iter().enumerate() {
                    let (rev_alpha, dy_off, clip_bot, k_active) = glyph_kinematics(gi, g);
                    if rev_alpha <= 1e-4 || (pill_word_idx.is_some() && k_active) {
                        continue;
                    }
                    if let Some(ref mask) = g.mask {
                        let dx = (xform.tx + g.x + sh.dx).floor() as i32 + mask.x;
                        let dy = (xform.ty + g.baseline_y + dy_off + sh.dy).round() as i32 + mask.y;
                        blit_mask_clipped(
                            fb,
                            mask,
                            dx,
                            dy,
                            clip_bot,
                            &sh_fill,
                            grad_min_x,
                            grad_min_y,
                            grad_w,
                            grad_h,
                            opacity * rev_alpha,
                            BlendMode::Normal,
                        );
                    }
                }
            }
        }

        // Optional viral TikTok/Reels active-word rounded accent highlight pill!
        if let (Some(pill_col), Some(target_w)) = (active_pill, pill_word_idx) {
            draw_active_word_pill(
                fb,
                &layout.glyphs,
                &word_map,
                target_w,
                xform.tx,
                xform.ty,
                eff_size,
                &glyph_kinematics,
                pill_col,
                opacity,
                blend,
            );
        }

        // Optional additive optical neon text glow (on karaoke lines, glow tracks highlighted words!)
        if let Some(gl) = glow {
            let gl_fill = Fill::solid(gl.color);
            let mut gl_buf = FrameBuffer::new(fb.width, fb.height);
            for (gi, g) in layout.glyphs.iter().enumerate() {
                let (rev_alpha, dy_off, clip_bot, k_active) = glyph_kinematics(gi, g);
                if rev_alpha <= 1e-4 || (karaoke > 1e-4 && highlight.is_some() && !k_active) {
                    continue;
                }
                if let Some(ref mask) = g.mask {
                    let dx = (xform.tx + g.x).floor() as i32 + mask.x;
                    let dy = (xform.ty + g.baseline_y + dy_off).round() as i32 + mask.y;
                    blit_mask_clipped(
                        &mut gl_buf,
                        mask,
                        dx,
                        dy,
                        clip_bot,
                        &gl_fill,
                        grad_min_x,
                        grad_min_y,
                        grad_w,
                        grad_h,
                        opacity * rev_alpha,
                        BlendMode::Normal,
                    );
                }
            }
            blur_framebuffer(&mut gl_buf, gl.blur.max(1.5));
            composite_over(fb, &gl_buf, BlendMode::Screen);
        }

        for (gi, g) in layout.glyphs.iter().enumerate() {
            let (rev_alpha, dy_off, clip_bot, k_active) = glyph_kinematics(gi, g);
            if rev_alpha <= 1e-4 {
                continue;
            }
            let active_fill = if k_active { highlight.unwrap_or(fill) } else { fill };
            if let Some(ref mask) = g.mask {
                let dx = (xform.tx + g.x).floor() as i32 + mask.x;
                let dy = (xform.ty + g.baseline_y + dy_off).round() as i32 + mask.y;
                blit_mask_clipped(
                    fb,
                    mask,
                    dx,
                    dy,
                    clip_bot,
                    active_fill,
                    grad_min_x,
                    grad_min_y,
                    grad_w,
                    grad_h,
                    opacity * rev_alpha,
                    blend,
                );
            }
        }
    } else {
        // General path: render into local buffer, optionally blur, then affine-sample into fb.
        let layout = layout_text(content, style, true);
        let word_map = compute_word_indices(&layout.glyphs);
        let total_words = word_map.iter().copied().max().unwrap_or(0) + 1;
        let pill_word_idx = if karaoke > 1e-4 && active_pill.is_some() {
            Some(((karaoke * total_words as f32).floor() as usize).min(total_words.saturating_sub(1)))
        } else {
            None
        };
        let pad = (blur * 2.0 + style.size * 0.9 + 16.0).ceil() as i32;
        let lx0 = layout.min_x.floor() as i32 - pad;
        let ly0 = layout.min_y.floor() as i32 - pad;
        let lw = ((layout.max_x.ceil() as i32 + pad) - lx0).clamp(1, 4096) as u32;
        let lh = ((layout.max_y.ceil() as i32 + pad) - ly0).clamp(1, 4096) as u32;
        let mut local_fb = FrameBuffer::new(lw, lh);
        let total_chars = layout.total_chars.max(1) as f32;
        let grad_w = (layout.max_x - layout.min_x).max(1.0);
        let grad_h = (layout.max_y - layout.min_y).max(1.0);
        if let (Some(pill_col), Some(target_w)) = (active_pill, pill_word_idx) {
            let local_kin = |idx: usize, g: &kyne_vector::PositionedGlyph| -> (f32, f32, Option<i32>, bool) {
                let (unit_idx, unit_total) = match stagger {
                    TextStagger::Word => (word_map.get(idx).copied().unwrap_or(0), total_words.max(1) as f32),
                    _ => (g.char_index, total_chars),
                };
                let (a, dy) = kinetic_reveal(unit_idx, unit_total, reveal, stagger, style.size);
                (a, dy, None, word_map.get(idx).copied().unwrap_or(0) == target_w)
            };
            draw_active_word_pill(
                &mut local_fb,
                &layout.glyphs,
                &word_map,
                target_w,
                -(lx0 as f32),
                -(ly0 as f32),
                style.size,
                &local_kin,
                pill_col,
                1.0,
                BlendMode::Normal,
            );
        }
        for (gi, g) in layout.glyphs.iter().enumerate() {
            let (unit_idx, unit_total) = match stagger {
                TextStagger::Word => (word_map.get(gi).copied().unwrap_or(0), total_words.max(1) as f32),
                _ => (g.char_index, total_chars),
            };
            let (rev_alpha, dy_off) = kinetic_reveal(unit_idx, unit_total, reveal, stagger, style.size);
            if rev_alpha <= 1e-4 {
                continue;
            }
            let w_idx = word_map.get(gi).copied().unwrap_or(0);
            let is_hl = if let Some(target_w) = pill_word_idx {
                w_idx == target_w
            } else {
                karaoke > 1e-4 && karaoke >= (w_idx as f32 / total_words.max(1) as f32) + 0.02
            };
            let active_fill = if is_hl {
                highlight.unwrap_or(fill)
            } else {
                fill
            };
            if let Some(ref mask) = g.mask {
                let dx = g.x.floor() as i32 + mask.x - lx0;
                let dy = (g.baseline_y + dy_off).round() as i32 + mask.y - ly0;
                blit_mask_with_fill(
                    &mut local_fb,
                    mask,
                    dx,
                    dy,
                    active_fill,
                    layout.min_x - lx0 as f32,
                    layout.min_y - ly0 as f32,
                    grad_w,
                    grad_h,
                    rev_alpha,
                    BlendMode::Normal,
                );
            }
        }
        if blur > 0.5 {
            blur_framebuffer(&mut local_fb, blur);
        }
        blit_framebuffer_xform(fb, &local_fb, xform, lx0 as f32, ly0 as f32, opacity, blend);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_active_word_pill<F>(
    fb: &mut FrameBuffer,
    glyphs: &[kyne_vector::PositionedGlyph],
    word_map: &[usize],
    target_word: usize,
    origin_x: f32,
    origin_y: f32,
    eff_size: f32,
    kinematics: &F,
    pill_color: Rgba8,
    opacity: f32,
    blend: BlendMode,
) where
    F: Fn(usize, &kyne_vector::PositionedGlyph) -> (f32, f32, Option<i32>, bool),
{
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut max_alpha = 0.0f32;

    for (gi, g) in glyphs.iter().enumerate() {
        if g.ch.is_whitespace() || word_map.get(gi).copied().unwrap_or(usize::MAX) != target_word {
            continue;
        }
        let (rev_alpha, dy_off, _, _) = kinematics(gi, g);
        if rev_alpha <= 1e-4 {
            continue;
        }
        max_alpha = max_alpha.max(rev_alpha);
        let base_y = origin_y + g.baseline_y + dy_off;
        if let Some(ref mask) = g.mask {
            let gx0 = origin_x + g.x + mask.x as f32;
            let gx1 = gx0 + mask.width as f32;
            let gy0 = (base_y + mask.y as f32).min(base_y - eff_size * 0.78);
            let gy1 = (base_y + mask.y as f32 + mask.height as f32).max(base_y + eff_size * 0.22);
            min_x = min_x.min(gx0);
            max_x = max_x.max(gx1);
            min_y = min_y.min(gy0);
            max_y = max_y.max(gy1);
        }
    }

    if !min_x.is_finite() || max_x <= min_x || max_alpha <= 1e-4 {
        return;
    }

    let pad_x = (eff_size * 0.22).max(6.0);
    let pad_y = (eff_size * 0.12).max(4.0);
    let px0 = min_x - pad_x;
    let px1 = max_x + pad_x;
    let py0 = min_y - pad_y;
    let py1 = max_y + pad_y;
    let cx = 0.5 * (px0 + px1);
    let cy = 0.5 * (py0 + py1);
    let hw = 0.5 * (px1 - px0);
    let hh = 0.5 * (py1 - py0);
    let radius = (eff_size * 0.24).min(hh).min(hw);

    let ix0 = ((px0 - 2.0).floor() as i32).max(0) as usize;
    let iy0 = ((py0 - 2.0).floor() as i32).max(0) as usize;
    let ix1 = ((px1 + 2.0).ceil() as i32).min(fb.width as i32).max(0) as usize;
    let iy1 = ((py1 + 2.0).ceil() as i32).min(fb.height as i32).max(0) as usize;
    if ix1 <= ix0 || iy1 <= iy0 {
        return;
    }

    let col = pill_color.to_linear();
    let eff_op = (opacity * max_alpha).clamp(0.0, 1.0);
    let w_usize = fb.width as usize;

    for y in iy0..iy1 {
        let py = y as f32 + 0.5 - cy;
        let row_off = y * w_usize;
        for x in ix0..ix1 {
            let px = x as f32 + 0.5 - cx;
            let d = sd_rounded_box(px, py, hw, hh, radius);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 1e-4 {
                let src = col.scale_alpha(cov * eff_op);
                let idx = row_off + x;
                fb.pixels[idx] = src.blend_over(fb.pixels[idx], blend);
            }
        }
    }
}

fn compute_word_indices(glyphs: &[kyne_vector::PositionedGlyph]) -> Vec<usize> {
    let mut out = Vec::with_capacity(glyphs.len());
    let mut next_word = 0usize;
    let mut cur_word = 0usize;
    let mut in_latin_word = false;
    let mut cjk_in_group = 0usize;
    for g in glyphs {
        if g.ch.is_whitespace() {
            in_latin_word = false;
            cjk_in_group = 0;
            out.push(cur_word);
        } else if kyne_vector::is_cjk_char(g.ch) {
            in_latin_word = false;
            if cjk_in_group == 0 || cjk_in_group >= 2 {
                cur_word = next_word;
                next_word += 1;
                cjk_in_group = 1;
            } else {
                cjk_in_group += 1;
            }
            out.push(cur_word);
        } else {
            cjk_in_group = 0;
            if !in_latin_word {
                cur_word = next_word;
                next_word += 1;
                in_latin_word = true;
            }
            out.push(cur_word);
        }
    }
    out
}

#[inline]
fn kinetic_reveal(
    unit_idx: usize,
    total_units: f32,
    reveal: f32,
    stagger: TextStagger,
    size_px: f32,
) -> (f32, f32) {
    if reveal >= 0.999 {
        return (1.0, 0.0);
    }
    if stagger == TextStagger::None {
        return (glyph_reveal_alpha(unit_idx, total_units, reveal), 0.0);
    }
    let frac = unit_idx as f32 / total_units.max(1.0);
    let span = (2.4 / total_units.max(1.0)).clamp(0.18, 0.48);
    let p = ((reveal * (1.0 + span) - frac) / span).clamp(0.0, 1.0);
    if p <= 1e-4 {
        return (0.0, size_px * 0.85);
    }
    // Apple Keynote / Linear cubic-out spring settle
    let inv = 1.0 - p;
    let ease = 1.0 - inv * inv * inv;
    let lift = match stagger {
        TextStagger::Mask => (1.0 - ease) * (size_px * 0.92),
        _ => (1.0 - ease) * (size_px * 0.42),
    };
    let alpha = match stagger {
        TextStagger::Mask => (p * 3.0).clamp(0.0, 1.0),
        _ => ease,
    };
    (alpha, lift)
}

#[allow(clippy::too_many_arguments)]
fn blit_mask_clipped(
    fb: &mut FrameBuffer,
    mask: &CoverageMask,
    dst_x: i32,
    dst_y: i32,
    clip_bottom_y: Option<i32>,
    fill: &Fill,
    grad_min_x: f32,
    grad_min_y: f32,
    grad_w: f32,
    grad_h: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let Some(max_py) = clip_bottom_y else {
        blit_mask_with_fill(
            fb, mask, dst_x, dst_y, fill, grad_min_x, grad_min_y, grad_w, grad_h, opacity, blend,
        );
        return;
    };
    let inv_w = 1.0 / grad_w.max(1.0);
    let inv_h = 1.0 / grad_h.max(1.0);
    let mw = mask.width as usize;
    let mh = mask.height as usize;
    for my in 0..mh {
        let py = dst_y + my as i32;
        if py < 0 || py >= fb.height as i32 || py > max_py {
            continue;
        }
        let v = ((py as f32 + 0.5 - grad_min_y) * inv_h).clamp(0.0, 1.0);
        let row = &mask.alpha[my * mw..(my + 1) * mw];
        for (mx, &a) in row.iter().enumerate() {
            if a <= 1e-4 {
                continue;
            }
            let px = dst_x + mx as i32;
            if px < 0 || px >= fb.width as i32 {
                continue;
            }
            let u = ((px as f32 + 0.5 - grad_min_x) * inv_w).clamp(0.0, 1.0);
            let optical = if a > 0.01 && a < 0.99 { a.powf(0.90) } else { a };
            let col = fill.sample_uv(u, v).scale_alpha(optical * opacity);
            fb.blend_pixel(px, py, col, blend);
        }
    }
}

#[inline]
fn glyph_reveal_alpha(char_index: usize, total_chars: f32, reveal: f32) -> f32 {
    if reveal >= 0.999 {
        return 1.0;
    }
    let pos = char_index as f32 / total_chars;
    let window = (1.5 / total_chars).max(0.05);
    ((reveal - pos) / window).clamp(0.0, 1.0)
}

/// Affine-transform and bilinear-composite a local `src` framebuffer whose top-left is at `(origin_x, origin_y)`.
pub fn blit_framebuffer_xform(
    fb: &mut FrameBuffer,
    src: &FrameBuffer,
    xform: Affine2D,
    origin_x: f32,
    origin_y: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let Some(inv) = xform.inverse() else { return };
    let (bx0, by0, bx1, by1) = xform.transform_aabb(
        origin_x,
        origin_y,
        origin_x + src.width as f32,
        origin_y + src.height as f32,
    );
    let x0 = (bx0.floor() as i32).max(0);
    let y0 = (by0.floor() as i32).max(0);
    let x1 = (bx1.ceil() as i32).min(fb.width as i32 - 1);
    let y1 = (by1.ceil() as i32).min(fb.height as i32 - 1);
    let inv_w = 1.0 / src.width.max(1) as f32;
    let inv_h = 1.0 / src.height.max(1) as f32;

    for py in y0..=y1 {
        let fpy = py as f32 + 0.5;
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, fpy);
            let sx = lx - origin_x;
            let sy = ly - origin_y;
            if sx >= 0.0 && sy >= 0.0 && sx < src.width as f32 && sy < src.height as f32 {
                let c = src.sample_bilinear(sx * inv_w, sy * inv_h).scale_alpha(opacity);
                if c.a > 1e-4 {
                    fb.blend_pixel(px, py, c, blend);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_svg_layer(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    w: f32,
    h: f32,
    source: &str,
    is_path_only: bool,
    fill: Option<&Fill>,
    stroke: Option<Stroke>,
    trim_start: f32,
    trim_end: f32,
    tip_glow: bool,
    morph_to: Option<&str>,
    morph: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let mut doc = parse_svg_source(source, is_path_only, fill, stroke);
    if let Some(target_src) = morph_to
        && !target_src.trim().is_empty()
        && morph > 1e-4
    {
        let target_is_path = !target_src.trim_start().starts_with('<');
        let target_doc = parse_svg_source(target_src, target_is_path, fill, stroke);
        doc = morph_svg_documents(&doc, &target_doc, morph);
    }
    if doc.shapes.is_empty() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let sx = w / doc.view_w.max(1e-3);
    let sy = h / doc.view_h.max(1e-3);
    let scale = sx.min(sy);
    let draw_w = doc.view_w * scale;
    let draw_h = doc.view_h * scale;
    let to_local = Affine2D::translate(-draw_w * 0.5, -draw_h * 0.5)
        .concat(Affine2D::scale(scale, scale))
        .concat(Affine2D::translate(-doc.view_x, -doc.view_y));
    let world_from_svg = xform.concat(to_local);
    let (gx0, gy0, gx1, gy1) = xform.transform_aabb(-w * 0.5, -h * 0.5, w * 0.5, h * 0.5);
    let gw = (gx1 - gx0).max(1.0);
    let gh = (gy1 - gy0).max(1.0);
    let is_trimmed = trim_start > 0.001 || trim_end < 0.999;

    for shape in &doc.shapes {
        let t_path = shape.path.transformed(world_from_svg);
        let alpha = opacity * shape.opacity;
        // Fade fill smoothly only once trimmed stroke completes if trim is active
        let fill_alpha = if is_trimmed {
            alpha * ((trim_end - 0.78) / 0.22).clamp(0.0, 1.0)
        } else {
            alpha
        };
        if fill_alpha > 1e-4
            && let Some(ref f) = shape.fill
            && let Some(mask) = rasterize_path(&t_path, fb.width, fb.height, shape.fill_rule)
        {
            blit_mask_with_fill(
                fb, &mask, mask.x, mask.y, f, gx0, gy0, gw, gh, fill_alpha, blend,
            );
        }
        if let Some(st) = shape.stroke {
            let sw = (st.width * scale * xform.approx_scale()).max(0.5);
            let (outline, tip) = t_path.stroke_outline_trimmed(sw, trim_start, trim_end);
            if let Some(mask) = rasterize_path(&outline, fb.width, fb.height, FillRule::NonZero) {
                let sfill = Fill::solid(st.color);
                blit_mask_with_fill(
                    fb, &mask, mask.x, mask.y, &sfill, gx0, gy0, gw, gh, alpha, blend,
                );
            }
            // Luminous glowing leading spark at active Trim Path head!
            if tip_glow
                && is_trimmed
                && let Some((tx, ty)) = tip
            {
                let tip_r = (sw * 3.8).clamp(8.0, 38.0);
                let halo = Fill::RadialGradient {
                    stops: vec![
                        kyne_core::GradientStop {
                            offset: 0.0,
                            color: Rgba8::WHITE,
                        },
                        kyne_core::GradientStop {
                            offset: 0.35,
                            color: st.color,
                        },
                        kyne_core::GradientStop {
                            offset: 1.0,
                            color: Rgba8::new(st.color.r, st.color.g, st.color.b, 0),
                        },
                    ],
                };
                draw_rounded_rect_direct(
                    fb,
                    tx,
                    ty,
                    tip_r * 2.0,
                    tip_r * 2.0,
                    tip_r,
                    &halo,
                    None,
                    alpha,
                    BlendMode::Screen,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_image_layer(
    fb: &mut FrameBuffer,
    img: &FrameBuffer,
    xform: Affine2D,
    w: f32,
    h: f32,
    radius: f32,
    fit: FitMode,
    shadow: Option<Shadow>,
    opacity: f32,
    blend: BlendMode,
) {
    if w <= 0.0 || h <= 0.0 || img.width == 0 || img.height == 0 {
        return;
    }
    if let Some(sh) = shadow {
        draw_rounded_rect_shadow(fb, xform, w, h, radius, sh, opacity);
    }
    let Some(inv) = xform.inverse() else { return };
    let hw = w * 0.5;
    let hh = h * 0.5;
    let r = radius.clamp(0.0, hw.min(hh));
    let px_scale = xform.approx_scale();
    let (bx0, by0, bx1, by1) = xform.transform_aabb(-hw, -hh, hw, hh);
    let x0 = ((bx0 - 2.0).floor() as i32).max(0);
    let y0 = ((by0 - 2.0).floor() as i32).max(0);
    let x1 = ((bx1 + 2.0).ceil() as i32).min(fb.width as i32 - 1);
    let y1 = ((by1 + 2.0).ceil() as i32).min(fb.height as i32 - 1);

    let img_aspect = img.width as f32 / img.height as f32;
    let box_aspect = w / h;
    let (u_scale, v_scale) = match fit {
        FitMode::Stretch => (1.0, 1.0),
        FitMode::Cover => {
            if img_aspect > box_aspect {
                (box_aspect / img_aspect, 1.0)
            } else {
                (1.0, img_aspect / box_aspect)
            }
        }
        FitMode::Contain => {
            if img_aspect > box_aspect {
                (1.0, img_aspect / box_aspect)
            } else {
                (box_aspect / img_aspect, 1.0)
            }
        }
    };
    let inv_w = 1.0 / w;
    let inv_h = 1.0 / h;

    for py in y0..=y1 {
        let fpy = py as f32 + 0.5;
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, fpy);
            let cov = if r > 0.01 {
                let d = sd_rounded_box(lx, ly, hw, hh, r) * px_scale;
                (0.5 - d).clamp(0.0, 1.0)
            } else if lx.abs() <= hw && ly.abs() <= hh {
                1.0
            } else {
                0.0
            };
            if cov <= 1e-4 {
                continue;
            }
            let nu = (lx + hw) * inv_w;
            let nv = (ly + hh) * inv_h;
            let u = (nu - 0.5) * u_scale + 0.5;
            let v = (nv - 0.5) * v_scale + 0.5;
            if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                continue;
            }
            let c = img.sample_bilinear(u, v).scale_alpha(cov * opacity);
            if c.a > 1e-4 {
                fb.blend_pixel(px, py, c, blend);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_image_layer_blended(
    fb: &mut FrameBuffer,
    img0: &FrameBuffer,
    img1: &FrameBuffer,
    mix: f32,
    xform: Affine2D,
    w: f32,
    h: f32,
    radius: f32,
    fit: FitMode,
    shadow: Option<Shadow>,
    opacity: f32,
    blend: BlendMode,
) {
    if w <= 0.0 || h <= 0.0 || img0.width == 0 || img0.height == 0 {
        return;
    }
    if let Some(sh) = shadow {
        draw_rounded_rect_shadow(fb, xform, w, h, radius, sh, opacity);
    }
    let Some(inv) = xform.inverse() else { return };
    let hw = w * 0.5;
    let hh = h * 0.5;
    let r = radius.clamp(0.0, hw.min(hh));
    let px_scale = xform.approx_scale();
    let (bx0, by0, bx1, by1) = xform.transform_aabb(-hw, -hh, hw, hh);
    let x0 = ((bx0 - 2.0).floor() as i32).max(0);
    let y0 = ((by0 - 2.0).floor() as i32).max(0);
    let x1 = ((bx1 + 2.0).ceil() as i32).min(fb.width as i32 - 1);
    let y1 = ((by1 + 2.0).ceil() as i32).min(fb.height as i32 - 1);

    let img_aspect = img0.width as f32 / img0.height as f32;
    let box_aspect = w / h;
    let (u_scale, v_scale) = match fit {
        FitMode::Stretch => (1.0, 1.0),
        FitMode::Cover => {
            if img_aspect > box_aspect {
                (box_aspect / img_aspect, 1.0)
            } else {
                (1.0, img_aspect / box_aspect)
            }
        }
        FitMode::Contain => {
            if img_aspect > box_aspect {
                (1.0, img_aspect / box_aspect)
            } else {
                (box_aspect / img_aspect, 1.0)
            }
        }
    };
    let inv_w = 1.0 / w;
    let inv_h = 1.0 / h;

    for py in y0..=y1 {
        let fpy = py as f32 + 0.5;
        for px in x0..=x1 {
            let (lx, ly) = inv.transform_point(px as f32 + 0.5, fpy);
            let cov = if r > 0.01 {
                let d = sd_rounded_box(lx, ly, hw, hh, r) * px_scale;
                (0.5 - d).clamp(0.0, 1.0)
            } else if lx.abs() <= hw && ly.abs() <= hh {
                1.0
            } else {
                0.0
            };
            if cov <= 1e-4 {
                continue;
            }
            let nu = (lx + hw) * inv_w;
            let nv = (ly + hh) * inv_h;
            let u = (nu - 0.5) * u_scale + 0.5;
            let v = (nv - 0.5) * v_scale + 0.5;
            if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                continue;
            }
            let c0 = img0.sample_bilinear(u, v);
            let c1 = img1.sample_bilinear(u, v);
            let c = c0.lerp(c1, mix).scale_alpha(cov * opacity);
            if c.a > 1e-4 {
                fb.blend_pixel(px, py, c, blend);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_code_block_layer(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    code: &str,
    lang: CodeLanguage,
    title: Option<&str>,
    w: f32,
    h: f32,
    size: f32,
    radius: f32,
    bg: &Fill,
    stroke: Option<Stroke>,
    shadow: Option<Shadow>,
    type_progress: f32,
    cursor: bool,
    line_numbers: bool,
    chrome: bool,
    focus_lines: Option<&str>,
    diff: bool,
    diff_lines: Option<&str>,
    t: f32,
    opacity: f32,
    blend: BlendMode,
) {
    if w < 16.0 || h < 16.0 || opacity <= 1e-4 {
        return;
    }
    if let Some(sh) = shadow {
        draw_rounded_rect_shadow(fb, xform, w, h, radius, sh, opacity);
    }

    let lw = (w.ceil() as u32).clamp(16, 4096);
    let lh = (h.ceil() as u32).clamp(16, 4096);
    let mut local = FrameBuffer::new(lw, lh);
    let hw = w * 0.5;
    let hh = h * 0.5;
    let r = radius.clamp(0.0, hw.min(hh));

    // 1. Card background (stroke drawn last after clipping interior highlights to rounded corners!)
    draw_rounded_rect_direct(
        &mut local,
        hw,
        hh,
        w,
        h,
        r,
        bg,
        None,
        1.0,
        BlendMode::Normal,
    );

    let mono_size = size.clamp(10.0, 64.0);
    let hdr_h = if chrome {
        (mono_size * 2.05).clamp(38.0, 58.0)
    } else {
        0.0
    };

    // 2. macOS / Terminal window chrome header bar
    if chrome {
        let hdr_fill = Fill::solid(Rgba8::new(19, 30, 52, 224));
        draw_rounded_rect_direct(
            &mut local,
            hw,
            hdr_h * 0.5,
            w,
            hdr_h,
            0.0,
            &hdr_fill,
            None,
            1.0,
            BlendMode::Normal,
        );
        // Subtle 1px divider
        let div_fill = Fill::solid(Rgba8::new(255, 255, 255, 28));
        draw_rounded_rect_direct(
            &mut local,
            hw,
            hdr_h,
            w,
            1.2,
            0.0,
            &div_fill,
            None,
            1.0,
            BlendMode::Normal,
        );
        // macOS traffic-light dots
        let dot_r = (hdr_h * 0.14).clamp(4.5, 7.5);
        let dot_y = hdr_h * 0.5;
        let dot_colors = [
            Rgba8::new(255, 95, 86, 255),
            Rgba8::new(255, 189, 46, 255),
            Rgba8::new(39, 201, 63, 255),
        ];
        for (di, col) in dot_colors.iter().enumerate() {
            let dot_x = 24.0 + di as f32 * (dot_r * 3.15);
            draw_rounded_rect_direct(
                &mut local,
                dot_x,
                dot_y,
                dot_r * 2.0,
                dot_r * 2.0,
                dot_r,
                &Fill::solid(*col),
                None,
                1.0,
                BlendMode::Normal,
            );
        }

        // Title label centered in chrome bar
        let hdr_font = (mono_size * 0.68).clamp(13.0, 20.0);
        if let Some(ttl) = title
            && !ttl.is_empty()
        {
            let st = TextStyle {
                size: hdr_font,
                weight: 600,
                align: TextAlign::Center,
                tracking: 0.4,
                line_height: 1.1,
                max_width: Some((w - 220.0).max(80.0)),
                font_path: None,
                mono: true,
                tabular: true,
            };
            let lay = layout_text(ttl, &st, true);
            let ty = dot_y - (lay.min_y + lay.max_y) * 0.5;
            let tf = Fill::solid(Rgba8::new(203, 213, 225, 255));
            for g in &lay.glyphs {
                if let Some(ref mask) = g.mask {
                    let dx = (hw + g.x).floor() as i32 + mask.x;
                    let dy = (ty + g.baseline_y).round() as i32 + mask.y;
                    blit_mask_with_fill(
                        &mut local, mask, dx, dy, &tf, 0.0, 0.0, w, hdr_h, 1.0, BlendMode::Normal,
                    );
                }
            }
        }

        // Right-aligned language / diff pill badge
        let badge_txt = if diff || diff_lines.is_some() {
            format!("DIFF · {}", lang.badge_label())
        } else {
            lang.badge_label().to_string()
        };
        let b_font = (hdr_font * 0.82).clamp(11.0, 16.0);
        let bst = TextStyle {
            size: b_font,
            weight: 700,
            align: TextAlign::Left,
            tracking: 0.8,
            line_height: 1.1,
            max_width: None,
            font_path: None,
            mono: true,
            tabular: true,
        };
        let blay = layout_text(&badge_txt, &bst, true);
        let bw = (blay.max_x - blay.min_x).max(32.0) + 22.0;
        let bh = (blay.max_y - blay.min_y).max(12.0) + 10.0;
        let bcx = w - 20.0 - bw * 0.5;
        let b_fill = Fill::solid(Rgba8::new(15, 32, 56, 220));
        let b_stroke = Some(Stroke {
            color: Rgba8::new(56, 189, 248, 128),
            width: 1.0,
        });
        draw_rounded_rect_direct(
            &mut local,
            bcx,
            dot_y,
            bw,
            bh,
            bh * 0.45,
            &b_fill,
            b_stroke,
            1.0,
            BlendMode::Normal,
        );
        let btx = bcx - (blay.max_x - blay.min_x) * 0.5 - blay.min_x;
        let bty = dot_y - (blay.min_y + blay.max_y) * 0.5;
        let btf = Fill::solid(Rgba8::new(125, 211, 252, 255));
        for g in &blay.glyphs {
            if let Some(ref mask) = g.mask {
                let dx = (btx + g.x).floor() as i32 + mask.x;
                let dy = (bty + g.baseline_y).round() as i32 + mask.y;
                blit_mask_with_fill(
                    &mut local, mask, dx, dy, &btf, 0.0, 0.0, w, hdr_h, 1.0, BlendMode::Normal,
                );
            }
        }
    }

    // 3. Syntax-highlighted code body with typing progress, focus spotlight & diff highlights
    let lines = highlight_code(code, lang, focus_lines, diff, diff_lines);
    let has_focus_spotlight = focus_lines.is_some_and(|s| !s.trim().is_empty());
    let has_diff_col = diff
        || diff_lines.is_some()
        || lines.iter().any(|l| l.diff != DiffMark::Context);
    let total_chars = count_code_chars(&lines);
    let prog = type_progress.clamp(0.0, 1.0);
    let mut char_budget = if prog >= 0.999 {
        usize::MAX
    } else {
        (total_chars as f32 * prog).round() as usize
    };

    let code_style = TextStyle {
        size: mono_size,
        weight: 500,
        align: TextAlign::Left,
        tracking: 0.0,
        line_height: 1.0,
        max_width: None,
        font_path: None,
        mono: true,
        tabular: true,
    };
    // Measure monospace cell width reliably from two-char delta
    let m1 = layout_text("M", &code_style, false);
    let m2 = layout_text("MM", &code_style, false);
    let cell_adv = (m2.max_x - m1.max_x).clamp(mono_size * 0.48, mono_size * 0.72);
    let line_h = (mono_size * 1.48).round();
    let pad_top = (mono_size * 0.80).round();
    let pad_left = 24.0f32;
    let num_w = if line_numbers { cell_adv * 3.0 } else { 0.0 };
    let diff_w = if has_diff_col { cell_adv * 1.6 } else { 0.0 };
    let code_x0 = pad_left + num_w + diff_w;
    let body_top = hdr_h + pad_top;

    let mut cursor_pos: Option<(f32, f32)> = None;

    for (idx, line) in lines.iter().enumerate() {
        let row_top = body_top + idx as f32 * line_h;
        if row_top + line_h * 0.5 > h - 10.0 {
            break;
        }
        let line_len: usize = line.tokens.iter().map(|tk| tk.text.chars().count()).sum();
        if char_budget == 0 && idx > 0 {
            break;
        }

        let row_cy = row_top + line_h * 0.5;
        let line_alpha = if line.focused { 1.0 } else { 0.30 };

        // Row backdrop highlight (Diff emerald/coral OR Focus spotlight cyan)
        match line.diff {
            DiffMark::Added => {
                draw_rounded_rect_direct(
                    &mut local,
                    hw,
                    row_cy,
                    w,
                    line_h,
                    0.0,
                    &Fill::solid(Rgba8::new(16, 185, 129, 26)),
                    None,
                    line_alpha,
                    BlendMode::Normal,
                );
                draw_rounded_rect_direct(
                    &mut local,
                    2.5,
                    row_cy,
                    5.0,
                    line_h,
                    0.0,
                    &Fill::solid(Rgba8::new(52, 211, 153, 255)),
                    None,
                    line_alpha,
                    BlendMode::Normal,
                );
            }
            DiffMark::Removed => {
                draw_rounded_rect_direct(
                    &mut local,
                    hw,
                    row_cy,
                    w,
                    line_h,
                    0.0,
                    &Fill::solid(Rgba8::new(244, 63, 94, 26)),
                    None,
                    line_alpha,
                    BlendMode::Normal,
                );
                draw_rounded_rect_direct(
                    &mut local,
                    2.5,
                    row_cy,
                    5.0,
                    line_h,
                    0.0,
                    &Fill::solid(Rgba8::new(251, 113, 133, 255)),
                    None,
                    line_alpha,
                    BlendMode::Normal,
                );
            }
            DiffMark::Context if has_focus_spotlight && line.focused => {
                draw_rounded_rect_direct(
                    &mut local,
                    hw,
                    row_cy,
                    w,
                    line_h,
                    0.0,
                    &Fill::solid(Rgba8::new(56, 189, 248, 16)),
                    None,
                    1.0,
                    BlendMode::Normal,
                );
                draw_rounded_rect_direct(
                    &mut local,
                    2.5,
                    row_cy,
                    5.0,
                    line_h,
                    0.0,
                    &Fill::solid(Rgba8::new(56, 189, 248, 255)),
                    None,
                    1.0,
                    BlendMode::Normal,
                );
            }
            DiffMark::Context => {}
        }

        let baseline_y = row_top + line_h * 0.72;

        // Gutter line number
        if line_numbers {
            let num_str = format!("{:>2}", line.line_number);
            let nlay = layout_text(&num_str, &code_style, true);
            let nfill = Fill::solid(if line.focused {
                Rgba8::new(148, 163, 184, 210)
            } else {
                Rgba8::new(100, 116, 139, 180)
            });
            for g in &nlay.glyphs {
                if let Some(ref mask) = g.mask {
                    let dx = (pad_left + g.x).floor() as i32 + mask.x;
                    let dy = (baseline_y).round() as i32 + mask.y;
                    blit_mask_with_fill(
                        &mut local,
                        mask,
                        dx,
                        dy,
                        &nfill,
                        0.0,
                        0.0,
                        w,
                        h,
                        line_alpha,
                        BlendMode::Normal,
                    );
                }
            }
        }

        // Diff `+` / `-` gutter indicator
        if has_diff_col {
            let sym = match line.diff {
                DiffMark::Added => Some(("+", Rgba8::new(52, 211, 153, 255))),
                DiffMark::Removed => Some(("-", Rgba8::new(251, 113, 133, 255))),
                DiffMark::Context => None,
            };
            if let Some((s, col)) = sym {
                let slay = layout_text(s, &code_style, true);
                let sfill = Fill::solid(col);
                let sx0 = pad_left + num_w + cell_adv * 0.2;
                for g in &slay.glyphs {
                    if let Some(ref mask) = g.mask {
                        let dx = (sx0 + g.x).floor() as i32 + mask.x;
                        let dy = (baseline_y).round() as i32 + mask.y;
                        blit_mask_with_fill(
                            &mut local,
                            mask,
                            dx,
                            dy,
                            &sfill,
                            0.0,
                            0.0,
                            w,
                            h,
                            line_alpha,
                            BlendMode::Normal,
                        );
                    }
                }
            }
        }

        // Syntax-highlighted tokens clipped to `char_budget` and card right margin
        let mut pen_x = code_x0;
        let max_code_x = w - 22.0;
        let mut line_chars_left = char_budget;
        for tok in &line.tokens {
            if line_chars_left == 0 {
                break;
            }
            let tok_chars: usize = tok.text.chars().count();
            let take = tok_chars.min(line_chars_left);
            line_chars_left = line_chars_left.saturating_sub(take);

            let sub: String = if take == tok_chars {
                tok.text.clone()
            } else {
                tok.text.chars().take(take).collect()
            };

            if !sub.chars().all(|c| c.is_whitespace()) && pen_x < max_code_x {
                let tlay = layout_text(&sub, &code_style, true);
                let tfill = Fill::solid(tok.kind.color());
                for g in &tlay.glyphs {
                    let gx = pen_x + g.x;
                    if gx > max_code_x {
                        break;
                    }
                    if let Some(ref mask) = g.mask {
                        let dx = gx.floor() as i32 + mask.x;
                        let dy = baseline_y.round() as i32 + mask.y;
                        blit_mask_with_fill(
                            &mut local,
                            mask,
                            dx,
                            dy,
                            &tfill,
                            0.0,
                            0.0,
                            w,
                            h,
                            line_alpha,
                            BlendMode::Normal,
                        );
                    }
                }
            }
            pen_x += take as f32 * cell_adv;
        }

        cursor_pos = Some((pen_x.min(max_code_x - 4.0), row_cy));
        if char_budget != usize::MAX {
            char_budget = char_budget.saturating_sub(line_len + 1);
            if char_budget == 0 {
                break;
            }
        }
    }

    // 4. Realistic blinking caret cursor (solid while typing, blinks 2Hz when idle)
    if cursor
        && let Some((cx, cy)) = cursor_pos
    {
        let actively_typing = prog > 0.001 && prog < 0.999;
        let blink_on = actively_typing || ((t * 2.0).floor() as i32) % 2 == 0;
        if blink_on {
            let cw = (mono_size * 0.13).clamp(2.5, 5.0);
            let ch = mono_size * 1.08;
            // Subtle cyan halo behind caret
            draw_rounded_rect_direct(
                &mut local,
                cx + cw * 0.5 + 1.5,
                cy,
                cw + 6.0,
                ch + 4.0,
                3.0,
                &Fill::solid(Rgba8::new(56, 189, 248, 76)),
                None,
                1.0,
                BlendMode::Screen,
            );
            draw_rounded_rect_direct(
                &mut local,
                cx + cw * 0.5 + 1.5,
                cy,
                cw,
                ch,
                cw * 0.45,
                &Fill::solid(Rgba8::new(56, 189, 248, 255)),
                None,
                1.0,
                BlendMode::Normal,
            );
        }
    }

    // 5. Clip interior cleanly to rounded-rect SDF and stroke crisp border
    for py in 0..lh as usize {
        let ly = py as f32 + 0.5 - hh;
        let row = &mut local.pixels[py * lw as usize..(py + 1) * lw as usize];
        for (px, dst) in row.iter_mut().enumerate() {
            let lx = px as f32 + 0.5 - hw;
            let d = sd_rounded_box(lx, ly, hw, hh, r);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov < 0.999 {
                *dst = dst.scale_alpha(cov);
            }
        }
    }
    if let Some(st) = stroke {
        draw_rounded_rect_direct(
            &mut local,
            hw,
            hh,
            w,
            h,
            r,
            &Fill::solid(Rgba8::TRANSPARENT),
            Some(st),
            1.0,
            BlendMode::Normal,
        );
    }

    blit_framebuffer_xform(fb, &local, xform, -hw, -hh, opacity, blend);
}

#[allow(clippy::too_many_arguments)]
fn draw_lottie_layer(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    src: &str,
    w: f32,
    h: f32,
    local_t: f32,
    speed: f32,
    loop_anim: bool,
    opacity: f32,
    blend: BlendMode,
) {
    if w <= 0.0 || h <= 0.0 || opacity <= 1e-4 {
        return;
    }
    let Some(anim) = load_cached_lottie(src) else {
        return;
    };
    let items = anim.evaluate_at(local_t, speed, loop_anim);
    if items.is_empty() {
        return;
    }
    let comp_w = anim.width.max(1.0);
    let comp_h = anim.height.max(1.0);
    let scale = (w / comp_w).min(h / comp_h);
    let draw_w = comp_w * scale;
    let draw_h = comp_h * scale;
    let to_local =
        Affine2D::translate(-draw_w * 0.5, -draw_h * 0.5).concat(Affine2D::scale(scale, scale));
    let world_from_comp = xform.concat(to_local);
    let (gx0, gy0, gx1, gy1) = xform.transform_aabb(-w * 0.5, -h * 0.5, w * 0.5, h * 0.5);
    let gw = (gx1 - gx0).max(1.0);
    let gh = (gy1 - gy0).max(1.0);

    for item in &items {
        let alpha = (opacity * item.opacity).clamp(0.0, 1.0);
        if alpha <= 1e-4 {
            continue;
        }
        let local_path = lottie_geometry_to_path(&item.geometry);
        if local_path.cmds.is_empty() {
            continue;
        }
        let world_from_shape = world_from_comp.concat(item.transform);
        let t_path = local_path.transformed(world_from_shape);

        if let Some(fill_col) = item.fill {
            let rule = if item.even_odd {
                FillRule::EvenOdd
            } else {
                FillRule::NonZero
            };
            if let Some(mask) = rasterize_path(&t_path, fb.width, fb.height, rule) {
                let f = Fill::solid(fill_col);
                blit_mask_with_fill(
                    fb, &mask, mask.x, mask.y, &f, gx0, gy0, gw, gh, alpha, blend,
                );
            }
        }
        if let Some((stroke_col, stroke_w)) = item.stroke {
            let sw = (stroke_w * world_from_shape.approx_scale()).max(0.5);
            let (outline, _) = t_path.stroke_outline_trimmed(sw, 0.0, 1.0);
            if let Some(mask) = rasterize_path(&outline, fb.width, fb.height, FillRule::NonZero) {
                let sf = Fill::solid(stroke_col);
                blit_mask_with_fill(
                    fb, &mask, mask.x, mask.y, &sf, gx0, gy0, gw, gh, alpha, blend,
                );
            }
        }
    }
}

fn lottie_geometry_to_path(geom: &LottieGeometry) -> Path {
    match geom {
        LottieGeometry::Bezier(b) => {
            let mut p = Path::new();
            let n = b.vertices.len();
            if n == 0 {
                return p;
            }
            p.move_to(b.vertices[0][0], b.vertices[0][1]);
            let segs = if b.closed { n } else { n.saturating_sub(1) };
            for i in 0..segs {
                let j = (i + 1) % n;
                let v0 = b.vertices[i];
                let v1 = b.vertices[j];
                let o0 = b.out_tangents.get(i).copied().unwrap_or([0.0, 0.0]);
                let i1 = b.in_tangents.get(j).copied().unwrap_or([0.0, 0.0]);
                let c1 = [v0[0] + o0[0], v0[1] + o0[1]];
                let c2 = [v1[0] + i1[0], v1[1] + i1[1]];
                if o0[0].abs() < 1e-4
                    && o0[1].abs() < 1e-4
                    && i1[0].abs() < 1e-4
                    && i1[1].abs() < 1e-4
                {
                    p.line_to(v1[0], v1[1]);
                } else {
                    p.cubic_to(c1[0], c1[1], c2[0], c2[1], v1[0], v1[1]);
                }
            }
            if b.closed {
                p.close();
            }
            p
        }
        LottieGeometry::Rect {
            cx,
            cy,
            w,
            h,
            radius,
        } => rounded_rect_path(cx - w * 0.5, cy - h * 0.5, *w, *h, *radius),
        LottieGeometry::Ellipse { cx, cy, rx, ry } => ellipse_path(*cx, *cy, *rx, *ry),
        LottieGeometry::Polystar {
            is_star,
            points,
            cx,
            cy,
            rotation_deg,
            outer_r,
            inner_r,
        } => {
            let mut p = Path::new();
            let pts = (*points).max(3);
            let rot0 = (rotation_deg - 90.0).to_radians();
            let steps = if *is_star { pts * 2 } else { pts };
            for i in 0..steps {
                let ang = rot0 + (i as f32 / steps as f32) * std::f32::consts::TAU;
                let r = if *is_star && i % 2 == 1 {
                    *inner_r
                } else {
                    *outer_r
                };
                let vx = cx + ang.cos() * r;
                let vy = cy + ang.sin() * r;
                if i == 0 {
                    p.move_to(vx, vy);
                } else {
                    p.line_to(vx, vy);
                }
            }
            p.close();
            p
        }
    }
}

/// Build a native CLI storyboard contact sheet with crisp per-tile frame/timecode badges.
pub fn build_storyboard_sheet(
    frames: &[(u32, f32, FrameBuffer)],
    cols: u32,
    tile_w: u32,
    padding: u32,
    bg: Rgba8,
) -> FrameBuffer {
    if frames.is_empty() {
        return FrameBuffer::new(tile_w.max(64), tile_w.max(64));
    }
    let raw_frames: Vec<FrameBuffer> = frames.iter().map(|(_, _, fb)| fb.clone()).collect();
    let mut sheet = FrameBuffer::build_contact_sheet(&raw_frames, cols, tile_w, padding, bg);
    let cols = cols.max(1);
    let aspect = frames[0].2.height as f32 / frames[0].2.width.max(1) as f32;
    let tile_h = ((tile_w as f32 * aspect).round() as u32).max(16);
    let font_size = (tile_w as f32 * 0.022).clamp(11.0, 15.0);
    let pad_x = (font_size * 0.58).round();
    let pad_y = (font_size * 0.30).round();
    let pill_fill = Fill::solid(Rgba8::new(10, 14, 24, 212));
    let pill_stroke = Some(Stroke {
        color: Rgba8::new(255, 255, 255, 58),
        width: 1.0,
    });
    let text_fill = Fill::solid(Rgba8::new(241, 245, 249, 255));

    for (i, (frame_idx, time_sec, _)) in frames.iter().enumerate() {
        let c = (i as u32) % cols;
        let r = (i as u32) / cols;
        let ox = (padding + c * (tile_w + padding)) as f32;
        let oy = (padding + r * (tile_h + padding)) as f32;
        let label = format!("F{:04}  {:.2}s", frame_idx, time_sec);
        let style = TextStyle {
            size: font_size,
            weight: 600,
            align: TextAlign::Left,
            tracking: 0.4,
            line_height: 1.15,
            max_width: None,
            font_path: None,
            mono: true,
            tabular: true,
        };
        let layout = layout_text(&label, &style, true);
        let text_w = (layout.max_x - layout.min_x).max(font_size * 3.0);
        let text_h = (layout.max_y - layout.min_y).max(font_size);
        let pill_w = text_w + pad_x * 2.0;
        let pill_h = text_h + pad_y * 2.0;
        let margin = (font_size * 0.65).round();
        let px_cx = ox + margin + pill_w * 0.5;
        let py_cy = oy + margin + pill_h * 0.5;
        draw_rounded_rect_direct(
            &mut sheet,
            px_cx,
            py_cy,
            pill_w,
            pill_h,
            (pill_h * 0.34).min(8.0),
            &pill_fill,
            pill_stroke,
            1.0,
            BlendMode::Normal,
        );
        let tx = ox + margin + pad_x - layout.min_x;
        let ty = oy + margin + pad_y - layout.min_y;
        for g in &layout.glyphs {
            if let Some(ref mask) = g.mask {
                let dx = (tx + g.x).floor() as i32 + mask.x;
                let dy = (ty + g.baseline_y).round() as i32 + mask.y;
                blit_mask_with_fill(
                    &mut sheet,
                    mask,
                    dx,
                    dy,
                    &text_fill,
                    ox + margin,
                    oy + margin,
                    pill_w,
                    pill_h,
                    1.0,
                    BlendMode::Normal,
                );
            }
        }
    }
    sheet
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
