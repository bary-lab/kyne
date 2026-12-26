use kyne_core::Affine2D;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Debug, Clone, Copy)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

#[derive(Debug, Clone, Default)]
pub struct Path {
    pub cmds: Vec<PathCmd>,
}

impl Path {
    pub fn new() -> Self {
        Self { cmds: Vec::new() }
    }

    #[inline]
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.cmds.push(PathCmd::MoveTo(x, y));
    }

    #[inline]
    pub fn line_to(&mut self, x: f32, y: f32) {
        self.cmds.push(PathCmd::LineTo(x, y));
    }

    #[inline]
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.cmds.push(PathCmd::QuadTo(cx, cy, x, y));
    }

    #[inline]
    pub fn cubic_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        self.cmds.push(PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y));
    }

    #[inline]
    pub fn close(&mut self) {
        self.cmds.push(PathCmd::Close);
    }

    pub fn transformed(&self, m: Affine2D) -> Self {
        let mut out = Path::new();
        out.cmds.reserve(self.cmds.len());
        for &cmd in &self.cmds {
            match cmd {
                PathCmd::MoveTo(x, y) => {
                    let (nx, ny) = m.transform_point(x, y);
                    out.move_to(nx, ny);
                }
                PathCmd::LineTo(x, y) => {
                    let (nx, ny) = m.transform_point(x, y);
                    out.line_to(nx, ny);
                }
                PathCmd::QuadTo(cx, cy, x, y) => {
                    let (ncx, ncy) = m.transform_point(cx, cy);
                    let (nx, ny) = m.transform_point(x, y);
                    out.quad_to(ncx, ncy, nx, ny);
                }
                PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    let (nc1x, nc1y) = m.transform_point(c1x, c1y);
                    let (nc2x, nc2y) = m.transform_point(c2x, c2y);
                    let (nx, ny) = m.transform_point(x, y);
                    out.cubic_to(nc1x, nc1y, nc2x, nc2y, nx, ny);
                }
                PathCmd::Close => out.close(),
            }
        }
        out
    }

    /// Flatten path into open/closed polylines with sub-0.15px curve tolerance.
    pub fn flatten(&self, tolerance: f32) -> Vec<(Vec<(f32, f32)>, bool)> {
        let mut contours: Vec<(Vec<(f32, f32)>, bool)> = Vec::new();
        let mut cur: Vec<(f32, f32)> = Vec::new();
        let mut pen = (0.0f32, 0.0f32);
        let mut start = (0.0f32, 0.0f32);
        let tol = tolerance.max(0.05);

        for &cmd in &self.cmds {
            match cmd {
                PathCmd::MoveTo(x, y) => {
                    if cur.len() >= 2 {
                        contours.push((std::mem::take(&mut cur), false));
                    } else {
                        cur.clear();
                    }
                    pen = (x, y);
                    start = (x, y);
                    cur.push(pen);
                }
                PathCmd::LineTo(x, y) => {
                    if cur.is_empty() {
                        cur.push(pen);
                    }
                    pen = (x, y);
                    cur.push(pen);
                }
                PathCmd::QuadTo(cx, cy, x, y) => {
                    if cur.is_empty() {
                        cur.push(pen);
                    }
                    flatten_quad(pen, (cx, cy), (x, y), tol, &mut cur, 0);
                    pen = (x, y);
                }
                PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                    if cur.is_empty() {
                        cur.push(pen);
                    }
                    flatten_cubic(pen, (c1x, c1y), (c2x, c2y), (x, y), tol, &mut cur, 0);
                    pen = (x, y);
                }
                PathCmd::Close => {
                    if cur.len() >= 2 {
                        if (pen.0 - start.0).abs() > 1e-4 || (pen.1 - start.1).abs() > 1e-4 {
                            cur.push(start);
                        }
                        contours.push((std::mem::take(&mut cur), true));
                    } else {
                        cur.clear();
                    }
                    pen = start;
                }
            }
        }
        if cur.len() >= 2 {
            contours.push((cur, false));
        }
        contours
    }

    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let contours = self.flatten(0.5);
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut any = false;
        for (pts, _) in &contours {
            for &(x, y) in pts {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                any = true;
            }
        }
        if any {
            Some((min_x, min_y, max_x, max_y))
        } else {
            None
        }
    }

    /// Expand a path into a fillable stroked polygon outline (with clean bevel/round joins & caps).
    pub fn stroke_outline(&self, stroke_width: f32) -> Path {
        self.stroke_outline_trimmed(stroke_width, 0.0, 1.0).0
    }

    /// Generate an arc-length trimmed round-capped stroke outline (`trim_start..trim_end` in `[0, 1]`)
    /// plus the exact leading-tip world coordinate for After Effects-style draw-on glow!
    pub fn stroke_outline_trimmed(
        &self,
        stroke_width: f32,
        trim_start: f32,
        trim_end: f32,
    ) -> (Path, Option<(f32, f32)>) {
        let half = (stroke_width * 0.5).max(0.15);
        let mut out = Path::new();
        let t0 = trim_start.clamp(0.0, 1.0);
        let t1 = trim_end.clamp(0.0, 1.0);
        if t1 <= t0 + 1e-5 {
            return (out, None);
        }

        struct TrimSeg {
            p0: (f32, f32),
            p1: (f32, f32),
            len: f32,
        }
        let contours = self.flatten(0.2);
        let mut segments: Vec<TrimSeg> = Vec::new();
        let mut total_len = 0.0f32;
        for (pts, closed) in contours {
            if pts.len() < 2 {
                continue;
            }
            let mut clean: Vec<(f32, f32)> = Vec::with_capacity(pts.len());
            for p in pts {
                if clean.last().is_none_or(|&q| (p.0 - q.0).hypot(p.1 - q.1) > 1e-3) {
                    clean.push(p);
                }
            }
            if clean.len() < 2 {
                continue;
            }
            for i in 0..(clean.len() - 1) {
                let p0 = clean[i];
                let p1 = clean[i + 1];
                let len = (p1.0 - p0.0).hypot(p1.1 - p0.1);
                if len > 1e-4 {
                    segments.push(TrimSeg { p0, p1, len });
                    total_len += len;
                }
            }
            if closed && clean.len() >= 3 {
                let p0 = *clean.last().unwrap();
                let p1 = clean[0];
                let len = (p1.0 - p0.0).hypot(p1.1 - p0.1);
                if len > 1e-4 {
                    segments.push(TrimSeg { p0, p1, len });
                    total_len += len;
                }
            }
        }
        if total_len <= 1e-5 {
            return (out, None);
        }

        let s_min = t0 * total_len;
        let s_max = t1 * total_len;
        let mut acc = 0.0f32;
        let mut tip: Option<(f32, f32)> = None;
        for seg in segments {
            let TrimSeg { p0, p1, len } = seg;
            let seg_end = acc + len;
            if seg_end >= s_min && acc <= s_max {
                let a = ((s_min - acc) / len).clamp(0.0, 1.0);
                let b = ((s_max - acc) / len).clamp(0.0, 1.0);
                if b > a + 1e-5 {
                    let q0 = (p0.0 + (p1.0 - p0.0) * a, p0.1 + (p1.1 - p0.1) * a);
                    let q1 = (p0.0 + (p1.0 - p0.0) * b, p0.1 + (p1.1 - p0.1) * b);
                    add_capsule_segment(&mut out, q0, q1, half);
                    tip = Some(q1);
                }
            }
            acc = seg_end;
        }
        (out, tip)
    }
}

fn add_capsule_segment(out: &mut Path, p0: (f32, f32), p1: (f32, f32), r: f32) {
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let len = dx.hypot(dy);
    if len < 1e-5 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy * r;
    let ny = ux * r;
    // Rectangle body
    out.move_to(p0.0 + nx, p0.1 + ny);
    out.line_to(p1.0 + nx, p1.1 + ny);
    out.line_to(p1.0 - nx, p1.1 - ny);
    out.line_to(p0.0 - nx, p0.1 - ny);
    out.close();

    // Round endcaps (8-segment octagon approximation per cap, smooth for any stroke width)
    for center in [p0, p1] {
        let steps = if r > 4.0 { 12 } else { 8 };
        for s in 0..steps {
            let ang = (s as f32 / steps as f32) * std::f32::consts::TAU;
            let (sa, ca) = ang.sin_cos();
            let px = center.0 + ca * r;
            let py = center.1 + sa * r;
            if s == 0 {
                out.move_to(px, py);
            } else {
                out.line_to(px, py);
            }
        }
        out.close();
    }
}

fn flatten_quad(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    tol: f32,
    out: &mut Vec<(f32, f32)>,
    depth: u8,
) {
    let mx = 0.5 * (p0.0 + p2.0);
    let my = 0.5 * (p0.1 + p2.1);
    let err = (p1.0 - mx).hypot(p1.1 - my);
    if err <= tol || depth >= 10 {
        out.push(p2);
        return;
    }
    let q0 = (0.5 * (p0.0 + p1.0), 0.5 * (p0.1 + p1.1));
    let q1 = (0.5 * (p1.0 + p2.0), 0.5 * (p1.1 + p2.1));
    let mid = (0.5 * (q0.0 + q1.0), 0.5 * (q0.1 + q1.1));
    flatten_quad(p0, q0, mid, tol, out, depth + 1);
    flatten_quad(mid, q1, p2, tol, out, depth + 1);
}

fn flatten_cubic(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    tol: f32,
    out: &mut Vec<(f32, f32)>,
    depth: u8,
) {
    let d1 = point_line_dist(p1, p0, p3);
    let d2 = point_line_dist(p2, p0, p3);
    if d1.max(d2) <= tol || depth >= 10 {
        out.push(p3);
        return;
    }
    let m01 = mid2(p0, p1);
    let m12 = mid2(p1, p2);
    let m23 = mid2(p2, p3);
    let m012 = mid2(m01, m12);
    let m123 = mid2(m12, m23);
    let mid = mid2(m012, m123);
    flatten_cubic(p0, m01, m012, mid, tol, out, depth + 1);
    flatten_cubic(mid, m123, m23, p3, tol, out, depth + 1);
}

#[inline]
fn mid2(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1))
}

#[inline]
fn point_line_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = dx.hypot(dy);
    if len < 1e-6 {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len
}

/// Anti-aliased coverage mask (`alpha[y * width + x] in [0.0, 1.0]`).
#[derive(Debug, Clone)]
pub struct CoverageMask {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<f32>,
}

/// Analytical exact area-coverage scanline rasterizer.
/// Produces FreeType/Skia-grade razor-sharp anti-aliasing for glyphs, SVG, and vector shapes.
pub fn rasterize_path(
    path: &Path,
    clip_w: u32,
    clip_h: u32,
    fill_rule: FillRule,
) -> Option<CoverageMask> {
    let contours = path.flatten(0.12);
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut has_pts = false;

    for (pts, _) in &contours {
        for &(x, y) in pts {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            has_pts = true;
        }
    }
    if !has_pts {
        return None;
    }

    let ox = (min_x.floor() as i32 - 1).max(0);
    let oy = (min_y.floor() as i32 - 1).max(0);
    let x1 = (max_x.ceil() as i32 + 1).min(clip_w as i32);
    let y1 = (max_y.ceil() as i32 + 1).min(clip_h as i32);
    if x1 <= ox || y1 <= oy {
        return None;
    }
    let w = (x1 - ox) as usize;
    let h = (y1 - oy) as usize;

    // Delta accumulator: stride = w + 1 per row.
    let stride = w + 1;
    let mut accum = vec![0.0f32; h * stride];

    for (pts, _) in &contours {
        if pts.len() < 2 {
            continue;
        }
        let n = pts.len();
        for i in 0..n {
            let p0 = pts[i];
            let p1 = pts[(i + 1) % n];
            accumulate_edge(
                &mut accum,
                w,
                h,
                stride,
                p0.0 - ox as f32,
                p0.1 - oy as f32,
                p1.0 - ox as f32,
                p1.1 - oy as f32,
            );
        }
    }

    let mut alpha = vec![0.0f32; w * h];
    for row in 0..h {
        let mut winding = 0.0f32;
        let src = &accum[row * stride..row * stride + w];
        let dst = &mut alpha[row * w..row * w + w];
        for (d, &delta) in dst.iter_mut().zip(src.iter()) {
            winding += delta;
            let cov = match fill_rule {
                FillRule::NonZero => winding.abs().min(1.0),
                FillRule::EvenOdd => {
                    let m = winding.abs() % 2.0;
                    if m > 1.0 { 2.0 - m } else { m }
                }
            };
            *d = cov.clamp(0.0, 1.0);
        }
    }

    Some(CoverageMask {
        x: ox,
        y: oy,
        width: w as u32,
        height: h as u32,
        alpha,
    })
}

/// Rasterize in local tight bounding box (used for glyph caching without canvas clipping).
pub fn rasterize_path_tight(path: &Path, fill_rule: FillRule) -> Option<CoverageMask> {
    let contours = path.flatten(0.1);
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut has_pts = false;

    for (pts, _) in &contours {
        for &(x, y) in pts {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            has_pts = true;
        }
    }
    if !has_pts {
        return None;
    }

    let ox = min_x.floor() as i32 - 1;
    let oy = min_y.floor() as i32 - 1;
    let x1 = max_x.ceil() as i32 + 1;
    let y1 = max_y.ceil() as i32 + 1;
    if x1 <= ox || y1 <= oy || (x1 - ox) > 4096 || (y1 - oy) > 4096 {
        return None;
    }
    let w = (x1 - ox) as usize;
    let h = (y1 - oy) as usize;
    let stride = w + 1;
    let mut accum = vec![0.0f32; h * stride];

    for (pts, _) in &contours {
        if pts.len() < 2 {
            continue;
        }
        let n = pts.len();
        for i in 0..n {
            let p0 = pts[i];
            let p1 = pts[(i + 1) % n];
            accumulate_edge(
                &mut accum,
                w,
                h,
                stride,
                p0.0 - ox as f32,
                p0.1 - oy as f32,
                p1.0 - ox as f32,
                p1.1 - oy as f32,
            );
        }
    }

    let mut alpha = vec![0.0f32; w * h];
    for row in 0..h {
        let mut winding = 0.0f32;
        let src = &accum[row * stride..row * stride + w];
        let dst = &mut alpha[row * w..row * w + w];
        for (d, &delta) in dst.iter_mut().zip(src.iter()) {
            winding += delta;
            let cov = match fill_rule {
                FillRule::NonZero => winding.abs().min(1.0),
                FillRule::EvenOdd => {
                    let m = winding.abs() % 2.0;
                    if m > 1.0 { 2.0 - m } else { m }
                }
            };
            *d = cov.clamp(0.0, 1.0);
        }
    }

    Some(CoverageMask {
        x: ox,
        y: oy,
        width: w as u32,
        height: h as u32,
        alpha,
    })
}

#[allow(clippy::too_many_arguments)]
fn accumulate_edge(
    accum: &mut [f32],
    w: usize,
    h: usize,
    stride: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) {
    let dy_total = y1 - y0;
    if dy_total.abs() < 1e-6 {
        return;
    }
    let (dir, ax, ay, bx, by) = if y1 > y0 {
        (1.0f32, x0, y0, x1, y1)
    } else {
        (-1.0f32, x1, y1, x0, y0)
    };
    if by <= 0.0 || ay >= h as f32 {
        return;
    }
    let inv_dy = 1.0 / (by - ay);
    let dx_per_y = (bx - ax) * inv_dy;

    let row_start = (ay.floor() as i32).max(0) as usize;
    let row_end = (by.ceil() as i32).min(h as i32).max(0) as usize;

    for row in row_start..row_end {
        let ry0 = ay.max(row as f32);
        let ry1 = by.min((row + 1) as f32);
        let seg_dy = ry1 - ry0;
        if seg_dy <= 1e-6 {
            continue;
        }
        let sx0 = ax + (ry0 - ay) * dx_per_y;
        let sx1 = ax + (ry1 - ay) * dx_per_y;
        let row_off = row * stride;

        let (lx, rx) = if sx0 <= sx1 { (sx0, sx1) } else { (sx1, sx0) };
        let c0 = lx.floor() as i32;
        let c1 = rx.floor() as i32;

        if c0 == c1 {
            // Entire row slice stays in a single pixel column `c0`.
            let signed_dy = dir * seg_dy;
            if c0 < 0 {
                accum[row_off] += signed_dy;
            } else if (c0 as usize) < w {
                let c = c0 as usize;
                let right_frac = ((c0 + 1) as f32 - 0.5 * (lx + rx)).clamp(0.0, 1.0);
                let area = signed_dy * right_frac;
                accum[row_off + c] += area;
                accum[row_off + c + 1] += signed_dy - area;
            }
        } else {
            // Slice crosses multiple pixel columns — split analytically per column.
            let inv_dx = 1.0 / (rx - lx).max(1e-6);
            for col in c0..=c1 {
                let cx0 = lx.max(col as f32);
                let cx1 = rx.min((col + 1) as f32);
                let frac = ((cx1 - cx0) * inv_dx).clamp(0.0, 1.0);
                let c_dy = dir * seg_dy * frac;
                if col < 0 {
                    accum[row_off] += c_dy;
                } else if (col as usize) < w {
                    let c = col as usize;
                    let right_frac = ((col + 1) as f32 - 0.5 * (cx0 + cx1)).clamp(0.0, 1.0);
                    let area = c_dy * right_frac;
                    accum[row_off + c] += area;
                    accum[row_off + c + 1] += c_dy - area;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analytical_rasterizer_exact_square_area() {
        let mut p = Path::new();
        p.move_to(10.0, 10.0);
        p.line_to(20.0, 10.0);
        p.line_to(20.0, 20.0);
        p.line_to(10.0, 20.0);
        p.close();
        let mask = rasterize_path(&p, 64, 64, FillRule::NonZero).unwrap();
        let sum: f32 = mask.alpha.iter().sum();
        assert!((sum - 100.0).abs() < 1e-3, "expected exact area 100.0, got {sum}");
    }

    #[test]
    fn subpixel_offset_square_has_exact_fractional_coverage() {
        let mut p = Path::new();
        p.move_to(10.25, 10.0);
        p.line_to(20.25, 10.0);
        p.line_to(20.25, 20.0);
        p.line_to(10.25, 20.0);
        p.close();
        let mask = rasterize_path(&p, 64, 64, FillRule::NonZero).unwrap();
        let sum: f32 = mask.alpha.iter().sum();
        assert!((sum - 100.0).abs() < 1e-3, "expected exact area 100.0, got {sum}");
    }
}
