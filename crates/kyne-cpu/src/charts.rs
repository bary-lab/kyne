use crate::compositor::{blit_mask_with_fill, draw_line_direct, draw_rounded_rect_direct};
use crate::framebuffer::FrameBuffer;
use kyne_core::{
    Affine2D, BlendMode, ChartKind, ChartSeries, Fill, GradientStop, Rgba8, Stroke, TextAlign,
};
use kyne_vector::{FillRule, Path, TextStyle, layout_text, rasterize_path};

/// Render editorial-grade animated charts (`BarRace`, `Line`, `Area`, `Donut`, `Kpi`)
/// centered at `xform` with local bounds `[-w/2..w/2, -h/2..h/2]`.
#[allow(clippy::too_many_arguments)]
pub fn draw_chart_layer(
    fb: &mut FrameBuffer,
    xform: Affine2D,
    kind: ChartKind,
    w: f32,
    h: f32,
    title: &str,
    unit: &str,
    series: &[ChartSeries],
    time_labels: &[String],
    progress: f32,
    opacity: f32,
    blend: BlendMode,
) {
    if w <= 20.0 || h <= 20.0 || series.is_empty() || opacity <= 1e-4 {
        return;
    }
    let (ox, oy) = xform.transform_point(-w * 0.5, -h * 0.5);
    let scale = xform.approx_scale();
    let sw = w * scale;
    let sh = h * scale;

    match kind {
        ChartKind::BarRace => draw_bar_race(
            fb,
            ox,
            oy,
            sw,
            sh,
            title,
            unit,
            series,
            time_labels,
            progress,
            opacity,
            blend,
        ),
        ChartKind::Line | ChartKind::Area => draw_line_area(
            fb,
            ox,
            oy,
            sw,
            sh,
            title,
            unit,
            series,
            time_labels,
            kind == ChartKind::Area,
            progress,
            opacity,
            blend,
        ),
        ChartKind::Donut => draw_donut(fb, ox, oy, sw, sh, title, unit, series, progress, opacity, blend),
        ChartKind::Kpi => draw_kpi(fb, ox, oy, sw, sh, title, unit, series, progress, opacity, blend),
    }
}

/// Smoothly sample a series value array at normalized progress `p in [0, 1]` using Catmull-Rom/smoothstep.
fn sample_series(values: &[f32], progress: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    if values.len() == 1 {
        return values[0];
    }
    let p = progress.clamp(0.0, 1.0);
    let scaled = p * (values.len() - 1) as f32;
    let i0 = (scaled.floor() as usize).min(values.len() - 1);
    let i1 = (i0 + 1).min(values.len() - 1);
    let frac = scaled - i0 as f32;
    // Smooth hermite easing between keyframes prevents abrupt velocity kinks.
    let s = frac * frac * (3.0 - 2.0 * frac);
    values[i0] + (values[i1] - values[i0]) * s
}

fn format_number(val: f32, unit: &str) -> String {
    format_number_scaled(val, unit, val.abs())
}

fn format_number_scaled(val: f32, unit: &str, axis_scale: f32) -> String {
    let num_str = if val.abs() < 1e-3 {
        "0".to_string()
    } else if axis_scale >= 20.0 {
        format_with_commas(val.round() as i64)
    } else if axis_scale >= 3.0 {
        format!("{val:.1}")
    } else {
        format!("{val:.2}")
    };
    if unit.is_empty() {
        num_str
    } else {
        format!("{num_str} {unit}")
    }
}

fn format_with_commas(n: i64) -> String {
    let neg = n < 0;
    let s = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_chart_text(
    fb: &mut FrameBuffer,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    weight: u16,
    color: Rgba8,
    align: TextAlign,
    tabular: bool,
    mono: bool,
    opacity: f32,
    blend: BlendMode,
) {
    if text.is_empty() || opacity <= 1e-4 {
        return;
    }
    let style = TextStyle {
        size,
        weight,
        align,
        tracking: if size >= 36.0 { -0.8 } else { 0.0 },
        line_height: 1.2,
        max_width: None,
        font_path: None,
        mono,
        tabular,
    };
    let layout = layout_text(text, &style, true);
    let fill = Fill::solid(color);
    let grad_w = (layout.max_x - layout.min_x).max(1.0);
    let grad_h = (layout.max_y - layout.min_y).max(1.0);
    for g in &layout.glyphs {
        if let Some(ref mask) = g.mask {
            let dx = (x + g.x).floor() as i32 + mask.x;
            let dy = (y + g.baseline_y).round() as i32 + mask.y;
            blit_mask_with_fill(
                fb,
                mask,
                dx,
                dy,
                &fill,
                x + layout.min_x,
                y + layout.min_y,
                grad_w,
                grad_h,
                opacity,
                blend,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_bar_race(
    fb: &mut FrameBuffer,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    title: &str,
    unit: &str,
    series: &[ChartSeries],
    time_labels: &[String],
    progress: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let n = series.len();
    let top_pad = if title.is_empty() { 48.0 } else { 96.0 };
    let bot_pad = 82.0;
    let label_col_w = (w * 0.27).clamp(245.0, 380.0);
    let val_col_w = (w * 0.14).clamp(130.0, 210.0);
    let plot_x = ox + label_col_w;
    let plot_y = oy + top_pad;
    let plot_w = (w - label_col_w - val_col_w).max(120.0);
    let plot_h = (h - top_pad - bot_pad).max(100.0);

    if !title.is_empty() {
        draw_chart_text(
            fb,
            title,
            ox + 8.0,
            oy + 24.0,
            30.0,
            700,
            Rgba8::new(248, 250, 252, 255),
            TextAlign::Left,
            false,
            false,
            opacity,
            blend,
        );
    }

    // Current interpolated values + dynamic smooth upper bound
    let cur_vals: Vec<f32> = series
        .iter()
        .map(|s| sample_series(&s.values, progress).max(0.0))
        .collect();
    let max_val = cur_vals
        .iter()
        .copied()
        .fold(1.0f32, f32::max)
        .max(1.0);
    let axis_max = nice_ceil(max_val * 1.06);

    // Subtle vertical gridlines & axis ticks
    let ticks = 4usize;
    let grid_stroke = Stroke {
        color: Rgba8::new(255, 255, 255, 24),
        width: 1.25,
    };
    for t_idx in 0..=ticks {
        let frac = t_idx as f32 / ticks as f32;
        let gx = plot_x + frac * plot_w;
        draw_line_direct(fb, gx, plot_y - 8.0, gx, plot_y + plot_h, grid_stroke, opacity, blend);
        let tick_val = axis_max * frac;
        let tick_str = format_number_scaled(tick_val, "", axis_max);
        draw_chart_text(
            fb,
            &tick_str,
            gx,
            plot_y - 26.0,
            18.0,
            500,
            Rgba8::new(148, 163, 184, 215),
            TextAlign::Center,
            true,
            true,
            opacity,
            blend,
        );
    }

    // Smooth continuous rank positions (pure functional pairwise sigmoid -> butter-smooth overtakes!)
    let temp = (max_val * 0.014).max(0.25);
    let slot_h = plot_h / n.max(1) as f32;
    let bar_h = (slot_h * 0.62).clamp(18.0, 56.0);
    let bar_r = (bar_h * 0.28).min(14.0);

    for (i, s) in series.iter().enumerate() {
        let vi = cur_vals[i];
        let mut rank = 0.0f32;
        for (j, &vj) in cur_vals.iter().enumerate() {
            if i != j {
                let diff = (vj - vi) / temp;
                // Deterministic tie-breaker when values are identical
                let tie = if j < i { 0.001 } else { -0.001 };
                rank += 1.0 / (1.0 + (-(diff + tie)).exp());
            }
        }
        let cy = plot_y + (rank + 0.5) * slot_h;
        let frac = (vi / axis_max).clamp(0.0, 1.0);
        let bw = (frac * plot_w).max(6.0);

        // Rich bar gradient: slightly deeper left tail -> luminous vibrant right leading edge
        let c_tail = Rgba8::new(
            ((s.color.r as f32) * 0.58) as u8,
            ((s.color.g as f32) * 0.58) as u8,
            ((s.color.b as f32) * 0.65) as u8,
            230,
        );
        let c_head = Rgba8::new(
            s.color.r.saturating_add(24),
            s.color.g.saturating_add(24),
            s.color.b.saturating_add(24),
            255,
        );
        let bar_fill = Fill::LinearGradient {
            angle_deg: 0.0,
            stops: vec![
                GradientStop { offset: 0.0, color: c_tail },
                GradientStop { offset: 0.85, color: s.color },
                GradientStop { offset: 1.0, color: c_head },
            ],
        };
        let bar_stroke = Some(Stroke {
            color: Rgba8::new(255, 255, 255, 42),
            width: 1.0,
        });

        draw_rounded_rect_direct(
            fb,
            plot_x + bw * 0.5,
            cy,
            bw,
            bar_h,
            bar_r,
            &bar_fill,
            bar_stroke,
            opacity,
            blend,
        );

        // Crisp subtle highlight cap at leading right edge
        if bw > 24.0 {
            let cap_fill = Fill::solid(Rgba8::new(255, 255, 255, 110));
            draw_rounded_rect_direct(
                fb,
                plot_x + bw - 4.0,
                cy,
                3.0,
                bar_h * 0.56,
                1.5,
                &cap_fill,
                None,
                opacity,
                BlendMode::Add,
            );
        }

        // Subtle rank numeral on far left + category label right-aligned flush to bar axis
        let disp_rank = (rank.round() as usize + 1).min(n);
        draw_chart_text(
            fb,
            &format!("{disp_rank:02}"),
            ox + 12.0,
            cy,
            16.0,
            600,
            if disp_rank == 1 {
                Rgba8::new(165, 180, 252, 230)
            } else {
                Rgba8::new(100, 116, 139, 180)
            },
            TextAlign::Left,
            true,
            true,
            opacity,
            blend,
        );

        draw_chart_text(
            fb,
            &s.label,
            plot_x - 20.0,
            cy,
            (bar_h * 0.52).clamp(18.0, 26.0),
            600,
            Rgba8::new(241, 245, 249, 255),
            TextAlign::Right,
            false,
            false,
            opacity,
            blend,
        );

        // Right live tabular value counter (consistent integer/decimal formatting across all bars!)
        let val_str = format_number_scaled(vi, unit, axis_max);
        draw_chart_text(
            fb,
            &val_str,
            plot_x + bw + 16.0,
            cy,
            (bar_h * 0.48).clamp(18.0, 24.0),
            600,
            Rgba8::new(226, 232, 240, 245),
            TextAlign::Left,
            true,
            true,
            opacity,
            blend,
        );
    }

    // Bottom timeline scrubber + dynamic era/year watermark
    let track_y = oy + h - 34.0;
    let track_bg = Fill::solid(Rgba8::new(255, 255, 255, 26));
    draw_rounded_rect_direct(
        fb,
        plot_x + plot_w * 0.5,
        track_y,
        plot_w,
        5.0,
        2.5,
        &track_bg,
        None,
        opacity,
        blend,
    );
    let fill_w = (plot_w * progress.clamp(0.0, 1.0)).max(5.0);
    let scrub_fill = Fill::LinearGradient {
        angle_deg: 0.0,
        stops: vec![
            GradientStop {
                offset: 0.0,
                color: Rgba8::new(99, 102, 241, 255),
            },
            GradientStop {
                offset: 1.0,
                color: Rgba8::new(56, 189, 248, 255),
            },
        ],
    };
    draw_rounded_rect_direct(
        fb,
        plot_x + fill_w * 0.5,
        track_y,
        fill_w,
        5.0,
        2.5,
        &scrub_fill,
        None,
        opacity,
        blend,
    );
    // Glowing knob
    let knob = Fill::solid(Rgba8::new(248, 250, 252, 255));
    draw_rounded_rect_direct(
        fb,
        plot_x + fill_w,
        track_y,
        14.0,
        14.0,
        7.0,
        &knob,
        None,
        opacity,
        blend,
    );

    if !time_labels.is_empty() {
        let idx = ((progress.clamp(0.0, 1.0) * (time_labels.len() - 1) as f32).round() as usize)
            .min(time_labels.len() - 1);
        draw_chart_text(
            fb,
            &time_labels[idx],
            ox + w - 16.0,
            oy + h - 68.0,
            56.0,
            700,
            Rgba8::new(255, 255, 255, 48),
            TextAlign::Right,
            true,
            false,
            opacity,
            blend,
        );
        // Timeline start/end labels
        draw_chart_text(
            fb,
            &time_labels[0],
            plot_x,
            track_y + 18.0,
            14.0,
            500,
            Rgba8::new(148, 163, 184, 180),
            TextAlign::Left,
            true,
            true,
            opacity,
            blend,
        );
        draw_chart_text(
            fb,
            time_labels.last().unwrap(),
            plot_x + plot_w,
            track_y + 18.0,
            14.0,
            500,
            Rgba8::new(148, 163, 184, 180),
            TextAlign::Right,
            true,
            true,
            opacity,
            blend,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line_area(
    fb: &mut FrameBuffer,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    title: &str,
    unit: &str,
    series: &[ChartSeries],
    time_labels: &[String],
    filled_area: bool,
    progress: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let top_pad = if title.is_empty() { 54.0 } else { 104.0 };
    let left_pad = 78.0;
    let right_pad = 36.0;
    let bot_pad = 54.0;
    let plot_x = ox + left_pad;
    let plot_y = oy + top_pad;
    let plot_w = (w - left_pad - right_pad).max(100.0);
    let plot_h = (h - top_pad - bot_pad).max(100.0);

    if !title.is_empty() {
        draw_chart_text(
            fb,
            title,
            ox + 12.0,
            oy + 22.0,
            26.0,
            700,
            Rgba8::new(248, 250, 252, 255),
            TextAlign::Left,
            false,
            false,
            opacity,
            blend,
        );
    }

    let max_val = series
        .iter()
        .flat_map(|s| s.values.iter().copied())
        .fold(1.0f32, f32::max);
    let axis_max = nice_ceil(max_val * 1.1);
    let reveal = progress.clamp(0.02, 1.0);

    // Clean top live legend strip (never clips off the right plot edge!)
    let mut leg_x = ox + 14.0;
    let leg_y = oy + 62.0;
    for s in series {
        let cur_v = sample_series(&s.values, reveal);
        let sw_fill = Fill::solid(s.color);
        draw_rounded_rect_direct(fb, leg_x + 6.0, leg_y, 12.0, 12.0, 6.0, &sw_fill, None, opacity, blend);
        let txt = format!("{} {}", s.label, format_number_scaled(cur_v, unit, axis_max));
        draw_chart_text(
            fb,
            &txt,
            leg_x + 20.0,
            leg_y,
            17.0,
            600,
            Rgba8::new(226, 232, 240, 240),
            TextAlign::Left,
            true,
            true,
            opacity,
            blend,
        );
        leg_x += (txt.chars().count() as f32 * 11.5 + 48.0).min(w * 0.48);
    }

    // Horizontal gridlines
    let grid = Stroke {
        color: Rgba8::new(255, 255, 255, 22),
        width: 1.0,
    };
    for t in 0..=4 {
        let frac = t as f32 / 4.0;
        let gy = plot_y + plot_h * (1.0 - frac);
        draw_line_direct(fb, plot_x, gy, plot_x + plot_w, gy, grid, opacity, blend);
        draw_chart_text(
            fb,
            &format_number_scaled(axis_max * frac, "", axis_max),
            plot_x - 14.0,
            gy,
            16.0,
            500,
            Rgba8::new(148, 163, 184, 210),
            TextAlign::Right,
            true,
            true,
            opacity,
            blend,
        );
    }

    let samples = 48usize;

    for s in series {
        if s.values.len() < 2 {
            continue;
        }
        let mut pts = Vec::with_capacity(samples + 1);
        for k in 0..=samples {
            let u = (k as f32 / samples as f32) * reveal;
            let v = sample_series(&s.values, u);
            let px = plot_x + u * plot_w;
            let py = plot_y + plot_h * (1.0 - (v / axis_max).clamp(0.0, 1.0));
            pts.push((px, py));
        }

        if filled_area && pts.len() >= 2 {
            let mut area_path = Path::new();
            area_path.move_to(pts[0].0, plot_y + plot_h);
            for &(px, py) in &pts {
                area_path.line_to(px, py);
            }
            area_path.line_to(pts.last().unwrap().0, plot_y + plot_h);
            area_path.close();
            if let Some(mask) = rasterize_path(&area_path, fb.width, fb.height, FillRule::NonZero) {
                let area_fill = Fill::LinearGradient {
                    angle_deg: 90.0,
                    stops: vec![
                        GradientStop {
                            offset: 0.0,
                            color: Rgba8::new(s.color.r, s.color.g, s.color.b, 105),
                        },
                        GradientStop {
                            offset: 1.0,
                            color: Rgba8::new(s.color.r, s.color.g, s.color.b, 8),
                        },
                    ],
                };
                blit_mask_with_fill(
                    fb, &mask, mask.x, mask.y, &area_fill, plot_x, plot_y, plot_w, plot_h,
                    opacity, blend,
                );
            }
        }

        // Analytical stroked line curve
        let mut line_path = Path::new();
        for (idx, &(px, py)) in pts.iter().enumerate() {
            if idx == 0 {
                line_path.move_to(px, py);
            } else {
                line_path.line_to(px, py);
            }
        }
        let outline = line_path.stroke_outline(3.5);
        if let Some(mask) = rasterize_path(&outline, fb.width, fb.height, FillRule::NonZero) {
            let lfill = Fill::solid(s.color);
            blit_mask_with_fill(
                fb, &mask, mask.x, mask.y, &lfill, plot_x, plot_y, plot_w, plot_h, opacity, blend,
            );
        }

        // Glowing cursor dot at live reveal tip
        if let Some(&(tx, ty)) = pts.last() {
            let halo = Fill::solid(Rgba8::new(s.color.r, s.color.g, s.color.b, 110));
            draw_rounded_rect_direct(fb, tx, ty, 22.0, 22.0, 11.0, &halo, None, opacity, BlendMode::Add);
            let dot = Fill::solid(Rgba8::WHITE);
            draw_rounded_rect_direct(fb, tx, ty, 9.0, 9.0, 4.5, &dot, None, opacity, blend);
        }
    }

    if !time_labels.is_empty() {
        let n = time_labels.len();
        for (i, lbl) in time_labels.iter().enumerate() {
            let frac = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
            draw_chart_text(
                fb,
                lbl,
                plot_x + frac * plot_w,
                plot_y + plot_h + 24.0,
                15.0,
                500,
                Rgba8::new(148, 163, 184, 200),
                TextAlign::Center,
                true,
                true,
                opacity,
                blend,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_donut(
    fb: &mut FrameBuffer,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    title: &str,
    unit: &str,
    series: &[ChartSeries],
    progress: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let cx = ox + w * 0.36;
    let cy = oy + h * 0.54;
    let rad = (w.min(h) * 0.34).max(40.0);
    let ring_w = (rad * 0.28).max(16.0);
    let ease = 1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(3);

    let vals: Vec<f32> = series
        .iter()
        .map(|s| sample_series(&s.values, progress).max(0.0))
        .collect();
    let total: f32 = vals.iter().sum::<f32>().max(1e-4);

    let mut angle = -std::f32::consts::FRAC_PI_2;
    let gap = 0.03f32;
    for (i, s) in series.iter().enumerate() {
        let sweep = (vals[i] / total) * std::f32::consts::TAU * ease;
        if sweep > gap * 2.0 {
            let seg = build_arc_strip_path(cx, cy, rad - ring_w * 0.5, rad + ring_w * 0.5, angle + gap * 0.5, angle + sweep - gap * 0.5);
            if let Some(mask) = rasterize_path(&seg, fb.width, fb.height, FillRule::NonZero) {
                let f = Fill::solid(s.color);
                blit_mask_with_fill(fb, &mask, mask.x, mask.y, &f, ox, oy, w, h, opacity, blend);
            }
        }
        angle += sweep;
    }

    // Center total readout
    draw_chart_text(
        fb,
        &format_number(total * ease, unit),
        cx,
        cy - 8.0,
        34.0,
        700,
        Rgba8::new(248, 250, 252, 255),
        TextAlign::Center,
        true,
        true,
        opacity,
        blend,
    );
    if !title.is_empty() {
        draw_chart_text(
            fb,
            title,
            cx,
            cy + 26.0,
            16.0,
            500,
            Rgba8::new(148, 163, 184, 220),
            TextAlign::Center,
            false,
            false,
            opacity,
            blend,
        );
    }

    // Right legend
    let lx = ox + w * 0.66;
    let ly0 = cy - (series.len() as f32 * 40.0) * 0.5 + 20.0;
    for (i, s) in series.iter().enumerate() {
        let ly = ly0 + i as f32 * 42.0;
        let sw_fill = Fill::solid(s.color);
        draw_rounded_rect_direct(fb, lx, ly, 16.0, 16.0, 4.0, &sw_fill, None, opacity, blend);
        let pct = (vals[i] / total) * 100.0;
        draw_chart_text(
            fb,
            &format!("{}  {:.1}%", s.label, pct),
            lx + 22.0,
            ly,
            20.0,
            500,
            Rgba8::new(226, 232, 240, 255),
            TextAlign::Left,
            true,
            false,
            opacity,
            blend,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_kpi(
    fb: &mut FrameBuffer,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    title: &str,
    unit: &str,
    series: &[ChartSeries],
    progress: f32,
    opacity: f32,
    blend: BlendMode,
) {
    let s = &series[0];
    let cur = sample_series(&s.values, progress);
    let max_v = s.values.iter().copied().fold(1.0f32, f32::max);
    let cx = ox + w * 0.5;
    if !title.is_empty() {
        draw_chart_text(
            fb,
            title,
            cx,
            oy + h * 0.22,
            20.0,
            600,
            Rgba8::new(148, 163, 184, 230),
            TextAlign::Center,
            false,
            true,
            opacity,
            blend,
        );
    }
    draw_chart_text(
        fb,
        &format_number_scaled(cur, unit, max_v),
        cx,
        oy + h * 0.54,
        (h * 0.34).clamp(36.0, 96.0),
        700,
        s.color,
        TextAlign::Center,
        true,
        true,
        opacity,
        blend,
    );
    if !s.label.is_empty() {
        draw_chart_text(
            fb,
            &s.label,
            cx,
            oy + h * 0.82,
            20.0,
            500,
            Rgba8::new(203, 213, 225, 220),
            TextAlign::Center,
            false,
            false,
            opacity,
            blend,
        );
    }
}

fn build_arc_strip_path(cx: f32, cy: f32, r_in: f32, r_out: f32, a0: f32, a1: f32) -> Path {
    let steps = (((a1 - a0).abs() * 24.0).ceil() as usize).clamp(8, 64);
    let mut p = Path::new();
    for i in 0..=steps {
        let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
        let (sa, ca) = a.sin_cos();
        let x = cx + ca * r_out;
        let y = cy + sa * r_out;
        if i == 0 {
            p.move_to(x, y);
        } else {
            p.line_to(x, y);
        }
    }
    for i in (0..=steps).rev() {
        let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
        let (sa, ca) = a.sin_cos();
        p.line_to(cx + ca * r_in, cy + sa * r_in);
    }
    p.close();
    p
}

fn nice_ceil(v: f32) -> f32 {
    if v <= 0.0 {
        return 10.0;
    }
    let exp = v.log10().floor();
    let base = 10.0f32.powf(exp);
    let f = v / base;
    let nice = if f <= 1.2 {
        1.2
    } else if f <= 1.5 {
        1.5
    } else if f <= 2.0 {
        2.0
    } else if f <= 2.5 {
        2.5
    } else if f <= 3.0 {
        3.0
    } else if f <= 4.0 {
        4.0
    } else if f <= 5.0 {
        5.0
    } else if f <= 6.0 {
        6.0
    } else if f <= 8.0 {
        8.0
    } else {
        10.0
    };
    nice * base
}

#[cfg(test)]
mod tests {
    use crate::compositor::render_frame;
    use kyne_core::parse_scene;

    #[test]
    fn renders_animated_bar_race_chart() {
        let scene = parse_scene(
            r#"
            canvas 960x540 @60 dur=2.0 bg=#090D18
            chart race type=bar_race x=480 y=270 w=860 h=440 title="Engine FPS Race" unit="fps" labels="2023,2024,2025,2026" data="Kyne GPU:12>45>140>240:#6366F1;FFmpeg:40>44>48>52:#38BDF8;Remotion:8>12>18>22:#F472B6"
            "#,
        )
        .unwrap();
        let fb0 = render_frame(&scene, 0);
        let fb_end = render_frame(&scene, 119);
        let lit0 = fb0.pixels.iter().filter(|p| p.luma() > 0.1).count();
        let lit1 = fb_end.pixels.iter().filter(|p| p.luma() > 0.1).count();
        assert!(lit0 > 1500 && lit1 > 1500, "chart should draw visible bars ({lit0}, {lit1})");
    }
}
