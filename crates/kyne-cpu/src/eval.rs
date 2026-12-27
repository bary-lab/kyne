use crate::compositor::render_frame;
use kyne_audio::mix_scene_audio;
use kyne_core::{
    AudioSynthKind, Fill, LayerKind, Rgba8, Scene, ToneMap, evaluate_scene,
};
use kyne_vector::{TextStyle, layout_text};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalIssue {
    pub code: String,
    pub severity: String,
    pub message: String,
    pub layer_id: Option<String>,
    pub time_sec: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalMetrics {
    pub probe_frames: usize,
    pub black_frames: usize,
    pub overexposed_frames: usize,
    pub max_clipped_pct: f32,
    pub text_clip_count: usize,
    pub audio_rms_dbfs: f32,
    pub audio_peak_dbfs: f32,
    pub av_drift_ms: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalReport {
    pub passed: bool,
    pub issues: Vec<EvalIssue>,
    pub fixes_applied: Vec<String>,
    pub metrics: EvalMetrics,
}

/// Deterministic scene QC evaluation + optional deterministic autofix across all 5 quality axes:
/// 1) Black frames, 2) Silent audio, 3) Text clipping / safe-area / overlap,
/// 4) Audio-video sync drift, 5) Overexposure / highlight clipping.
pub fn evaluate_and_autofix(scene: &Scene, autofix: bool) -> (EvalReport, Scene) {
    let mut working = scene.clone();
    let mut fixes = Vec::new();

    if autofix {
        let initial = evaluate_once(&working);
        if !initial.issues.is_empty() {
            apply_deterministic_fixes(&mut working, &initial.issues, &mut fixes);
        }
    }

    let mut final_report = evaluate_once(&working);
    final_report.fixes_applied = fixes;
    (final_report, working)
}

fn evaluate_once(scene: &Scene) -> EvalReport {
    let mut issues = Vec::new();
    let total_frames = scene.total_frames();
    let fps = scene.canvas.fps.max(1) as f32;
    let exact_video_dur = total_frames as f32 / fps;

    // 1. Sample 6 fast downscaled probe frames across the timeline for black-frame & overexposure checks.
    let probe_count = 6usize.min(total_frames as usize).max(1);
    let mut probe_scene = scene.clone();
    let scale = (320.0 / scene.canvas.width.max(1) as f32).min(1.0);
    probe_scene.canvas.width = ((scene.canvas.width as f32 * scale).round() as u32).max(64) & !1;
    probe_scene.canvas.height = ((scene.canvas.height as f32 * scale).round() as u32).max(36) & !1;
    probe_scene.canvas.shutter_angle = 0.0;
    probe_scene.canvas.motion_samples = 1;
    // Scale layer transforms proportionally into probe coordinates
    scale_scene_for_probe(&mut probe_scene, scale);

    let mut black_frames = 0usize;
    let mut overexposed_frames = 0usize;
    let mut max_clipped_pct = 0.0f32;
    let mut probe_fbs: Vec<crate::framebuffer::FrameBuffer> = Vec::with_capacity(probe_count);

    for k in 0..probe_count {
        let fi = if probe_count == 1 {
            0
        } else {
            ((k as f32 / (probe_count - 1) as f32) * (total_frames.saturating_sub(1)) as f32)
                .round() as u32
        };
        let t = fi as f32 / fps;
        let fb = render_frame(&probe_scene, fi);
        let rgba = fb.to_rgba8_bytes();
        probe_fbs.push(fb);
        let n_px = (probe_scene.canvas.width as usize * probe_scene.canvas.height as usize).max(1);
        let mut sum_luma = 0.0f64;
        let mut max_luma = 0.0f32;
        let mut clipped = 0usize;

        for px in rgba.as_chunks::<4>().0 {
            let r = px[0] as f32 / 255.0;
            let g = px[1] as f32 / 255.0;
            let b = px[2] as f32 / 255.0;
            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            sum_luma += l as f64;
            if l > max_luma {
                max_luma = l;
            }
            if px[0] >= 252 && px[1] >= 252 && px[2] >= 252 {
                clipped += 1;
            }
        }

        let mean_luma = (sum_luma / n_px as f64) as f32;
        let clipped_pct = (clipped as f32 / n_px as f32) * 100.0;
        if clipped_pct > max_clipped_pct {
            max_clipped_pct = clipped_pct;
        }

        if mean_luma < 0.008 && max_luma < 0.04 {
            black_frames += 1;
            issues.push(EvalIssue {
                code: "black_frame".into(),
                severity: "error".into(),
                message: format!(
                    "dead-black frame detected at t={t:.2}s (mean_luma={mean_luma:.4}, max={max_luma:.4})"
                ),
                layer_id: None,
                time_sec: Some(t),
            });
        }
        if clipped_pct > 12.0 || scene.grade.exposure > 1.85 || scene.grade.bloom_intensity > 1.35 {
            overexposed_frames += 1;
            issues.push(EvalIssue {
                code: "overexposure".into(),
                severity: "warning".into(),
                message: format!(
                    "highlight clipping / overexposure at t={t:.2}s ({clipped_pct:.1}% blown pixels, exp={:.2}, bloom={:.2})",
                    scene.grade.exposure, scene.grade.bloom_intensity
                ),
                layer_id: None,
                time_sec: Some(t),
            });
        }
    }

    // 2. Exact Text Clipping, Broadcast Safe-Area (5%), and Text-Text Overlap Detection
    let cw = scene.canvas.width as f32;
    let ch = scene.canvas.height as f32;
    let safe_x0 = cw * 0.04;
    let safe_x1 = cw * 0.96;
    let safe_y0 = ch * 0.04;
    let safe_y1 = ch * 0.96;
    let mut text_clip_count = 0usize;
    let mut flagged_layers: Vec<String> = Vec::new();

    for k in 0..probe_count {
        let t = if probe_count == 1 {
            0.0
        } else {
            (k as f32 / (probe_count - 1) as f32) * exact_video_dur
        };
        let ev = evaluate_scene(scene, t);
        let mut boxes: Vec<(String, f32, f32, f32, f32)> = Vec::new();

        for l in &ev.layers {
            if !l.layer.is_visible_at(t, scene.canvas.duration) || l.world_opacity < 0.15 {
                continue;
            }
            if let LayerKind::Text {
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
                ..
            } = &l.layer.kind
            {
                if content.trim().is_empty() {
                    continue;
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
                let layout = layout_text(content, &style, false);
                let (x0, y0, x1, y1) = l.world_transform.transform_aabb(
                    layout.min_x,
                    layout.min_y,
                    layout.max_x,
                    layout.max_y,
                );
                let out_canvas = x0 < 0.0 || y0 < 0.0 || x1 > cw || y1 > ch;
                let out_safe = x0 < safe_x0 || y0 < safe_y0 || x1 > safe_x1 || y1 > safe_y1;
                if (out_canvas || out_safe) && !flagged_layers.contains(&l.layer.id) {
                    text_clip_count += 1;
                    flagged_layers.push(l.layer.id.clone());
                    issues.push(EvalIssue {
                        code: if out_canvas {
                            "text_clipping".into()
                        } else {
                            "safe_area_overflow".into()
                        },
                        severity: if out_canvas { "error".into() } else { "warning".into() },
                        message: format!(
                            "text `{}` bbox [{x0:.0},{y0:.0},{x1:.0},{y1:.0}] exceeds {} ({}x{})",
                            l.layer.id,
                            if out_canvas { "canvas" } else { "title-safe margin" },
                            scene.canvas.width,
                            scene.canvas.height
                        ),
                        layer_id: Some(l.layer.id.clone()),
                        time_sec: Some(t),
                    });
                }
                let is_matte_source = ev
                    .layers
                    .iter()
                    .any(|other| other.layer.mask.as_deref() == Some(l.layer.id.as_str()));
                if !is_matte_source {
                    boxes.push((l.layer.id.clone(), x0, y0, x1, y1));
                }

                // WCAG 2.1 Text-vs-Background Contrast Ratio check on real rendered probe pixels
                let has_strong_shadow = l
                    .layer
                    .shadow
                    .is_some_and(|sh| sh.blur >= 4.0 && sh.color.a >= 190);
                if l.world_opacity >= 0.70
                    && !has_strong_shadow
                    && !is_matte_source
                    && let Some(pfb) = probe_fbs.get(k)
                    && !flagged_layers.contains(&format!("contrast:{}", l.layer.id))
                {
                    let fg_luma = fill.sample_uv(0.5, 0.5).luma().clamp(0.0, 1.0);
                    let bg_luma = sample_perimeter_luma(pfb, x0 * scale, y0 * scale, x1 * scale, y1 * scale);
                    let ratio = (fg_luma.max(bg_luma) + 0.05) / (fg_luma.min(bg_luma) + 0.05);
                    if ratio < 2.4 {
                        flagged_layers.push(format!("contrast:{}", l.layer.id));
                        issues.push(EvalIssue {
                            code: "low_contrast".into(),
                            severity: "warning".into(),
                            message: format!(
                                "text `{}` WCAG contrast {ratio:.2}:1 < 2.4:1 (fg_luma={fg_luma:.2}, bg_luma={bg_luma:.2})",
                                l.layer.id
                            ),
                            layer_id: Some(l.layer.id.clone()),
                            time_sec: Some(t),
                        });
                    }
                }

                // Also verify pill containment when a text sits centered on a compact rounded pill rect
                for bg in &ev.layers {
                    if bg.layer.id == l.layer.id || !bg.layer.is_visible_at(t, scene.canvas.duration) {
                        continue;
                    }
                    if let LayerKind::Rect { w: rw, h: rh, radius: rr, .. } = bg.layer.kind
                        && rh <= 88.0
                        && rr >= rh * 0.35
                    {
                        let (rx0, ry0, rx1, ry1) =
                            bg.world_transform.transform_aabb(-rw * 0.5, -rh * 0.5, rw * 0.5, rh * 0.5);
                        let tcx = 0.5 * (x0 + x1);
                        let tcy = 0.5 * (y0 + y1);
                        let rcx = 0.5 * (rx0 + rx1);
                        let rcy = 0.5 * (ry0 + ry1);
                        if (tcx - rcx).abs() < 24.0
                            && (tcy - rcy).abs() < 16.0
                            && (x0 < rx0 + 12.0 || x1 > rx1 - 12.0)
                            && !flagged_layers.contains(&format!("pill:{}", l.layer.id))
                        {
                            flagged_layers.push(format!("pill:{}", l.layer.id));
                            text_clip_count += 1;
                            issues.push(EvalIssue {
                                code: "pill_overflow".into(),
                                severity: "warning".into(),
                                message: format!(
                                    "text `{}` ({:.0}px wide) overflows pill `{}` ({:.0}px wide)",
                                    l.layer.id,
                                    x1 - x0,
                                    bg.layer.id,
                                    rx1 - rx0
                                ),
                                layer_id: Some(bg.layer.id.clone()),
                                time_sec: Some(t),
                            });
                        }
                    }
                }
            }
        }

        // Pairwise text overlap detection
        for i in 0..boxes.len() {
            for j in (i + 1)..boxes.len() {
                let (ref id_a, ax0, ay0, ax1, ay1) = boxes[i];
                let (ref id_b, bx0, by0, bx1, by1) = boxes[j];
                let ix = (ax1.min(bx1) - ax0.max(bx0)).max(0.0);
                let iy = (ay1.min(by1) - ay0.max(by0)).max(0.0);
                let inter = ix * iy;
                let area_a = ((ax1 - ax0) * (ay1 - ay0)).max(1.0);
                let area_b = ((bx1 - bx0) * (by1 - by0)).max(1.0);
                let ratio = inter / area_a.min(area_b);
                let pair_key = format!("{id_a}+{id_b}");
                if ratio > 0.18 && !flagged_layers.contains(&pair_key) {
                    text_clip_count += 1;
                    flagged_layers.push(pair_key);
                    issues.push(EvalIssue {
                        code: "text_overlap".into(),
                        severity: "warning".into(),
                        message: format!(
                            "text `{id_a}` and `{id_b}` overlap by {:.0}% at t={t:.2}s",
                            ratio * 100.0
                        ),
                        layer_id: Some(id_b.clone()),
                        time_sec: Some(t),
                    });
                }
            }
        }
    }

    // 3. Audio Silence & A/V Sync Drift Detection
    let audio_buf = mix_scene_audio(scene);
    let am = audio_buf.analyze();
    let mut av_drift_ms = ((am.duration_sec - exact_video_dur).abs()) * 1000.0;

    if !scene.audio.is_empty() && am.is_silent {
        issues.push(EvalIssue {
            code: "silent_audio".into(),
            severity: "error".into(),
            message: format!(
                "audio bus is silent ({:.1} dBFS RMS) despite {} declared tracks",
                am.rms_dbfs,
                scene.audio.len()
            ),
            layer_id: None,
            time_sec: None,
        });
    }

    for tr in &scene.audio {
        if tr.start < -1e-3 || tr.start >= exact_video_dur {
            let drift = if tr.start < 0.0 {
                -tr.start * 1000.0
            } else {
                (tr.start - exact_video_dur) * 1000.0
            };
            av_drift_ms = av_drift_ms.max(drift);
            issues.push(EvalIssue {
                code: "av_sync_drift".into(),
                severity: "error".into(),
                message: format!(
                    "audio track `{}` start={:.2}s is outside video timeline [0, {:.2}s]",
                    tr.id, tr.start, exact_video_dur
                ),
                layer_id: Some(tr.id.clone()),
                time_sec: Some(tr.start),
            });
        } else if let Some(dur) = tr.duration {
            let end_t = tr.start + dur;
            if end_t > exact_video_dur + 0.05 {
                let drift = (end_t - exact_video_dur) * 1000.0;
                av_drift_ms = av_drift_ms.max(drift);
                issues.push(EvalIssue {
                    code: "av_sync_drift".into(),
                    severity: "warning".into(),
                    message: format!(
                        "audio track `{}` overflows video end by {:.0} ms ({:.2}s > {:.2}s)",
                        tr.id, drift, end_t, exact_video_dur
                    ),
                    layer_id: Some(tr.id.clone()),
                    time_sec: Some(exact_video_dur),
                });
            }
        }
    }

    let has_error = issues.iter().any(|i| i.severity == "error");
    EvalReport {
        passed: !has_error && issues.is_empty(),
        issues,
        fixes_applied: Vec::new(),
        metrics: EvalMetrics {
            probe_frames: probe_count,
            black_frames,
            overexposed_frames,
            max_clipped_pct,
            text_clip_count,
            audio_rms_dbfs: am.rms_dbfs,
            audio_peak_dbfs: am.peak_dbfs,
            av_drift_ms,
        },
    }
}

fn apply_deterministic_fixes(scene: &mut Scene, issues: &[EvalIssue], fixes: &mut Vec<String>) {
    let cw = scene.canvas.width as f32;
    let ch = scene.canvas.height as f32;
    let exact_dur = scene.total_frames() as f32 / scene.canvas.fps.max(1) as f32;

    // 1. Fix black frames
    if issues.iter().any(|i| i.code == "black_frame") {
        if scene.grade.exposure < 0.5 {
            scene.grade.exposure = 1.0;
            fixes.push("black_frame: restored grade.exposure to 1.0".into());
        }
        // If background is pure black, lift to subtle rich studio obsidian radial gradient.
        if matches!(
            scene.canvas.background,
            Fill::Solid {
                color: Rgba8 { r: 0..=6, g: 0..=6, b: 0..=6, .. }
            }
        ) {
            scene.canvas.background = Fill::parse("radial(#18213A,#0B0F1A)").unwrap_or_default();
            fixes.push("black_frame: lifted dead-black background to studio obsidian gradient".into());
        }
        // Ensure zero-opacity layers or delayed layers don't leave dead openings
        for l in &mut scene.layers {
            if l.opacity < 0.05 {
                l.opacity = 1.0;
                fixes.push(format!("black_frame: restored opacity=1.0 on `{}`", l.id));
            }
        }
    }

    // 2. Fix overexposure
    if issues.iter().any(|i| i.code == "overexposure") {
        if scene.grade.tone_map == ToneMap::None {
            scene.grade.tone_map = ToneMap::Aces;
            fixes.push("overexposure: enabled ACES filmic tone mapping".into());
        }
        if scene.grade.exposure > 1.15 {
            scene.grade.exposure = 1.05;
            fixes.push("overexposure: clamped grade.exposure to 1.05".into());
        }
        if scene.grade.bloom_intensity > 0.55 {
            scene.grade.bloom_intensity = 0.42;
            scene.grade.bloom_threshold = scene.grade.bloom_threshold.max(0.72);
            fixes.push("overexposure: clamped bloom intensity to 0.42 & threshold >= 0.72".into());
        }
    }

    // 3. Fix text clipping / safe-area / overlap
    let safe_w = cw * 0.86;
    let safe_x0 = cw * 0.06;
    let safe_x1 = cw * 0.94;
    let safe_y0 = ch * 0.07;
    let safe_y1 = ch * 0.93;

    for issue in issues {
        if matches!(
            issue.code.as_str(),
            "text_clipping" | "safe_area_overflow"
        ) && let Some(ref lid) = issue.layer_id
            && let Some(layer) = scene.layer_mut(lid)
            && let LayerKind::Text {
                ref content,
                ref mut size,
                weight,
                align,
                tracking,
                line_height,
                ref mut max_width,
                ref font,
                mono,
                tabular,
                ..
            } = layer.kind
        {
            let style = TextStyle {
                size: *size,
                weight,
                align,
                tracking,
                line_height,
                max_width: *max_width,
                font_path: font.as_deref(),
                mono,
                tabular,
            };
            let layout = layout_text(content, &style, false);
            if layout.width > safe_w && layout.width > 1.0 {
                let ratio = (safe_w / layout.width).clamp(0.45, 0.95);
                *size = (*size * ratio).max(16.0);
                *max_width = Some(safe_w);
                fixes.push(format!(
                    "text_clipping: scaled `{lid}` font size to {:.1}px & max_w={:.0}px",
                    *size, safe_w
                ));
            }
            let half_w = (layout.width * 0.5).min(safe_w * 0.5);
            let half_h = (layout.height * 0.5).min(ch * 0.4);
            let old_x = layer.transform.x;
            let old_y = layer.transform.y;
            layer.transform.x = layer
                .transform
                .x
                .clamp(safe_x0 + half_w, (safe_x1 - half_w).max(safe_x0 + half_w));
            layer.transform.y = layer
                .transform
                .y
                .clamp(safe_y0 + half_h, (safe_y1 - half_h).max(safe_y0 + half_h));
            if (old_x - layer.transform.x).abs() > 1.0 || (old_y - layer.transform.y).abs() > 1.0 {
                fixes.push(format!(
                    "safe_area: clamped `{lid}` position ({old_x:.0},{old_y:.0}) -> ({:.0},{:.0})",
                    layer.transform.x, layer.transform.y
                ));
            }
        }
        if issue.code == "pill_overflow"
            && let Some(ref lid) = issue.layer_id
            && let Some(layer) = scene.layer_mut(lid)
            && let LayerKind::Rect { ref mut w, .. } = layer.kind
        {
            *w = (*w * 1.32).min(cw * 0.92);
            fixes.push(format!(
                "pill_overflow: widened pill `{lid}` to {:.0}px for clean horizontal padding",
                *w
            ));
        }
        if issue.code == "text_overlap"
            && let Some(ref lid) = issue.layer_id
            && let Some(layer) = scene.layer_mut(lid)
        {
            layer.transform.y = (layer.transform.y + 64.0).min(safe_y1 - 32.0);
            fixes.push(format!(
                "text_overlap: shifted `{lid}` vertically to y={:.0} for breathing room",
                layer.transform.y
            ));
        }
        if issue.code == "low_contrast"
            && let Some(ref lid) = issue.layer_id
            && let Some(layer) = scene.layer_mut(lid)
            && let LayerKind::Text { ref mut fill, .. } = layer.kind
        {
            let bg_bright = issue.message.contains("bg_luma=0.5")
                || issue.message.contains("bg_luma=0.6")
                || issue.message.contains("bg_luma=0.7")
                || issue.message.contains("bg_luma=0.8")
                || issue.message.contains("bg_luma=0.9")
                || issue.message.contains("bg_luma=1.0");
            if bg_bright {
                *fill = Fill::solid(Rgba8::new(15, 23, 42, 255));
                fixes.push(format!(
                    "low_contrast: darkened `{lid}` to #0F172A for crisp WCAG contrast on light backdrop"
                ));
            } else {
                *fill = Fill::solid(Rgba8::new(248, 250, 252, 255));
                if layer.shadow.is_none() {
                    layer.shadow = Some(kyne_core::Shadow {
                        dx: 0.0,
                        dy: 2.0,
                        blur: 8.0,
                        color: Rgba8::new(0, 0, 0, 220),
                    });
                }
                fixes.push(format!(
                    "low_contrast: brightened `{lid}` to #F8FAFC + contrast shadow for WCAG legibility"
                ));
            }
        }
    }

    // 4. Fix silent audio
    if issues.iter().any(|i| i.code == "silent_audio") {
        for tr in &mut scene.audio {
            if tr.volume_db < -40.0 {
                tr.volume_db = -12.0;
                fixes.push(format!("silent_audio: lifted `{}` gain to -12dB", tr.id));
            }
            if tr.synth.is_none()
                && tr
                    .src
                    .as_deref()
                    .is_none_or(|p| !std::path::Path::new(p).exists())
            {
                tr.src = None;
                tr.synth = Some(AudioSynthKind::Pad);
                fixes.push(format!(
                    "silent_audio: replaced missing audio source on `{}` with ambient pad synth",
                    tr.id
                ));
            }
        }
    }

    // 5. Fix A/V sync drift
    if issues.iter().any(|i| i.code == "av_sync_drift") {
        for tr in &mut scene.audio {
            if tr.start < 0.0 {
                tr.start = 0.0;
                fixes.push(format!("av_sync_drift: clamped `{}` start to 0.0s", tr.id));
            }
            if tr.start >= exact_dur {
                tr.start = (exact_dur - 0.5).max(0.0);
                fixes.push(format!(
                    "av_sync_drift: pulled `{}` start inside timeline ({:.2}s)",
                    tr.id, tr.start
                ));
            }
            let max_dur = (exact_dur - tr.start).max(0.05);
            if let Some(dur) = tr.duration
                && dur > max_dur
            {
                tr.duration = Some(max_dur);
                tr.fade_out = tr.fade_out.max(0.08);
                fixes.push(format!(
                    "av_sync_drift: trimmed `{}` duration to {max_dur:.2}s (+smooth fade_out)",
                    tr.id
                ));
            }
        }
    }
}

fn sample_perimeter_luma(
    fb: &crate::framebuffer::FrameBuffer,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) -> f32 {
    if fb.width == 0 || fb.height == 0 {
        return 0.0;
    }
    let mw = (fb.width as i32) - 1;
    let mh = (fb.height as i32) - 1;
    let cx = 0.5 * (x0 + x1);
    let cy = 0.5 * (y0 + y1);
    let pad = 1.5f32;
    let pts = [
        (x0 - pad, y0 - pad),
        (cx, y0 - pad),
        (x1 + pad, y0 - pad),
        (x0 - pad, cy),
        (x1 + pad, cy),
        (x0 - pad, y1 + pad),
        (cx, y1 + pad),
        (x1 + pad, y1 + pad),
    ];
    let mut samples = [0.0f32; 8];
    for (idx, (px, py)) in pts.iter().enumerate() {
        let ix = (px.round() as i32).clamp(0, mw) as usize;
        let iy = (py.round() as i32).clamp(0, mh) as usize;
        samples[idx] = fb.pixels[iy * fb.width as usize + ix].luma().clamp(0.0, 1.0);
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    0.5 * (samples[3] + samples[4])
}

fn scale_scene_for_probe(scene: &mut Scene, s: f32) {
    scene.camera.x *= s;
    scene.camera.y *= s;
    for l in &mut scene.layers {
        l.transform.x *= s;
        l.transform.y *= s;
        l.blur *= s;
        l.backdrop_blur *= s;
        if let Some(ref mut sh) = l.shadow {
            sh.dx *= s;
            sh.dy *= s;
            sh.blur *= s;
        }
        match &mut l.kind {
            LayerKind::Rect {
                w,
                h,
                radius,
                stroke,
                ..
            } => {
                *w *= s;
                *h *= s;
                *radius *= s;
                if let Some(st) = stroke {
                    st.width = (st.width * s).max(0.5);
                }
            }
            LayerKind::Circle { radius, stroke, .. } => {
                *radius *= s;
                if let Some(st) = stroke {
                    st.width = (st.width * s).max(0.5);
                }
            }
            LayerKind::Line { x2, y2, stroke, .. } => {
                *x2 *= s;
                *y2 *= s;
                stroke.width = (stroke.width * s).max(0.5);
            }
            LayerKind::Text {
                size,
                tracking,
                max_width,
                ..
            } => {
                *size = (*size * s).max(4.0);
                *tracking *= s;
                if let Some(mw) = max_width {
                    *mw *= s;
                }
            }
            LayerKind::Svg { w, h, .. }
            | LayerKind::Lottie { w, h, .. }
            | LayerKind::Image { w, h, .. }
            | LayerKind::Sequence { w, h, .. }
            | LayerKind::Video { w, h, .. }
            | LayerKind::Chart { w, h, .. }
            | LayerKind::Particles { w, h, .. }
            | LayerKind::MeshGradient { w, h, .. }
            | LayerKind::AudioViz { w, h, .. } => {
                *w *= s;
                *h *= s;
            }
            LayerKind::CodeBlock {
                w, h, size, radius, ..
            } => {
                *w *= s;
                *h *= s;
                *size = (*size * s).max(6.0);
                *radius *= s;
            }
            LayerKind::Grid {
                w,
                h,
                spacing,
                thickness,
                ..
            } => {
                *w *= s;
                *h *= s;
                *spacing = (*spacing * s).max(4.0);
                *thickness = (*thickness * s).max(0.5);
            }
            LayerKind::Group | LayerKind::Stack { .. } => {}
        }
    }
    for anim in &mut scene.animations {
        if matches!(anim.property.as_str(), "x" | "y" | "w" | "h" | "r" | "blur" | "size") {
            anim.from *= s;
            anim.to *= s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kyne_core::parse_scene;

    #[test]
    fn detects_and_autofixes_all_five_defect_classes() {
        let broken = parse_scene(
            r#"
            canvas 1920x1080 @60 dur=2.0 bg=#000000
            grade none exp=2.5 bloom=1.8:0.4:1.0
            text huge "This headline is deliberately way too wide and placed off the edge of the screen!" x=40 y=30 size=120 weight=700 fill=#FFFFFF opacity=0.0
            audio muted synth=pad t=0.0 dur=5.0 vol=-80db
            "#,
        )
        .unwrap();

        let (before, _) = evaluate_and_autofix(&broken, false);
        assert!(!before.passed);
        assert!(before.issues.iter().any(|i| i.code == "black_frame"));
        assert!(before.issues.iter().any(|i| i.code == "overexposure"));
        assert!(before.issues.iter().any(|i| i.code == "silent_audio"));
        assert!(before.issues.iter().any(|i| i.code == "av_sync_drift"));

        let (after, fixed_scene) = evaluate_and_autofix(&broken, true);
        assert!(!after.fixes_applied.is_empty());
        assert_eq!(after.metrics.black_frames, 0, "black frames should be fixed");
        assert!(after.metrics.audio_rms_dbfs > -50.0, "audio should be audible");
        assert!(after.metrics.av_drift_ms < 50.0, "av sync drift should be resolved");
        assert_eq!(fixed_scene.grade.tone_map, ToneMap::Aces);
    }

    #[test]
    fn detects_and_autofixes_low_contrast_text() {
        let dim = parse_scene(
            r#"
            canvas 640x360 @30 dur=1.0 bg=#0B1120
            text unreadable "Low Contrast Text" x=320 y=180 size=42 weight=700 fill=#1E293B
            audio bed synth=pad t=0 dur=1.0 vol=-12db
            "#,
        )
        .unwrap();
        let (before, _) = evaluate_and_autofix(&dim, false);
        assert!(
            before.issues.iter().any(|i| i.code == "low_contrast"),
            "expected low_contrast issue: {:?}",
            before.issues
        );
        let (after, _) = evaluate_and_autofix(&dim, true);
        assert!(
            after.issues.iter().all(|i| i.code != "low_contrast"),
            "expected low_contrast resolved: {:?}",
            after.issues
        );
    }
}
