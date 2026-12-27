//! Pure-Rust zero-dependency Lottie (Bodymovin) JSON subset parser & keyframe evaluator.
//! Supports shape layers (`ty: 4`), layer parenting (`ind`/`parent`), groups (`gr`),
//! Bezier paths (`sh`), rectangles (`rc`), ellipses (`el`), polystars (`sr`), fills (`fl`),
//! strokes (`st`), and static + keyframed transforms (`ks.p`, `ks.s`, `ks.r`, `ks.o`, `ks.a`)
//! with cubic-Bézier (`o`/`i`) easing handles.

use crate::color::Rgba8;
use crate::motion::{Affine2D, eval_cubic_bezier};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};

#[derive(Debug, Clone)]
pub struct LottieAnimation {
    pub width: f32,
    pub height: f32,
    pub fps: f32,
    pub in_point: f32,
    pub out_point: f32,
    pub layers: Vec<LottieLayer>,
}

#[derive(Debug, Clone)]
pub struct LottieLayer {
    pub index: i32,
    pub parent: Option<i32>,
    pub in_point: f32,
    pub out_point: f32,
    pub transform: LottieTransform,
    pub shapes: Vec<LottieItem>,
}

#[derive(Debug, Clone)]
pub struct LottieTransform {
    pub anchor: LottieVec2,
    pub position: LottieVec2,
    pub scale: LottieVec2,
    pub rotation: LottieScalar,
    pub opacity: LottieScalar,
}

#[derive(Debug, Clone)]
pub enum LottieItem {
    Group {
        items: Vec<LottieItem>,
    },
    Path {
        shape: LottieBezierProp,
    },
    Rect {
        position: LottieVec2,
        size: LottieVec2,
        radius: LottieScalar,
    },
    Ellipse {
        position: LottieVec2,
        size: LottieVec2,
    },
    Polystar {
        is_star: bool,
        points: LottieScalar,
        position: LottieVec2,
        rotation: LottieScalar,
        outer_radius: LottieScalar,
        inner_radius: LottieScalar,
    },
    Fill {
        color: LottieColor,
        opacity: LottieScalar,
        even_odd: bool,
    },
    Stroke {
        color: LottieColor,
        width: LottieScalar,
        opacity: LottieScalar,
    },
    Transform(LottieTransform),
}

#[derive(Debug, Clone)]
pub struct LottieKeyframe<T> {
    pub time: f32,
    pub start: T,
    pub end: Option<T>,
    pub hold: bool,
    pub out_x: f32,
    pub out_y: f32,
    pub in_x: f32,
    pub in_y: f32,
}

#[derive(Debug, Clone)]
pub enum LottieScalar {
    Static(f32),
    Animated(Vec<LottieKeyframe<f32>>),
}

#[derive(Debug, Clone)]
pub enum LottieVec2 {
    Static([f32; 2]),
    Animated(Vec<LottieKeyframe<[f32; 2]>>),
}

#[derive(Debug, Clone)]
pub enum LottieColor {
    Static([f32; 4]),
    Animated(Vec<LottieKeyframe<[f32; 4]>>),
}

#[derive(Debug, Clone, Default)]
pub struct LottieBezierData {
    pub closed: bool,
    pub vertices: Vec<[f32; 2]>,
    pub in_tangents: Vec<[f32; 2]>,
    pub out_tangents: Vec<[f32; 2]>,
}

#[derive(Debug, Clone)]
pub enum LottieBezierProp {
    Static(LottieBezierData),
    Animated(Vec<LottieKeyframe<LottieBezierData>>),
}

#[derive(Debug, Clone)]
pub enum LottieGeometry {
    Bezier(LottieBezierData),
    Rect {
        cx: f32,
        cy: f32,
        w: f32,
        h: f32,
        radius: f32,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
    },
    Polystar {
        is_star: bool,
        points: usize,
        cx: f32,
        cy: f32,
        rotation_deg: f32,
        outer_r: f32,
        inner_r: f32,
    },
}

#[derive(Debug, Clone)]
pub struct LottieDrawItem {
    pub transform: Affine2D,
    pub geometry: LottieGeometry,
    pub fill: Option<Rgba8>,
    pub stroke: Option<(Rgba8, f32)>,
    pub opacity: f32,
    pub even_odd: bool,
}

impl LottieAnimation {
    pub fn duration_sec(&self) -> f32 {
        ((self.out_point - self.in_point).max(1.0)) / self.fps.max(1.0)
    }

    /// Evaluate all visible Lottie vector shapes at `local_t_sec` (in composition coordinate space).
    pub fn evaluate_at(&self, local_t_sec: f32, speed: f32, loop_anim: bool) -> Vec<LottieDrawItem> {
        let span = (self.out_point - self.in_point).max(1.0);
        let raw_f = local_t_sec.max(0.0) * speed.max(0.05) * self.fps.max(1.0);
        let frame = if loop_anim {
            self.in_point + raw_f.rem_euclid(span)
        } else {
            (self.in_point + raw_f).min(self.out_point - 0.001).max(self.in_point)
        };

        let mut by_index: HashMap<i32, usize> = HashMap::with_capacity(self.layers.len());
        for (i, l) in self.layers.iter().enumerate() {
            by_index.insert(l.index, i);
        }

        let mut draw_items = Vec::new();
        // Lottie layers are ordered front-to-back in JSON; paint back-to-front!
        for idx in (0..self.layers.len()).rev() {
            let layer = &self.layers[idx];
            if frame < layer.in_point - 1e-4 || frame > layer.out_point + 1e-4 {
                continue;
            }
            // Resolve parent chain transforms safely (cycle-guarded)
            let mut chain = Vec::new();
            let mut cur = Some(idx);
            let mut guard = 0;
            while let Some(ci) = cur {
                if guard > 16 {
                    break;
                }
                guard += 1;
                chain.push(ci);
                cur = self.layers[ci]
                    .parent
                    .and_then(|pid| by_index.get(&pid).copied());
            }
            chain.reverse();

            let mut world = Affine2D::IDENTITY;
            let mut world_op = 1.0f32;
            for &ci in &chain {
                let (m, op) = self.layers[ci].transform.eval(frame);
                world = world.concat(m);
                world_op *= op;
            }
            if world_op <= 1e-4 {
                continue;
            }
            eval_shape_group(&layer.shapes, frame, world, world_op, &mut draw_items);
        }

        draw_items
    }
}

fn eval_shape_group(
    items: &[LottieItem],
    frame: f32,
    parent_xform: Affine2D,
    parent_opacity: f32,
    out: &mut Vec<LottieDrawItem>,
) {
    // Apply group transform (`tr`) if present
    let mut group_xform = parent_xform;
    let mut group_op = parent_opacity;
    for item in items {
        if let LottieItem::Transform(tr) = item {
            let (m, op) = tr.eval(frame);
            group_xform = group_xform.concat(m);
            group_op *= op;
        }
    }
    if group_op <= 1e-4 {
        return;
    }

    // Collect paint styles in this group (Lottie applies fills/strokes to all sibling geometries)
    let mut fill_style: Option<(Rgba8, bool)> = None;
    let mut stroke_style: Option<(Rgba8, f32)> = None;
    for item in items {
        match item {
            LottieItem::Fill {
                color,
                opacity,
                even_odd,
            } => {
                let c = color.eval(frame);
                let a = (opacity.eval(frame) / 100.0).clamp(0.0, 1.0) * c[3];
                fill_style = Some((rgba_from_f32(c[0], c[1], c[2], a), *even_odd));
            }
            LottieItem::Stroke {
                color,
                width,
                opacity,
            } => {
                let c = color.eval(frame);
                let a = (opacity.eval(frame) / 100.0).clamp(0.0, 1.0) * c[3];
                let w = width.eval(frame).max(0.0);
                if w > 0.05 {
                    stroke_style = Some((rgba_from_f32(c[0], c[1], c[2], a), w));
                }
            }
            _ => {}
        }
    }

    // Emit geometries & recurse into nested subgroups (back-to-front per Lottie stacking)
    for item in items.iter().rev() {
        match item {
            LottieItem::Group { items: sub } => {
                eval_shape_group(sub, frame, group_xform, group_op, out);
            }
            LottieItem::Path { shape } => {
                if fill_style.is_some() || stroke_style.is_some() {
                    out.push(LottieDrawItem {
                        transform: group_xform,
                        geometry: LottieGeometry::Bezier(shape.eval(frame)),
                        fill: fill_style.map(|(c, _)| c),
                        stroke: stroke_style,
                        opacity: group_op,
                        even_odd: fill_style.is_some_and(|(_, eo)| eo),
                    });
                }
            }
            LottieItem::Rect {
                position,
                size,
                radius,
            } => {
                if fill_style.is_some() || stroke_style.is_some() {
                    let p = position.eval(frame);
                    let s = size.eval(frame);
                    let r = radius.eval(frame).max(0.0);
                    out.push(LottieDrawItem {
                        transform: group_xform,
                        geometry: LottieGeometry::Rect {
                            cx: p[0],
                            cy: p[1],
                            w: s[0].max(0.0),
                            h: s[1].max(0.0),
                            radius: r,
                        },
                        fill: fill_style.map(|(c, _)| c),
                        stroke: stroke_style,
                        opacity: group_op,
                        even_odd: false,
                    });
                }
            }
            LottieItem::Ellipse { position, size } => {
                if fill_style.is_some() || stroke_style.is_some() {
                    let p = position.eval(frame);
                    let s = size.eval(frame);
                    out.push(LottieDrawItem {
                        transform: group_xform,
                        geometry: LottieGeometry::Ellipse {
                            cx: p[0],
                            cy: p[1],
                            rx: (s[0] * 0.5).max(0.0),
                            ry: (s[1] * 0.5).max(0.0),
                        },
                        fill: fill_style.map(|(c, _)| c),
                        stroke: stroke_style,
                        opacity: group_op,
                        even_odd: false,
                    });
                }
            }
            LottieItem::Polystar {
                is_star,
                points,
                position,
                rotation,
                outer_radius,
                inner_radius,
            } => {
                if fill_style.is_some() || stroke_style.is_some() {
                    let p = position.eval(frame);
                    out.push(LottieDrawItem {
                        transform: group_xform,
                        geometry: LottieGeometry::Polystar {
                            is_star: *is_star,
                            points: (points.eval(frame).round() as i32).clamp(3, 64) as usize,
                            cx: p[0],
                            cy: p[1],
                            rotation_deg: rotation.eval(frame),
                            outer_r: outer_radius.eval(frame).max(0.5),
                            inner_r: inner_radius.eval(frame).max(0.5),
                        },
                        fill: fill_style.map(|(c, _)| c),
                        stroke: stroke_style,
                        opacity: group_op,
                        even_odd: false,
                    });
                }
            }
            LottieItem::Fill { .. } | LottieItem::Stroke { .. } | LottieItem::Transform(_) => {}
        }
    }
}

fn rgba_from_f32(r: f32, g: f32, b: f32, a: f32) -> Rgba8 {
    Rgba8::new(
        (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
    )
}

impl LottieTransform {
    fn eval(&self, frame: f32) -> (Affine2D, f32) {
        let a = self.anchor.eval(frame);
        let p = self.position.eval(frame);
        let s = self.scale.eval(frame);
        let r = self.rotation.eval(frame);
        let o = (self.opacity.eval(frame) / 100.0).clamp(0.0, 1.0);
        let m = Affine2D::translate(p[0], p[1])
            .concat(Affine2D::rotate_deg(r))
            .concat(Affine2D::scale(s[0] / 100.0, s[1] / 100.0))
            .concat(Affine2D::translate(-a[0], -a[1]));
        (m, o)
    }
}

fn eval_keyframes<T, F>(kfs: &[LottieKeyframe<T>], frame: f32, lerp_fn: F) -> T
where
    T: Clone,
    F: Fn(&T, &T, f32) -> T,
{
    if kfs.len() == 1 || frame <= kfs[0].time {
        return kfs[0].start.clone();
    }
    for i in 0..kfs.len() {
        let kf = &kfs[i];
        let next = kfs.get(i + 1);
        if let Some(nkf) = next {
            if frame < nkf.time {
                if kf.hold {
                    return kf.start.clone();
                }
                let span = (nkf.time - kf.time).max(1e-5);
                let u = ((frame - kf.time) / span).clamp(0.0, 1.0);
                let eased = eval_cubic_bezier(u, kf.out_x, kf.out_y, kf.in_x, kf.in_y);
                let target = kf.end.as_ref().unwrap_or(&nkf.start);
                return lerp_fn(&kf.start, target, eased);
            }
        } else {
            return kf.end.as_ref().unwrap_or(&kf.start).clone();
        }
    }
    kfs.last().unwrap().start.clone()
}

impl LottieScalar {
    pub fn eval(&self, frame: f32) -> f32 {
        match self {
            Self::Static(v) => *v,
            Self::Animated(kfs) if !kfs.is_empty() => {
                eval_keyframes(kfs, frame, |a, b, t| a + (b - a) * t)
            }
            Self::Animated(_) => 0.0,
        }
    }
}

impl LottieVec2 {
    pub fn eval(&self, frame: f32) -> [f32; 2] {
        match self {
            Self::Static(v) => *v,
            Self::Animated(kfs) if !kfs.is_empty() => eval_keyframes(kfs, frame, |a, b, t| {
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            }),
            Self::Animated(_) => [0.0, 0.0],
        }
    }
}

impl LottieColor {
    pub fn eval(&self, frame: f32) -> [f32; 4] {
        match self {
            Self::Static(c) => *c,
            Self::Animated(kfs) if !kfs.is_empty() => eval_keyframes(kfs, frame, |a, b, t| {
                [
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                    a[3] + (b[3] - a[3]) * t,
                ]
            }),
            Self::Animated(_) => [1.0, 1.0, 1.0, 1.0],
        }
    }
}

impl LottieBezierProp {
    pub fn eval(&self, frame: f32) -> LottieBezierData {
        match self {
            Self::Static(d) => d.clone(),
            Self::Animated(kfs) if !kfs.is_empty() => {
                eval_keyframes(kfs, frame, |a, b, t| {
                    let n = a.vertices.len().min(b.vertices.len());
                    let mut vertices = Vec::with_capacity(n);
                    let mut in_tangents = Vec::with_capacity(n);
                    let mut out_tangents = Vec::with_capacity(n);
                    for i in 0..n {
                        let va = a.vertices[i];
                        let vb = b.vertices[i];
                        vertices.push([va[0] + (vb[0] - va[0]) * t, va[1] + (vb[1] - va[1]) * t]);
                        let ia = a.in_tangents.get(i).copied().unwrap_or([0.0, 0.0]);
                        let ib = b.in_tangents.get(i).copied().unwrap_or([0.0, 0.0]);
                        in_tangents.push([ia[0] + (ib[0] - ia[0]) * t, ia[1] + (ib[1] - ia[1]) * t]);
                        let oa = a.out_tangents.get(i).copied().unwrap_or([0.0, 0.0]);
                        let ob = b.out_tangents.get(i).copied().unwrap_or([0.0, 0.0]);
                        out_tangents
                            .push([oa[0] + (ob[0] - oa[0]) * t, oa[1] + (ob[1] - oa[1]) * t]);
                    }
                    LottieBezierData {
                        closed: a.closed || b.closed,
                        vertices,
                        in_tangents,
                        out_tangents,
                    }
                })
            }
            Self::Animated(_) => LottieBezierData::default(),
        }
    }
}

/// Parse a Lottie JSON string into a structured `LottieAnimation`.
pub fn parse_lottie_json(input: &str) -> Result<LottieAnimation, String> {
    let root: Value =
        serde_json::from_str(input).map_err(|e| format!("invalid Lottie JSON: {e}"))?;
    let width = val_f32(root.get("w"), 512.0).max(1.0);
    let height = val_f32(root.get("h"), 512.0).max(1.0);
    let fps = val_f32(root.get("fr"), 60.0).clamp(1.0, 240.0);
    let in_point = val_f32(root.get("ip"), 0.0);
    let out_point = val_f32(root.get("op"), in_point + fps).max(in_point + 1.0);

    let mut layers = Vec::new();
    if let Some(arr) = root.get("layers").and_then(Value::as_array) {
        for (idx, lv) in arr.iter().enumerate() {
            let ty = lv.get("ty").and_then(Value::as_i64).unwrap_or(-1);
            // Support Shape Layers (`ty == 4`) and Null Transform Layers (`ty == 3` for parenting)
            if ty != 4 && ty != 3 {
                continue;
            }
            let index = lv
                .get("ind")
                .and_then(Value::as_i64)
                .map_or(idx as i32 + 1, |v| v as i32);
            let parent = lv
                .get("parent")
                .and_then(Value::as_i64)
                .map(|v| v as i32);
            let lip = val_f32(lv.get("ip"), in_point);
            let lop = val_f32(lv.get("op"), out_point);
            let transform = parse_transform(lv.get("ks"));
            let shapes = lv
                .get("shapes")
                .and_then(Value::as_array)
                .map(|s| parse_shape_items(s))
                .unwrap_or_default();
            layers.push(LottieLayer {
                index,
                parent,
                in_point: lip,
                out_point: lop,
                transform,
                shapes,
            });
        }
    }

    Ok(LottieAnimation {
        width,
        height,
        fps,
        in_point,
        out_point,
        layers,
    })
}

/// Load and cache a Lottie JSON animation from disk (or raw inline JSON).
pub fn load_cached_lottie(src: &str) -> Option<Arc<LottieAnimation>> {
    static LOTTIE_CACHE: OnceLock<RwLock<HashMap<String, Arc<LottieAnimation>>>> = OnceLock::new();
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cache = LOTTIE_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(guard) = cache.read()
        && let Some(hit) = guard.get(trimmed)
    {
        return Some(Arc::clone(hit));
    }

    let anim = if trimmed.starts_with('{') {
        parse_lottie_json(trimmed).ok()?
    } else if Path::new(trimmed).exists() {
        let txt = std::fs::read_to_string(trimmed).ok()?;
        parse_lottie_json(&txt).ok()?
    } else {
        return None;
    };

    let arc = Arc::new(anim);
    if let Ok(mut guard) = cache.write() {
        if guard.len() > 64 {
            guard.clear();
        }
        guard.insert(trimmed.to_string(), Arc::clone(&arc));
    }
    Some(arc)
}

fn val_f32(v: Option<&Value>, default: f32) -> f32 {
    v.and_then(Value::as_f64)
        .map(|n| n as f32)
        .filter(|n| n.is_finite())
        .unwrap_or(default)
}

fn extract_handle(obj: Option<&Value>, key: &str, default: f32) -> f32 {
    let Some(v) = obj.and_then(|o| o.get(key)) else {
        return default;
    };
    if let Some(n) = v.as_f64() {
        return (n as f32).clamp(0.0, 1.0);
    }
    if let Some(arr) = v.as_array()
        && let Some(first) = arr.first().and_then(Value::as_f64)
    {
        return (first as f32).clamp(0.0, 1.0);
    }
    default
}

fn parse_scalar_val(v: &Value, default: f32) -> f32 {
    if let Some(n) = v.as_f64() {
        return n as f32;
    }
    if let Some(arr) = v.as_array()
        && let Some(n) = arr.first().and_then(Value::as_f64)
    {
        return n as f32;
    }
    default
}

fn parse_scalar_prop(prop: Option<&Value>, default: f32) -> LottieScalar {
    let Some(p) = prop else {
        return LottieScalar::Static(default);
    };
    let animated = p.get("a").and_then(Value::as_i64).unwrap_or(0) == 1;
    let Some(k) = p.get("k") else {
        return LottieScalar::Static(default);
    };
    if animated
        && let Some(arr) = k.as_array()
        && arr.first().is_some_and(Value::is_object)
    {
        let mut kfs = Vec::with_capacity(arr.len());
        for kf in arr {
            let time = val_f32(kf.get("t"), 0.0);
            let start = kf
                .get("s")
                .map_or(default, |v| parse_scalar_val(v, default));
            let end = kf.get("e").map(|v| parse_scalar_val(v, start));
            let hold = kf.get("h").and_then(Value::as_i64).unwrap_or(0) == 1;
            kfs.push(LottieKeyframe {
                time,
                start,
                end,
                hold,
                out_x: extract_handle(kf.get("o"), "x", 0.33),
                out_y: extract_handle(kf.get("o"), "y", 0.33),
                in_x: extract_handle(kf.get("i"), "x", 0.67),
                in_y: extract_handle(kf.get("i"), "y", 0.67),
            });
        }
        if !kfs.is_empty() {
            return LottieScalar::Animated(kfs);
        }
    }
    LottieScalar::Static(parse_scalar_val(k, default))
}

fn parse_vec2_val(v: &Value, default: [f32; 2]) -> [f32; 2] {
    if let Some(arr) = v.as_array() {
        let x = arr.first().and_then(Value::as_f64).map_or(default[0], |n| n as f32);
        let y = arr.get(1).and_then(Value::as_f64).map_or(default[1], |n| n as f32);
        return [x, y];
    }
    default
}

fn parse_vec2_prop(prop: Option<&Value>, default: [f32; 2]) -> LottieVec2 {
    let Some(p) = prop else {
        return LottieVec2::Static(default);
    };
    let animated = p.get("a").and_then(Value::as_i64).unwrap_or(0) == 1;
    let Some(k) = p.get("k") else {
        return LottieVec2::Static(default);
    };
    if animated
        && let Some(arr) = k.as_array()
        && arr.first().is_some_and(Value::is_object)
    {
        let mut kfs = Vec::with_capacity(arr.len());
        for kf in arr {
            let time = val_f32(kf.get("t"), 0.0);
            let start = kf.get("s").map_or(default, |v| parse_vec2_val(v, default));
            let end = kf.get("e").map(|v| parse_vec2_val(v, start));
            let hold = kf.get("h").and_then(Value::as_i64).unwrap_or(0) == 1;
            kfs.push(LottieKeyframe {
                time,
                start,
                end,
                hold,
                out_x: extract_handle(kf.get("o"), "x", 0.33),
                out_y: extract_handle(kf.get("o"), "y", 0.33),
                in_x: extract_handle(kf.get("i"), "x", 0.67),
                in_y: extract_handle(kf.get("i"), "y", 0.67),
            });
        }
        if !kfs.is_empty() {
            return LottieVec2::Animated(kfs);
        }
    }
    LottieVec2::Static(parse_vec2_val(k, default))
}

fn parse_color_val(v: &Value) -> [f32; 4] {
    if let Some(arr) = v.as_array() {
        let mut r = arr.first().and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let mut g = arr.get(1).and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let mut b = arr.get(2).and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let mut a = arr.get(3).and_then(Value::as_f64).unwrap_or(1.0) as f32;
        if r > 1.0 || g > 1.0 || b > 1.0 {
            r /= 255.0;
            g /= 255.0;
            b /= 255.0;
        }
        if a > 1.0 {
            a /= 255.0;
        }
        return [
            r.clamp(0.0, 1.0),
            g.clamp(0.0, 1.0),
            b.clamp(0.0, 1.0),
            a.clamp(0.0, 1.0),
        ];
    }
    [1.0, 1.0, 1.0, 1.0]
}

fn parse_color_prop(prop: Option<&Value>) -> LottieColor {
    let Some(p) = prop else {
        return LottieColor::Static([1.0, 1.0, 1.0, 1.0]);
    };
    let animated = p.get("a").and_then(Value::as_i64).unwrap_or(0) == 1;
    let Some(k) = p.get("k") else {
        return LottieColor::Static([1.0, 1.0, 1.0, 1.0]);
    };
    if animated
        && let Some(arr) = k.as_array()
        && arr.first().is_some_and(Value::is_object)
    {
        let mut kfs = Vec::with_capacity(arr.len());
        for kf in arr {
            let time = val_f32(kf.get("t"), 0.0);
            let start = kf.get("s").map_or([1.0; 4], parse_color_val);
            let end = kf.get("e").map(parse_color_val);
            let hold = kf.get("h").and_then(Value::as_i64).unwrap_or(0) == 1;
            kfs.push(LottieKeyframe {
                time,
                start,
                end,
                hold,
                out_x: extract_handle(kf.get("o"), "x", 0.33),
                out_y: extract_handle(kf.get("o"), "y", 0.33),
                in_x: extract_handle(kf.get("i"), "x", 0.67),
                in_y: extract_handle(kf.get("i"), "y", 0.67),
            });
        }
        if !kfs.is_empty() {
            return LottieColor::Animated(kfs);
        }
    }
    LottieColor::Static(parse_color_val(k))
}

fn parse_point_list(v: Option<&Value>) -> Vec<[f32; 2]> {
    v.and_then(Value::as_array)
        .map(|arr| arr.iter().map(|p| parse_vec2_val(p, [0.0, 0.0])).collect())
        .unwrap_or_default()
}

fn parse_bezier_val(v: &Value) -> LottieBezierData {
    let obj = if let Some(arr) = v.as_array() {
        arr.first().unwrap_or(v)
    } else {
        v
    };
    LottieBezierData {
        closed: obj.get("c").and_then(Value::as_bool).unwrap_or(false),
        vertices: parse_point_list(obj.get("v")),
        in_tangents: parse_point_list(obj.get("i")),
        out_tangents: parse_point_list(obj.get("o")),
    }
}

fn parse_bezier_prop(prop: Option<&Value>) -> LottieBezierProp {
    let Some(p) = prop else {
        return LottieBezierProp::Static(LottieBezierData::default());
    };
    let animated = p.get("a").and_then(Value::as_i64).unwrap_or(0) == 1;
    let Some(k) = p.get("k") else {
        return LottieBezierProp::Static(LottieBezierData::default());
    };
    if animated
        && let Some(arr) = k.as_array()
        && arr.first().is_some_and(|v| v.get("t").is_some())
    {
        let mut kfs = Vec::with_capacity(arr.len());
        for kf in arr {
            let time = val_f32(kf.get("t"), 0.0);
            let start = kf.get("s").map(parse_bezier_val).unwrap_or_default();
            let end = kf.get("e").map(parse_bezier_val);
            let hold = kf.get("h").and_then(Value::as_i64).unwrap_or(0) == 1;
            kfs.push(LottieKeyframe {
                time,
                start,
                end,
                hold,
                out_x: extract_handle(kf.get("o"), "x", 0.33),
                out_y: extract_handle(kf.get("o"), "y", 0.33),
                in_x: extract_handle(kf.get("i"), "x", 0.67),
                in_y: extract_handle(kf.get("i"), "y", 0.67),
            });
        }
        if !kfs.is_empty() {
            return LottieBezierProp::Animated(kfs);
        }
    }
    LottieBezierProp::Static(parse_bezier_val(k))
}

fn parse_transform(ks: Option<&Value>) -> LottieTransform {
    LottieTransform {
        anchor: parse_vec2_prop(ks.and_then(|v| v.get("a")), [0.0, 0.0]),
        position: parse_vec2_prop(ks.and_then(|v| v.get("p")), [0.0, 0.0]),
        scale: parse_vec2_prop(ks.and_then(|v| v.get("s")), [100.0, 100.0]),
        rotation: parse_scalar_prop(ks.and_then(|v| v.get("r")), 0.0),
        opacity: parse_scalar_prop(ks.and_then(|v| v.get("o")), 100.0),
    }
}

fn parse_shape_items(arr: &[Value]) -> Vec<LottieItem> {
    let mut out = Vec::new();
    for item in arr {
        let ty = item.get("ty").and_then(Value::as_str).unwrap_or("");
        match ty {
            "gr" => {
                let sub = item
                    .get("it")
                    .and_then(Value::as_array)
                    .map(|a| parse_shape_items(a))
                    .unwrap_or_default();
                out.push(LottieItem::Group { items: sub });
            }
            "sh" => {
                out.push(LottieItem::Path {
                    shape: parse_bezier_prop(item.get("ks")),
                });
            }
            "rc" => {
                out.push(LottieItem::Rect {
                    position: parse_vec2_prop(item.get("p"), [0.0, 0.0]),
                    size: parse_vec2_prop(item.get("s"), [100.0, 100.0]),
                    radius: parse_scalar_prop(item.get("r"), 0.0),
                });
            }
            "el" => {
                out.push(LottieItem::Ellipse {
                    position: parse_vec2_prop(item.get("p"), [0.0, 0.0]),
                    size: parse_vec2_prop(item.get("s"), [100.0, 100.0]),
                });
            }
            "sr" => {
                let sy = item.get("sy").and_then(Value::as_i64).unwrap_or(1);
                out.push(LottieItem::Polystar {
                    is_star: sy == 1,
                    points: parse_scalar_prop(item.get("pt"), 5.0),
                    position: parse_vec2_prop(item.get("p"), [0.0, 0.0]),
                    rotation: parse_scalar_prop(item.get("r"), 0.0),
                    outer_radius: parse_scalar_prop(item.get("or"), 60.0),
                    inner_radius: parse_scalar_prop(item.get("ir"), 30.0),
                });
            }
            "fl" => {
                let rule = item.get("r").and_then(Value::as_i64).unwrap_or(1);
                out.push(LottieItem::Fill {
                    color: parse_color_prop(item.get("c")),
                    opacity: parse_scalar_prop(item.get("o"), 100.0),
                    even_odd: rule == 2,
                });
            }
            "st" => {
                out.push(LottieItem::Stroke {
                    color: parse_color_prop(item.get("c")),
                    width: parse_scalar_prop(item.get("w"), 2.0),
                    opacity: parse_scalar_prop(item.get("o"), 100.0),
                });
            }
            "tr" => {
                out.push(LottieItem::Transform(parse_transform(Some(item))));
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lottie_json_and_evaluates_cubic_bezier_keyframes() {
        let json = r#"{
            "v": "5.12.2",
            "fr": 60,
            "ip": 0,
            "op": 120,
            "w": 200,
            "h": 200,
            "layers": [
                {
                    "ty": 4,
                    "ind": 1,
                    "ip": 0,
                    "op": 120,
                    "ks": {
                        "a": {"a": 0, "k": [0, 0]},
                        "p": {"a": 1, "k": [
                            {"t": 0, "s": [50, 100], "e": [150, 100], "o": {"x": [0.16], "y": [1.0]}, "i": {"x": [0.3], "y": [1.0]}},
                            {"t": 60, "s": [150, 100]}
                        ]},
                        "s": {"a": 0, "k": [100, 100]},
                        "r": {"a": 1, "k": [
                            {"t": 0, "s": [0], "e": [180], "o": {"x": [0.5], "y": [0.0]}, "i": {"x": [0.5], "y": [1.0]}},
                            {"t": 60, "s": [180]}
                        ]},
                        "o": {"a": 0, "k": 100}
                    },
                    "shapes": [
                        {
                            "ty": "gr",
                            "it": [
                                {"ty": "sr", "sy": 1, "pt": {"a": 0, "k": 5}, "p": {"a": 0, "k": [0, 0]}, "r": {"a": 0, "k": 0}, "or": {"a": 0, "k": 48}, "ir": {"a": 0, "k": 22}},
                                {"ty": "fl", "c": {"a": 0, "k": [0.22, 0.74, 0.97, 1]}, "o": {"a": 0, "k": 100}},
                                {"ty": "tr", "p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}
                            ]
                        }
                    ]
                }
            ]
        }"#;
        let anim = parse_lottie_json(json).expect("valid Lottie JSON parses");
        assert_eq!(anim.width, 200.0);
        assert_eq!(anim.layers.len(), 1);
        let early = anim.evaluate_at(0.0, 1.0, true);
        let mid = anim.evaluate_at(0.5, 1.0, true);
        let end = anim.evaluate_at(1.0, 1.0, true);
        assert_eq!(early.len(), 1);
        assert!((early[0].transform.tx - 50.0).abs() < 1e-2);
        // Cubic Bezier (0.16, 1.0, 0.3, 1.0) accelerates sharply early so mid tx > 125!
        assert!(mid[0].transform.tx > 125.0 && mid[0].transform.tx < 150.0, "mid tx={}", mid[0].transform.tx);
        assert!((end[0].transform.tx - 150.0).abs() < 1e-2);
    }
}
