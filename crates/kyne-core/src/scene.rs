use crate::code::CodeLanguage;
use crate::color::{BlendMode, Fill, Rgba8};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Scene {
    pub canvas: CanvasConfig,
    #[serde(default)]
    pub grade: GradeConfig,
    #[serde(default)]
    pub camera: CameraConfig,
    #[serde(default)]
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub animations: Vec<AnimTrack>,
    #[serde(default)]
    pub transitions: Vec<Transition>,
    #[serde(default)]
    pub audio: Vec<AudioTrack>,
    #[serde(default)]
    pub reactions: Vec<AudioReactTrack>,
}

impl Scene {
    pub fn total_frames(&self) -> u32 {
        ((self.canvas.duration * self.canvas.fps as f32).round() as u32).max(1)
    }

    pub fn layer(&self, id: &str) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    pub fn layer_mut(&mut self, id: &str) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    /// Resolve Flexbox-style `row` and `col` auto-layout containers bottom-up (cycle-safe),
    /// assigning clean centered local `(x, y)` coordinates to every direct child of a `Stack`.
    pub fn resolve_auto_layouts(&mut self) {
        let n = self.layers.len();
        if !self
            .layers
            .iter()
            .any(|l| matches!(l.kind, LayerKind::Stack { .. }))
        {
            return;
        }

        let mut id_to_idx = std::collections::HashMap::with_capacity(n);
        for (i, l) in self.layers.iter().enumerate() {
            id_to_idx.insert(l.id.clone(), i);
        }
        let mut children_of: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, l) in self.layers.iter().enumerate() {
            if let Some(ref pid) = l.parent
                && let Some(&pidx) = id_to_idx.get(pid)
                && pidx != i
            {
                children_of[pidx].push(i);
            }
        }

        let mut memo: Vec<Option<(f32, f32)>> = vec![None; n];
        let mut visiting = vec![false; n];

        fn measure(
            idx: usize,
            layers: &[Layer],
            children_of: &[Vec<usize>],
            memo: &mut [Option<(f32, f32)>],
            visiting: &mut [bool],
        ) -> (f32, f32) {
            if let Some(sz) = memo[idx] {
                return sz;
            }
            if visiting[idx] {
                return (0.0, 0.0);
            }
            visiting[idx] = true;
            let l = &layers[idx];
            let sx = l.transform.scale_x.abs().max(0.01);
            let sy = l.transform.scale_y.abs().max(0.01);
            let raw = match &l.kind {
                LayerKind::Stack {
                    direction,
                    gap,
                    pad,
                    ..
                } => {
                    let kids = &children_of[idx];
                    if kids.is_empty() {
                        (0.0, 0.0)
                    } else {
                        let mut sum_w = 0.0f32;
                        let mut max_w = 0.0f32;
                        let mut sum_h = 0.0f32;
                        let mut max_h = 0.0f32;
                        for &c in kids {
                            let (cw, ch) = measure(c, layers, children_of, memo, visiting);
                            sum_w += cw;
                            max_w = max_w.max(cw);
                            sum_h += ch;
                            max_h = max_h.max(ch);
                        }
                        let g = *gap * (kids.len().saturating_sub(1)) as f32;
                        match direction {
                            StackDir::Row => (sum_w + g + 2.0 * *pad, max_h + 2.0 * *pad),
                            StackDir::Col => (max_w + 2.0 * *pad, sum_h + g + 2.0 * *pad),
                        }
                    }
                }
                LayerKind::Rect { w, h, .. }
                | LayerKind::Svg { w, h, .. }
                | LayerKind::Lottie { w, h, .. }
                | LayerKind::Image { w, h, .. }
                | LayerKind::Sequence { w, h, .. }
                | LayerKind::Video { w, h, .. }
                | LayerKind::Chart { w, h, .. }
                | LayerKind::Particles { w, h, .. }
                | LayerKind::Grid { w, h, .. }
                | LayerKind::MeshGradient { w, h, .. }
                | LayerKind::AudioViz { w, h, .. }
                | LayerKind::CodeBlock { w, h, .. } => (*w, *h),
                LayerKind::Circle { radius, .. } => (*radius * 2.0, *radius * 2.0),
                LayerKind::Line { x2, y2, .. } => (
                    (*x2 - l.transform.x).abs().max(2.0),
                    (*y2 - l.transform.y).abs().max(2.0),
                ),
                LayerKind::Text {
                    content,
                    size,
                    tracking,
                    line_height,
                    max_width,
                    ..
                } => estimate_text_box(content, *size, *tracking, *line_height, *max_width),
                LayerKind::Group => {
                    let mut max_w = 0.0f32;
                    let mut max_h = 0.0f32;
                    for &c in &children_of[idx] {
                        let (cw, ch) = measure(c, layers, children_of, memo, visiting);
                        max_w = max_w.max(cw);
                        max_h = max_h.max(ch);
                    }
                    (max_w, max_h)
                }
            };
            visiting[idx] = false;
            let sz = (raw.0 * sx, raw.1 * sy);
            memo[idx] = Some(sz);
            sz
        }

        for i in 0..n {
            measure(i, &self.layers, &children_of, &mut memo, &mut visiting);
        }

        // Assign centered local coordinates to every direct child of each Stack
        for i in 0..n {
            let LayerKind::Stack {
                direction,
                gap,
                align,
                pad,
            } = self.layers[i].kind
            else {
                continue;
            };
            let kids = &children_of[i];
            if kids.is_empty() {
                continue;
            }
            let kid_sizes: Vec<(f32, f32)> = kids
                .iter()
                .map(|&c| memo[c].unwrap_or((0.0, 0.0)))
                .collect();
            let g_total = gap * (kids.len().saturating_sub(1)) as f32;
            match direction {
                StackDir::Row => {
                    let inner_w: f32 = kid_sizes.iter().map(|s| s.0).sum::<f32>() + g_total;
                    let inner_h: f32 = kid_sizes.iter().map(|s| s.1).fold(0.0f32, f32::max);
                    let mut cur_x = -inner_w * 0.5;
                    for (&cidx, &(cw, ch)) in kids.iter().zip(kid_sizes.iter()) {
                        let cx = cur_x + cw * 0.5;
                        let cy = match align {
                            StackAlign::Start => -inner_h * 0.5 + ch * 0.5 + pad * 0.0,
                            StackAlign::Center => 0.0,
                            StackAlign::End => inner_h * 0.5 - ch * 0.5,
                        };
                        self.layers[cidx].transform.x = cx;
                        self.layers[cidx].transform.y = cy;
                        cur_x += cw + gap;
                    }
                }
                StackDir::Col => {
                    let inner_w: f32 = kid_sizes.iter().map(|s| s.0).fold(0.0f32, f32::max);
                    let inner_h: f32 = kid_sizes.iter().map(|s| s.1).sum::<f32>() + g_total;
                    let mut cur_y = -inner_h * 0.5;
                    for (&cidx, &(cw, ch)) in kids.iter().zip(kid_sizes.iter()) {
                        let cy = cur_y + ch * 0.5;
                        let cx = match align {
                            StackAlign::Start => -inner_w * 0.5 + cw * 0.5,
                            StackAlign::Center => 0.0,
                            StackAlign::End => inner_w * 0.5 - cw * 0.5,
                        };
                        self.layers[cidx].transform.x = cx;
                        self.layers[cidx].transform.y = cy;
                        cur_y += ch + gap;
                    }
                }
            }
        }
    }

    /// Smart multi-platform auto-reframe (e.g. 16:9 -> 9:16, 1:1, 4:5).
    /// Full-bleed backdrops (`MeshGradient`, `Grid`, `Particles`, full-canvas plates) expand
    /// to cover the target canvas with zero black bars; root foreground compositions scale
    /// proportionally and stay centered inside the new frame.
    pub fn reframe(&mut self, new_w: u32, new_h: u32) {
        let nw = new_w.clamp(16, 7680);
        let nh = new_h.clamp(16, 4320);
        let ow = self.canvas.width.max(1) as f32;
        let oh = self.canvas.height.max(1) as f32;
        if nw == self.canvas.width && nh == self.canvas.height {
            return;
        }
        let nwf = nw as f32;
        let nhf = nh as f32;
        let fit_s = (nwf / ow).min(nhf / oh);
        let cover_s = (nwf / ow).max(nhf / oh);

        let mut root_ids = Vec::new();
        for l in &mut self.layers {
            if l.parent.is_some() {
                continue;
            }
            let is_backdrop = match &mut l.kind {
                LayerKind::MeshGradient { w, h, .. }
                | LayerKind::Grid { w, h, .. }
                | LayerKind::Particles { w, h, .. }
                    if *w >= ow * 0.75 && *h >= oh * 0.75 =>
                {
                    *w = nwf;
                    *h = nhf;
                    l.transform.x = nwf * 0.5;
                    l.transform.y = nhf * 0.5;
                    true
                }
                LayerKind::Rect { w, h, .. }
                | LayerKind::Image { w, h, .. }
                | LayerKind::Sequence { w, h, .. }
                | LayerKind::Video { w, h, .. }
                    if *w >= ow * 0.88 && *h >= oh * 0.88 =>
                {
                    *w *= cover_s;
                    *h *= cover_s;
                    l.transform.x = nwf * 0.5 + (l.transform.x - ow * 0.5) * cover_s;
                    l.transform.y = nhf * 0.5 + (l.transform.y - oh * 0.5) * cover_s;
                    true
                }
                _ => false,
            };
            if !is_backdrop {
                root_ids.push(l.id.clone());
                l.transform.x = nwf * 0.5 + (l.transform.x - ow * 0.5) * fit_s;
                l.transform.y = nhf * 0.5 + (l.transform.y - oh * 0.5) * fit_s;
                l.transform.scale_x *= fit_s;
                l.transform.scale_y *= fit_s;
                if let LayerKind::Line { x2, y2, .. } = &mut l.kind {
                    *x2 *= fit_s;
                    *y2 *= fit_s;
                }
            }
        }
        for anim in &mut self.animations {
            if root_ids.iter().any(|id| id == &anim.target) {
                match anim.property.as_str() {
                    "x" => {
                        anim.from = nwf * 0.5 + (anim.from - ow * 0.5) * fit_s;
                        anim.to = nwf * 0.5 + (anim.to - ow * 0.5) * fit_s;
                    }
                    "y" => {
                        anim.from = nhf * 0.5 + (anim.from - oh * 0.5) * fit_s;
                        anim.to = nhf * 0.5 + (anim.to - oh * 0.5) * fit_s;
                    }
                    "scale" | "sx" | "sy" => {
                        anim.from *= fit_s;
                        anim.to *= fit_s;
                    }
                    _ => {}
                }
            }
        }
        self.camera.x *= fit_s;
        self.camera.y *= fit_s;
        self.canvas.width = nw;
        self.canvas.height = nh;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanvasConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration: f32,
    pub background: Fill,
    #[serde(default)]
    pub shutter_angle: f32,
    #[serde(default = "default_motion_samples")]
    pub motion_samples: u32,
}

fn default_motion_samples() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

fn default_perspective() -> f32 {
    1200.0
}

fn estimate_text_box(
    content: &str,
    size: f32,
    tracking: f32,
    line_height: f32,
    max_width: Option<f32>,
) -> (f32, f32) {
    let sz = size.max(1.0);
    let lh = line_height.max(0.8);
    let mut lines = 0usize;
    let mut widest = 0.0f32;
    for raw_line in content.split('\n') {
        let mut lw = 0.0f32;
        for ch in raw_line.chars() {
            let adv = if ch as u32 >= 0x2E80 {
                sz * 1.0
            } else if ch.is_ascii_uppercase() || ch == 'W' || ch == 'M' {
                sz * 0.64
            } else if ch == ' ' {
                sz * 0.30
            } else {
                sz * 0.54
            };
            lw += adv + tracking;
        }
        if let Some(mw) = max_width
            && mw > sz
            && lw > mw
        {
            let wrapped = (lw / mw).ceil() as usize;
            lines += wrapped.max(1);
            widest = widest.max(mw);
        } else {
            lines += 1;
            widest = widest.max(lw);
        }
    }
    let h = (lines.max(1) as f32) * sz * lh;
    (widest.max(sz), h)
}

impl CanvasConfig {
    /// Effective temporal shutter accumulation sample count.
    /// Returns `1` (zero overhead fast-path) when `shutter_angle <= 1.0`,
    /// otherwise uses explicit `motion_samples` (`2..=16`) or a smooth default of `6`.
    pub fn effective_motion_samples(&self) -> u32 {
        if self.shutter_angle <= 1.0 {
            1
        } else if self.motion_samples > 1 {
            self.motion_samples.clamp(2, 16)
        } else {
            6
        }
    }
}

impl Default for CanvasConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 60,
            duration: 5.0,
            background: Fill::solid(Rgba8::new(7, 9, 15, 255)),
            shutter_angle: 0.0,
            motion_samples: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToneMap {
    #[default]
    None,
    Aces,
    Agx,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GradeConfig {
    #[serde(default)]
    pub tone_map: ToneMap,
    #[serde(default = "default_one")]
    pub exposure: f32,
    #[serde(default = "default_one")]
    pub contrast: f32,
    #[serde(default = "default_one")]
    pub saturation: f32,
    #[serde(default)]
    pub temperature: f32,
    #[serde(default)]
    pub tint: f32,
    #[serde(default)]
    pub vignette: f32,
    #[serde(default)]
    pub grain: f32,
    #[serde(default)]
    pub chromatic_aberration: f32,
    #[serde(default)]
    pub bloom_intensity: f32,
    #[serde(default = "default_bloom_thresh")]
    pub bloom_threshold: f32,
    #[serde(default = "default_one")]
    pub bloom_anamorphic: f32,
    #[serde(default)]
    pub letterbox: f32,
    #[serde(default)]
    pub lut: Option<String>,
    #[serde(default = "default_one")]
    pub lut_strength: f32,
}

fn default_one() -> f32 {
    1.0
}
fn default_bloom_thresh() -> f32 {
    0.78
}

impl Default for GradeConfig {
    fn default() -> Self {
        Self {
            tone_map: ToneMap::None,
            exposure: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            temperature: 0.0,
            tint: 0.0,
            vignette: 0.0,
            grain: 0.0,
            chromatic_aberration: 0.0,
            bloom_intensity: 0.0,
            bloom_threshold: 0.78,
            bloom_anamorphic: 1.0,
            letterbox: 0.0,
            lut: None,
            lut_strength: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CameraConfig {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    pub rotation_deg: f32,
    pub shake: f32,
}

impl Default for CameraConfig {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
            rotation_deg: 0.0,
            shake: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Transform2D {
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_deg: f32,
    pub anchor_x: f32,
    pub anchor_y: f32,
    #[serde(default)]
    pub rot_x_deg: f32,
    #[serde(default)]
    pub rot_y_deg: f32,
    #[serde(default = "default_perspective")]
    pub perspective: f32,
}

impl Default for Transform2D {
    fn default() -> Self {
        Self {
            x: 960.0,
            y: 540.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            rot_x_deg: 0.0,
            rot_y_deg: 0.0,
            perspective: 1200.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Stroke {
    pub color: Rgba8,
    pub width: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Shadow {
    pub dx: f32,
    pub dy: f32,
    pub blur: f32,
    pub color: Rgba8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    #[default]
    Cover,
    Contain,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    BarRace,
    Line,
    Area,
    Donut,
    Kpi,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartSeries {
    pub label: String,
    pub values: Vec<f32>,
    pub color: Rgba8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParticlesConfig {
    pub count: u32,
    pub color: Rgba8,
    pub min_radius: f32,
    pub max_radius: f32,
    pub speed: f32,
    pub seed: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnterExit {
    pub kind: String,
    pub duration: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextStagger {
    #[default]
    None,
    Char,
    Word,
    Mask,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioVizStyle {
    #[default]
    Bars,
    Wave,
    Ring,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridStyle {
    #[default]
    Dots,
    Lines,
    Perspective,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StackDir {
    #[default]
    Row,
    Col,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StackAlign {
    Start,
    #[default]
    Center,
    End,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayerKind {
    Group,
    Stack {
        direction: StackDir,
        #[serde(default)]
        gap: f32,
        #[serde(default)]
        align: StackAlign,
        #[serde(default)]
        pad: f32,
    },
    Rect {
        w: f32,
        h: f32,
        radius: f32,
        fill: Fill,
        stroke: Option<Stroke>,
    },
    Circle {
        radius: f32,
        fill: Fill,
        stroke: Option<Stroke>,
        arc_start_deg: f32,
        arc_sweep_deg: f32,
    },
    Line {
        x2: f32,
        y2: f32,
        stroke: Stroke,
    },
    Text {
        content: String,
        size: f32,
        weight: u16,
        fill: Fill,
        align: TextAlign,
        tracking: f32,
        line_height: f32,
        max_width: Option<f32>,
        font: Option<String>,
        mono: bool,
        tabular: bool,
        reveal: f32,
        #[serde(default)]
        stagger: TextStagger,
        #[serde(default)]
        karaoke: f32,
        #[serde(default)]
        highlight: Option<Fill>,
        #[serde(default)]
        active_pill: Option<Rgba8>,
        #[serde(default)]
        glow: Option<Shadow>,
    },
    Svg {
        w: f32,
        h: f32,
        source: String,
        is_path_only: bool,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
        #[serde(default)]
        trim_start: f32,
        #[serde(default = "default_one")]
        trim_end: f32,
        #[serde(default)]
        tip_glow: bool,
        #[serde(default)]
        morph_to: Option<String>,
        #[serde(default)]
        morph: f32,
    },
    Lottie {
        src: String,
        w: f32,
        h: f32,
        #[serde(default = "default_true")]
        loop_anim: bool,
        #[serde(default = "default_one")]
        speed: f32,
    },
    Image {
        src: String,
        w: f32,
        h: f32,
        radius: f32,
        fit: FitMode,
    },
    Sequence {
        dir: String,
        pattern: Option<String>,
        fps: f32,
        loop_seq: bool,
        speed: f32,
        w: f32,
        h: f32,
        radius: f32,
        fit: FitMode,
    },
    Video {
        src: String,
        #[serde(default)]
        trim_start: f32,
        #[serde(default)]
        trim_end: Option<f32>,
        #[serde(default = "default_one")]
        speed: f32,
        #[serde(default = "default_true")]
        loop_video: bool,
        w: f32,
        h: f32,
        radius: f32,
        fit: FitMode,
    },
    Chart {
        chart_kind: ChartKind,
        w: f32,
        h: f32,
        title: String,
        unit: String,
        series: Vec<ChartSeries>,
        time_labels: Vec<String>,
    },
    Particles {
        w: f32,
        h: f32,
        config: ParticlesConfig,
    },
    Grid {
        style: GridStyle,
        w: f32,
        h: f32,
        spacing: f32,
        thickness: f32,
        color: Rgba8,
        fade: f32,
        scroll_x: f32,
        scroll_y: f32,
    },
    MeshGradient {
        w: f32,
        h: f32,
        colors: [Rgba8; 4],
        speed: f32,
        scale: f32,
        seed: f32,
    },
    AudioViz {
        style: AudioVizStyle,
        w: f32,
        h: f32,
        bars: u32,
        fill: Fill,
        mirror: bool,
        gain: f32,
    },
    CodeBlock {
        code: String,
        #[serde(default)]
        lang: CodeLanguage,
        #[serde(default)]
        title: Option<String>,
        w: f32,
        h: f32,
        size: f32,
        radius: f32,
        bg: Fill,
        #[serde(default)]
        stroke: Option<Stroke>,
        #[serde(default = "default_one")]
        type_progress: f32,
        #[serde(default = "default_true")]
        cursor: bool,
        #[serde(default = "default_true")]
        line_numbers: bool,
        #[serde(default = "default_true")]
        chrome: bool,
        #[serde(default)]
        focus_lines: Option<String>,
        #[serde(default)]
        diff: bool,
        #[serde(default)]
        diff_lines: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layer {
    pub id: String,
    pub kind: LayerKind,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub transform: Transform2D,
    #[serde(default = "default_one")]
    pub opacity: f32,
    #[serde(default)]
    pub blend: BlendMode,
    #[serde(default)]
    pub start: f32,
    #[serde(default)]
    pub end: Option<f32>,
    #[serde(default)]
    pub z_index: i32,
    #[serde(default)]
    pub blur: f32,
    #[serde(default)]
    pub backdrop_blur: f32,
    #[serde(default)]
    pub shadow: Option<Shadow>,
    #[serde(default)]
    pub enter: Option<EnterExit>,
    #[serde(default)]
    pub exit: Option<EnterExit>,
    #[serde(default)]
    pub mask: Option<String>,
    #[serde(default)]
    pub invert_mask: bool,
}

impl Layer {
    pub fn new(id: impl Into<String>, kind: LayerKind) -> Self {
        Self {
            id: id.into(),
            kind,
            parent: None,
            transform: Transform2D::default(),
            opacity: 1.0,
            blend: BlendMode::Normal,
            start: 0.0,
            end: None,
            z_index: 0,
            blur: 0.0,
            backdrop_blur: 0.0,
            shadow: None,
            enter: None,
            exit: None,
            mask: None,
            invert_mask: false,
        }
    }

    pub fn is_visible_at(&self, t: f32, scene_dur: f32) -> bool {
        let end = self.end.unwrap_or(scene_dur);
        t >= self.start - 1e-5 && t <= end + 1e-5
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Easing {
    #[default]
    Linear,
    InQuad,
    OutQuad,
    InOutQuad,
    InCubic,
    OutCubic,
    InOutCubic,
    OutExpo,
    InOutExpo,
    OutBack,
    InOutSine,
    CubicBezier {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    },
    Spring {
        stiffness: f32,
        damping: f32,
        mass: f32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimTrack {
    pub target: String,
    pub property: String,
    pub from: f32,
    pub to: f32,
    pub start: f32,
    pub end: f32,
    #[serde(default)]
    pub easing: Easing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    Dissolve,
    WipeLeft,
    WipeRight,
    WipeUp,
    SlideLeft,
    ZoomIn,
    ZoomBlur,
    Radial,
    Glitch,
}

impl TransitionKind {
    /// Returns true for true two-scene (outgoing A -> incoming B) composited cinema transitions.
    pub fn is_two_scene(self) -> bool {
        matches!(
            self,
            Self::Dissolve
                | Self::WipeLeft
                | Self::WipeRight
                | Self::WipeUp
                | Self::SlideLeft
                | Self::ZoomIn
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transition {
    pub id: String,
    pub kind: TransitionKind,
    pub start: f32,
    pub end: f32,
    pub target: Option<String>,
    #[serde(default)]
    pub cut: Option<f32>,
}

impl Transition {
    #[inline]
    pub fn cut_time(&self) -> f32 {
        self.cut.unwrap_or((self.start + self.end) * 0.5)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioSynthKind {
    SubHit,
    Whoosh,
    Chime,
    Click,
    Pad,
    Pulse,
    Riser,
    Arp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioTrack {
    pub id: String,
    pub src: Option<String>,
    pub synth: Option<AudioSynthKind>,
    pub start: f32,
    pub duration: Option<f32>,
    pub freq: f32,
    pub volume_db: f32,
    pub pan: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub lowpass_hz: Option<f32>,
    pub highpass_hz: Option<f32>,
}

impl Default for AudioTrack {
    fn default() -> Self {
        Self {
            id: "audio".to_string(),
            src: None,
            synth: None,
            start: 0.0,
            duration: None,
            freq: 220.0,
            volume_db: -6.0,
            pan: 0.0,
            fade_in: 0.02,
            fade_out: 0.05,
            lowpass_hz: None,
            highpass_hz: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioReactSource {
    #[default]
    Beat,
    Bass,
    Energy,
}

fn default_react_smoothing() -> f32 {
    0.16
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioReactTrack {
    pub target: String,
    pub property: String,
    #[serde(default)]
    pub source: AudioReactSource,
    pub min: f32,
    pub max: f32,
    #[serde(default = "default_react_smoothing")]
    pub smoothing: f32,
    #[serde(default)]
    pub start: f32,
    #[serde(default)]
    pub end: Option<f32>,
}
