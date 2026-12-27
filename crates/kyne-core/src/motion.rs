use crate::scene::{
    AnimTrack, AudioReactSource, AudioReactTrack, CameraConfig, Easing, EnterExit, GradeConfig,
    Layer, LayerKind, Scene,
};
use std::collections::HashMap;

/// 2D affine transform matrix:
/// `[a c tx]`
/// `[b d ty]`
/// `[0 0  1]`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine2D {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Default for Affine2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine2D {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    #[inline]
    pub fn translate(tx: f32, ty: f32) -> Self {
        Self {
            tx,
            ty,
            ..Self::IDENTITY
        }
    }

    #[inline]
    pub fn scale(sx: f32, sy: f32) -> Self {
        Self {
            a: sx,
            d: sy,
            ..Self::IDENTITY
        }
    }

    #[inline]
    pub fn rotate_deg(deg: f32) -> Self {
        let r = deg.to_radians();
        let (s, c) = r.sin_cos();
        Self {
            a: c,
            b: s,
            c: -s,
            d: c,
            tx: 0.0,
            ty: 0.0,
        }
    }

    /// Compose `self * rhs` (applies `rhs` first, then `self`).
    #[inline]
    pub fn concat(self, rhs: Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            tx: self.a * rhs.tx + self.c * rhs.ty + self.tx,
            ty: self.b * rhs.tx + self.d * rhs.ty + self.ty,
        }
    }

    #[inline]
    pub fn transform_point(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.tx,
            self.b * x + self.d * y + self.ty,
        )
    }

    #[inline]
    pub fn determinant(self) -> f32 {
        self.a * self.d - self.b * self.c
    }

    #[inline]
    pub fn inverse(self) -> Option<Self> {
        let det = self.determinant();
        if det.abs() < 1e-8 {
            return None;
        }
        let inv = 1.0 / det;
        let a = self.d * inv;
        let b = -self.b * inv;
        let c = -self.c * inv;
        let d = self.a * inv;
        let tx = -(a * self.tx + c * self.ty);
        let ty = -(b * self.tx + d * self.ty);
        Some(Self { a, b, c, d, tx, ty })
    }

    /// Average isotropic pixel scale factor (useful for SDF anti-aliasing width).
    #[inline]
    pub fn approx_scale(self) -> f32 {
        let sx = (self.a * self.a + self.b * self.b).sqrt();
        let sy = (self.c * self.c + self.d * self.d).sqrt();
        ((sx + sy) * 0.5).max(1e-4)
    }

    pub fn from_trs(tx: f32, ty: f32, rot_deg: f32, sx: f32, sy: f32) -> Self {
        Self::translate(tx, ty)
            .concat(Self::rotate_deg(rot_deg))
            .concat(Self::scale(sx, sy))
    }

    /// Transform an axis-aligned local bounding box `[-hw..hw, -hh..hh]` into screen AABB.
    pub fn transform_aabb(self, min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> (f32, f32, f32, f32) {
        let corners = [
            self.transform_point(min_x, min_y),
            self.transform_point(max_x, min_y),
            self.transform_point(min_x, max_y),
            self.transform_point(max_x, max_y),
        ];
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for (x, y) in corners {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        (x0, y0, x1, y1)
    }
}

/// Evaluate easing curve for normalized progress `u in [0, 1]` and elapsed duration `elapsed_sec`.
pub fn eval_easing(easing: Easing, u: f32, elapsed_sec: f32, duration_sec: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    match easing {
        Easing::Linear => t,
        Easing::InQuad => t * t,
        Easing::OutQuad => 1.0 - (1.0 - t) * (1.0 - t),
        Easing::InOutQuad => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(2) * 0.5
            }
        }
        Easing::InCubic => t * t * t,
        Easing::OutCubic => 1.0 - (1.0 - t).powi(3),
        Easing::InOutCubic => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
            }
        }
        Easing::OutExpo => {
            if t >= 1.0 {
                1.0
            } else {
                1.0 - 2.0f32.powf(-10.0 * t)
            }
        }
        Easing::InOutExpo => {
            if t <= 0.0 {
                0.0
            } else if t >= 1.0 {
                1.0
            } else if t < 0.5 {
                2.0f32.powf(20.0 * t - 10.0) * 0.5
            } else {
                (2.0 - 2.0f32.powf(-20.0 * t + 10.0)) * 0.5
            }
        }
        Easing::OutBack => {
            let c1 = 1.70158;
            let c3 = c1 + 1.0;
            1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
        }
        Easing::InOutSine => -((std::f32::consts::PI * t).cos() - 1.0) * 0.5,
        Easing::CubicBezier { x1, y1, x2, y2 } => eval_cubic_bezier(t, x1, y1, x2, y2),
        Easing::Spring {
            stiffness,
            damping,
            mass,
        } => {
            if u <= 0.0 {
                0.0
            } else if u >= 1.0 {
                // Smoothly settle to exact target at track end while letting natural motion run inside.
                let raw_end = eval_spring_analytical(duration_sec.max(0.05), stiffness, damping, mass);
                if (1.0 - raw_end).abs() < 0.05 {
                    1.0
                } else {
                    raw_end
                }
            } else {
                eval_spring_analytical(elapsed_sec.max(0.0), stiffness, damping, mass)
            }
        }
    }
}

/// Exact analytical closed-form damped harmonic oscillator starting at `x(0) = 0, v(0) = 0`
/// moving toward equilibrium `x = 1`.
pub fn eval_spring_analytical(t: f32, stiffness: f32, damping: f32, mass: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let k = stiffness.max(1.0);
    let c = damping.max(0.1);
    let m = mass.max(0.05);
    let omega0 = (k / m).sqrt();
    let zeta = c / (2.0 * (k * m).sqrt());

    if zeta < 0.9999 {
        // Underdamped (classic silky Apple UI bounce)
        let omega_d = omega0 * (1.0 - zeta * zeta).sqrt();
        let decay = (-zeta * omega0 * t).exp();
        let angle = omega_d * t;
        1.0 - decay * (angle.cos() + (zeta * omega0 / omega_d) * angle.sin())
    } else if zeta <= 1.0001 {
        // Critically damped
        let decay = (-omega0 * t).exp();
        1.0 - decay * (1.0 + omega0 * t)
    } else {
        // Overdamped
        let s = (zeta * zeta - 1.0).sqrt();
        let r1 = -omega0 * (zeta - s);
        let r2 = -omega0 * (zeta + s);
        let c2 = r1 / (r1 - r2);
        let c1 = 1.0 - c2;
        1.0 - (c1 * (r1 * t).exp() + c2 * (r2 * t).exp())
    }
}

/// Exact Cubic Bézier timing function `cubic-bezier(x1, y1, x2, y2)` via Newton-Raphson + bisection.
pub fn eval_cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let sample_x = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u
    };
    let sample_dx = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * x1 + 6.0 * inv * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2)
    };
    let sample_y = |u: f32| -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
    };

    let mut u = x;
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..8 {
        let err = sample_x(u) - x;
        if err.abs() < 1e-6 {
            return sample_y(u);
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let dx = sample_dx(u);
        if dx.abs() > 1e-6 {
            let next = u - err / dx;
            if next > lo && next < hi {
                u = next;
                continue;
            }
        }
        u = 0.5 * (lo + hi);
    }
    sample_y(u)
}

#[derive(Debug, Clone)]
pub struct EvaluatedLayer {
    pub layer: Layer,
    pub world_transform: Affine2D,
    pub world_opacity: f32,
    pub local_progress: f32,
}

#[derive(Debug, Clone)]
pub struct EvaluatedFrame {
    pub time: f32,
    pub camera: CameraConfig,
    pub camera_matrix: Affine2D,
    pub grade: GradeConfig,
    pub layers: Vec<EvaluatedLayer>,
}

/// Evaluate all animations, enter/exit presets, hierarchical parent transforms, camera, and grade at time `t`.
pub fn evaluate_scene(scene: &Scene, t: f32) -> EvaluatedFrame {
    evaluate_scene_with_audio(scene, t, |_, _, _| 0.0)
}

/// Evaluate the scene at time `t` with audio-reactive beat/bass/energy modulation (`react` tracks).
pub fn evaluate_scene_with_audio<F>(scene: &Scene, t: f32, sample_audio: F) -> EvaluatedFrame
where
    F: Fn(AudioReactSource, f32, f32) -> f32,
{
    // 1. Evaluate camera tracks + audio reactions
    let mut camera = scene.camera;
    apply_tracks_to_camera(&scene.animations, t, &mut camera);
    apply_reactions_to_camera(&scene.reactions, t, scene.canvas.duration, &sample_audio, &mut camera);

    // Deterministic smooth harmonic micro-shake if camera.shake > 0
    let shake_x = if camera.shake > 0.0 {
        ((t * 17.3).sin() * 0.6 + (t * 31.7).cos() * 0.4) * camera.shake
    } else {
        0.0
    };
    let shake_y = if camera.shake > 0.0 {
        ((t * 19.1).cos() * 0.6 + (t * 27.9).sin() * 0.4) * camera.shake
    } else {
        0.0
    };
    let cx = scene.canvas.width as f32 * 0.5;
    let cy = scene.canvas.height as f32 * 0.5;
    let camera_matrix = Affine2D::translate(cx, cy)
        .concat(Affine2D::scale(camera.zoom, camera.zoom))
        .concat(Affine2D::rotate_deg(-camera.rotation_deg))
        .concat(Affine2D::translate(-cx - camera.x + shake_x, -cy - camera.y + shake_y));

    // 2. Evaluate grade tracks + audio reactions
    let mut grade = scene.grade.clone();
    apply_tracks_to_grade(&scene.animations, t, &mut grade);
    apply_reactions_to_grade(&scene.reactions, t, scene.canvas.duration, &sample_audio, &mut grade);

    // 3. Evaluate per-layer animated properties + audio reactions + enter/exit
    let mut eval_layers: Vec<Layer> = scene.layers.clone();
    let mut id_to_idx: HashMap<String, usize> = HashMap::with_capacity(eval_layers.len());
    for (idx, layer) in eval_layers.iter_mut().enumerate() {
        id_to_idx.insert(layer.id.clone(), idx);
        apply_tracks_to_layer(&scene.animations, t, layer);
        apply_reactions_to_layer(
            &scene.reactions,
            t,
            scene.canvas.duration,
            &sample_audio,
            layer,
        );
        apply_enter_exit(layer, t, scene.canvas.duration);
    }

    // 4. Resolve hierarchical parent-child transforms & opacities safely (cycle-guarded)
    let mut resolved: Vec<EvaluatedLayer> = Vec::with_capacity(eval_layers.len());
    for (idx, layer) in eval_layers.iter().enumerate() {
        let mut chain = Vec::new();
        let mut cur = Some(idx);
        let mut guard = 0;
        while let Some(ci) = cur {
            if guard > 16 {
                break;
            }
            guard += 1;
            chain.push(ci);
            cur = eval_layers[ci]
                .parent
                .as_deref()
                .and_then(|pid| id_to_idx.get(pid).copied());
        }
        chain.reverse();

        let mut world = camera_matrix;
        let mut world_opacity = 1.0f32;
        for &ci in &chain {
            let l = &eval_layers[ci];
            let local = Affine2D::from_trs(
                l.transform.x,
                l.transform.y,
                l.transform.rotation_deg,
                l.transform.scale_x,
                l.transform.scale_y,
            );
            world = world.concat(local);
            world_opacity *= l.opacity.clamp(0.0, 1.0);
        }

        let end = layer.end.unwrap_or(scene.canvas.duration);
        let span = (end - layer.start).max(1e-4);
        let local_progress = ((t - layer.start) / span).clamp(0.0, 1.0);

        resolved.push(EvaluatedLayer {
            layer: layer.clone(),
            world_transform: world,
            world_opacity,
            local_progress,
        });
    }

    // Sort by z_index (stable order preserves authoring stack)
    let mut order: Vec<usize> = (0..resolved.len()).collect();
    order.sort_by_key(|&i| (resolved[i].layer.z_index, i));
    let sorted_layers = order.into_iter().map(|i| resolved[i].clone()).collect();

    EvaluatedFrame {
        time: t,
        camera,
        camera_matrix,
        grade,
        layers: sorted_layers,
    }
}

fn eval_property_tracks(tracks: &[AnimTrack], target: &str, prop: &str, t: f32) -> Option<f32> {
    let mut matching: Vec<&AnimTrack> = tracks
        .iter()
        .filter(|tr| tr.target == target && tr.property == prop)
        .collect();
    if matching.is_empty() {
        return None;
    }
    matching.sort_by(|a, b| a.start.total_cmp(&b.start));

    // Before first track: hold initial `from` if track starts at or after 0 and user animated it.
    if t < matching[0].start {
        return Some(matching[0].from);
    }

    let mut value = matching[0].from;
    for tr in matching {
        if t < tr.start {
            break;
        }
        let dur = (tr.end - tr.start).max(1e-5);
        if t >= tr.end {
            value = tr.to;
        } else {
            let elapsed = t - tr.start;
            let u = (elapsed / dur).clamp(0.0, 1.0);
            let e = eval_easing(tr.easing, u, elapsed, dur);
            value = tr.from + (tr.to - tr.from) * e;
            break;
        }
    }
    Some(value)
}

fn apply_tracks_to_camera(tracks: &[AnimTrack], t: f32, cam: &mut CameraConfig) {
    for target in ["cam", "camera"] {
        if let Some(v) = eval_property_tracks(tracks, target, "x", t) {
            cam.x = v;
        }
        if let Some(v) = eval_property_tracks(tracks, target, "y", t) {
            cam.y = v;
        }
        if let Some(v) = eval_property_tracks(tracks, target, "zoom", t) {
            cam.zoom = v.max(0.05);
        }
        if let Some(v) = eval_property_tracks(tracks, target, "rot", t) {
            cam.rotation_deg = v;
        }
        if let Some(v) = eval_property_tracks(tracks, target, "shake", t) {
            cam.shake = v.max(0.0);
        }
    }
}

fn apply_tracks_to_grade(tracks: &[AnimTrack], t: f32, grade: &mut GradeConfig) {
    if let Some(v) = eval_property_tracks(tracks, "grade", "exp", t) {
        grade.exposure = v.max(0.0);
    }
    if let Some(v) = eval_property_tracks(tracks, "grade", "bloom", t) {
        grade.bloom_intensity = v.max(0.0);
    }
    if let Some(v) = eval_property_tracks(tracks, "grade", "sat", t) {
        grade.saturation = v.max(0.0);
    }
    if let Some(v) = eval_property_tracks(tracks, "grade", "vig", t) {
        grade.vignette = v.clamp(0.0, 1.5);
    }
    if let Some(v) = eval_property_tracks(tracks, "grade", "letterbox", t) {
        grade.letterbox = v.max(0.0);
    }
}

fn apply_tracks_to_layer(tracks: &[AnimTrack], t: f32, layer: &mut Layer) {
    let id = layer.id.clone();
    if let Some(v) = eval_property_tracks(tracks, &id, "x", t) {
        layer.transform.x = v;
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "y", t) {
        layer.transform.y = v;
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "scale", t) {
        layer.transform.scale_x = v;
        layer.transform.scale_y = v;
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "sx", t) {
        layer.transform.scale_x = v;
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "sy", t) {
        layer.transform.scale_y = v;
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "rot", t) {
        layer.transform.rotation_deg = v;
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "rx", t) {
        layer.transform.rot_x_deg = v.clamp(-85.0, 85.0);
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "ry", t) {
        layer.transform.rot_y_deg = v.clamp(-85.0, 85.0);
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "persp", t) {
        layer.transform.perspective = v.clamp(180.0, 10_000.0);
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "opacity", t) {
        layer.opacity = v.clamp(0.0, 1.0);
    }
    if let Some(v) = eval_property_tracks(tracks, &id, "blur", t) {
        layer.blur = v.max(0.0);
    }
    match &mut layer.kind {
        LayerKind::Rect { w, h, radius, .. } => {
            if let Some(v) = eval_property_tracks(tracks, &id, "w", t) {
                *w = v.max(0.0);
            }
            if let Some(v) = eval_property_tracks(tracks, &id, "h", t) {
                *h = v.max(0.0);
            }
            if let Some(v) = eval_property_tracks(tracks, &id, "r", t) {
                *radius = v.max(0.0);
            }
        }
        LayerKind::Circle {
            radius,
            arc_sweep_deg,
            ..
        } => {
            if let Some(v) = eval_property_tracks(tracks, &id, "r", t) {
                *radius = v.max(0.0);
            }
            if let Some(v) = eval_property_tracks(tracks, &id, "arc", t) {
                *arc_sweep_deg = v;
            }
        }
        LayerKind::Text {
            reveal,
            karaoke,
            size,
            ..
        } => {
            if let Some(v) = eval_property_tracks(tracks, &id, "reveal", t) {
                *reveal = v.clamp(0.0, 1.0);
            }
            if let Some(v) = eval_property_tracks(tracks, &id, "karaoke", t) {
                *karaoke = v.clamp(0.0, 1.0);
            }
            if let Some(v) = eval_property_tracks(tracks, &id, "size", t) {
                *size = v.max(4.0);
            }
        }
        LayerKind::Svg {
            trim_start,
            trim_end,
            morph,
            ..
        } => {
            if let Some(v) = eval_property_tracks(tracks, &id, "trim_start", t) {
                *trim_start = v.clamp(0.0, 1.0);
            }
            if let Some(v) = eval_property_tracks(tracks, &id, "trim_end", t) {
                *trim_end = v.clamp(0.0, 1.0);
            }
            if let Some(v) = eval_property_tracks(tracks, &id, "morph", t) {
                *morph = v.clamp(0.0, 1.0);
            }
        }
        LayerKind::CodeBlock {
            type_progress,
            size,
            ..
        } => {
            if let Some(v) = eval_property_tracks(tracks, &id, "type_progress", t)
                .or_else(|| eval_property_tracks(tracks, &id, "progress", t))
                .or_else(|| eval_property_tracks(tracks, &id, "typing", t))
            {
                *type_progress = v.clamp(0.0, 1.0);
            }
            if let Some(v) = eval_property_tracks(tracks, &id, "size", t) {
                *size = v.max(8.0);
            }
        }
        _ => {}
    }
}

fn eval_react_value<F>(
    r: &AudioReactTrack,
    t: f32,
    scene_dur: f32,
    sample_audio: &F,
) -> Option<f32>
where
    F: Fn(AudioReactSource, f32, f32) -> f32,
{
    let end = r.end.unwrap_or(scene_dur);
    if t < r.start - 1e-5 || t > end + 1e-5 {
        return None;
    }
    let env = sample_audio(r.source, t, r.smoothing).clamp(0.0, 1.0);
    Some(r.min + (r.max - r.min) * env)
}

fn apply_reactions_to_camera<F>(
    reactions: &[AudioReactTrack],
    t: f32,
    scene_dur: f32,
    sample_audio: &F,
    cam: &mut CameraConfig,
) where
    F: Fn(AudioReactSource, f32, f32) -> f32,
{
    for r in reactions {
        if r.target != "cam" && r.target != "camera" {
            continue;
        }
        let Some(v) = eval_react_value(r, t, scene_dur, sample_audio) else {
            continue;
        };
        match r.property.as_str() {
            "x" => cam.x = v,
            "y" => cam.y = v,
            "zoom" => cam.zoom = v.max(0.05),
            "rot" => cam.rotation_deg = v,
            "shake" => cam.shake = v.max(0.0),
            _ => {}
        }
    }
}

fn apply_reactions_to_grade<F>(
    reactions: &[AudioReactTrack],
    t: f32,
    scene_dur: f32,
    sample_audio: &F,
    grade: &mut GradeConfig,
) where
    F: Fn(AudioReactSource, f32, f32) -> f32,
{
    for r in reactions {
        if r.target != "grade" {
            continue;
        }
        let Some(v) = eval_react_value(r, t, scene_dur, sample_audio) else {
            continue;
        };
        match r.property.as_str() {
            "exp" => grade.exposure = v.max(0.0),
            "bloom" => grade.bloom_intensity = v.max(0.0),
            "sat" => grade.saturation = v.max(0.0),
            "vig" => grade.vignette = v.clamp(0.0, 1.5),
            "chroma" => grade.chromatic_aberration = v.max(0.0),
            _ => {}
        }
    }
}

fn apply_reactions_to_layer<F>(
    reactions: &[AudioReactTrack],
    t: f32,
    scene_dur: f32,
    sample_audio: &F,
    layer: &mut Layer,
) where
    F: Fn(AudioReactSource, f32, f32) -> f32,
{
    for r in reactions {
        if r.target != layer.id {
            continue;
        }
        let Some(v) = eval_react_value(r, t, scene_dur, sample_audio) else {
            continue;
        };
        match r.property.as_str() {
            "x" => layer.transform.x = v,
            "y" => layer.transform.y = v,
            "scale" => {
                layer.transform.scale_x = v;
                layer.transform.scale_y = v;
            }
            "sx" => layer.transform.scale_x = v,
            "sy" => layer.transform.scale_y = v,
            "rot" => layer.transform.rotation_deg = v,
            "rx" => layer.transform.rot_x_deg = v.clamp(-85.0, 85.0),
            "ry" => layer.transform.rot_y_deg = v.clamp(-85.0, 85.0),
            "opacity" => layer.opacity = v.clamp(0.0, 1.0),
            "blur" => layer.blur = v.max(0.0),
            "r" => match &mut layer.kind {
                LayerKind::Rect { radius, .. } => *radius = v.max(0.0),
                LayerKind::Circle { radius, .. } => *radius = v.max(0.0),
                _ => {}
            },
            "arc" => {
                if let LayerKind::Circle { arc_sweep_deg, .. } = &mut layer.kind {
                    *arc_sweep_deg = v;
                }
            }
            "morph" => {
                if let LayerKind::Svg { morph, .. } = &mut layer.kind {
                    *morph = v.clamp(0.0, 1.0);
                }
            }
            _ => {}
        }
    }
}

fn apply_enter_exit(layer: &mut Layer, t: f32, scene_dur: f32) {
    let end = layer.end.unwrap_or(scene_dur);
    if let Some(enter) = layer.enter.clone() {
        let elapsed = t - layer.start;
        if elapsed < enter.duration {
            let u = (elapsed / enter.duration.max(1e-4)).clamp(0.0, 1.0);
            apply_preset_motion(layer, &enter, u, elapsed, false);
        }
    }
    if let Some(exit) = layer.exit.clone() {
        let remaining = end - t;
        if remaining < exit.duration {
            let u = (remaining / exit.duration.max(1e-4)).clamp(0.0, 1.0);
            apply_preset_motion(layer, &exit, u, remaining, true);
        }
    }
}

fn apply_preset_motion(layer: &mut Layer, spec: &EnterExit, u: f32, elapsed: f32, is_exit: bool) {
    let ease = if is_exit {
        eval_easing(Easing::InCubic, u, elapsed, spec.duration)
    } else {
        eval_easing(
            Easing::CubicBezier {
                x1: 0.16,
                y1: 1.0,
                x2: 0.3,
                y2: 1.0,
            },
            u,
            elapsed,
            spec.duration,
        )
    };
    let inv = 1.0 - ease;
    match spec.kind.as_str() {
        "fade" => {
            layer.opacity *= ease.clamp(0.0, 1.0);
        }
        "slide_up" => {
            layer.opacity *= (u * 1.4).clamp(0.0, 1.0);
            layer.transform.y += inv * 48.0;
        }
        "slide_down" => {
            layer.opacity *= (u * 1.4).clamp(0.0, 1.0);
            layer.transform.y -= inv * 48.0;
        }
        "slide_left" => {
            layer.opacity *= (u * 1.4).clamp(0.0, 1.0);
            layer.transform.x += inv * 64.0;
        }
        "slide_right" => {
            layer.opacity *= (u * 1.4).clamp(0.0, 1.0);
            layer.transform.x -= inv * 64.0;
        }
        "scale_pop" => {
            let sp = if is_exit {
                ease
            } else {
                eval_easing(
                    Easing::Spring {
                        stiffness: 220.0,
                        damping: 19.0,
                        mass: 1.0,
                    },
                    u,
                    elapsed,
                    spec.duration,
                )
            };
            let s = 0.86 + 0.14 * sp;
            layer.transform.scale_x *= s;
            layer.transform.scale_y *= s;
            layer.opacity *= (u * 1.8).clamp(0.0, 1.0);
        }
        "blur_in" => {
            layer.opacity *= ease.clamp(0.0, 1.0);
            layer.blur += inv * 18.0;
        }
        _ => {
            layer.opacity *= ease.clamp(0.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl::parse_scene;

    #[test]
    fn spring_overshoots_and_settles() {
        let v0 = eval_spring_analytical(0.0, 180.0, 14.0, 1.0);
        let peak = (1..100)
            .map(|i| eval_spring_analytical(i as f32 * 0.01, 180.0, 14.0, 1.0))
            .fold(0.0f32, f32::max);
        let v_late = eval_spring_analytical(2.5, 180.0, 14.0, 1.0);
        assert_eq!(v0, 0.0);
        assert!(peak > 1.02, "underdamped spring should overshoot, got {peak}");
        assert!((v_late - 1.0).abs() < 1e-3, "spring should settle at 1.0, got {v_late}");
    }

    #[test]
    fn cubic_bezier_matches_apple_curve() {
        let mid = eval_cubic_bezier(0.5, 0.16, 1.0, 0.3, 1.0);
        assert!(mid > 0.85 && mid < 0.99, "easeOutExpo-like bezier mid={mid}");
        assert_eq!(eval_cubic_bezier(0.0, 0.16, 1.0, 0.3, 1.0), 0.0);
        assert_eq!(eval_cubic_bezier(1.0, 0.16, 1.0, 0.3, 1.0), 1.0);
    }

    #[test]
    fn parent_hierarchy_and_cycle_guard() {
        let scene = parse_scene(
            r#"
            canvas 1920x1080 @60 dur=2.0
            group g1 x=100 y=200 scale=2 opacity=0.5
            rect child x=50 y=0 w=100 h=100 parent=g1
            anim g1.x 100 -> 300 t=0..1 ease=linear
            "#,
        )
        .unwrap();
        let ev = evaluate_scene(&scene, 0.5);
        let child = ev.layers.iter().find(|l| l.layer.id == "child").unwrap();
        let (wx, wy) = child.world_transform.transform_point(0.0, 0.0);
        // g1 at x=200, scale=2 -> child local x=50 => world x = 200 + 50*2 = 300
        assert!((wx - 300.0).abs() < 1e-3, "wx={wx}");
        assert!((wy - 200.0).abs() < 1e-3, "wy={wy}");
        assert!((child.world_opacity - 0.5).abs() < 1e-3);
    }
}
