use crate::color::{BlendMode, Fill, Rgba8};
use crate::scene::{
    AnimTrack, AudioReactSource, AudioReactTrack, AudioSynthKind, AudioTrack, AudioVizStyle,
    ChartKind, ChartSeries, Easing, EnterExit, FitMode, GridStyle, Layer, LayerKind,
    ParticlesConfig, Scene, Shadow, StackAlign, StackDir, Stroke, TextAlign, TextStagger, ToneMap,
    Transition, TransitionKind,
};
use crate::subtitles::{
    SubtitleConfig, SubtitleStyle, parse_subtitles, synthesize_subtitle_layers,
};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

const MAX_INCLUDE_DEPTH: usize = 16;

#[derive(Debug, Clone)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Parse either a Kyne-Pipe `.kyne` script or a JSON `Scene`.
pub fn parse_scene(input: &str) -> Result<Scene, ParseError> {
    parse_scene_with_base(input, None)
}

/// Parse a `.kyne` or JSON scene file from disk, resolving relative `include "..."` directives
/// safely with cycle detection and depth limits.
pub fn parse_scene_from_path(path: &Path) -> Result<Scene, ParseError> {
    let text = std::fs::read_to_string(path).map_err(|e| ParseError {
        line: 1,
        message: format!("read {}: {e}", path.display()),
    })?;
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let base_dir = canon.parent().map(Path::to_path_buf);
    let mut scene = Scene::default();
    let mut vars: HashMap<String, String> = HashMap::new();
    let mut visited = vec![canon];
    let trimmed = text.trim();
    if trimmed.starts_with('{') {
        let mut sc = serde_json::from_str::<Scene>(trimmed).map_err(|e| ParseError {
            line: 1,
            message: format!("invalid JSON scene: {e}"),
        })?;
        sanitize_scene(&mut sc);
        return Ok(sc);
    }
    parse_script_into(
        &text,
        base_dir.as_deref(),
        &mut scene,
        &mut vars,
        &mut visited,
    )?;
    sanitize_scene(&mut scene);
    Ok(scene)
}

fn parse_scene_with_base(input: &str, base_dir: Option<&Path>) -> Result<Scene, ParseError> {
    let trimmed = input.trim();
    if trimmed.starts_with('{') {
        let mut scene = serde_json::from_str::<Scene>(trimmed).map_err(|e| ParseError {
            line: 1,
            message: format!("invalid JSON scene: {e}"),
        })?;
        sanitize_scene(&mut scene);
        return Ok(scene);
    }

    let mut scene = Scene::default();
    let mut vars: HashMap<String, String> = HashMap::new();
    let mut visited = Vec::new();
    parse_script_into(input, base_dir, &mut scene, &mut vars, &mut visited)?;
    sanitize_scene(&mut scene);
    Ok(scene)
}

fn parse_script_into(
    input: &str,
    base_dir: Option<&Path>,
    scene: &mut Scene,
    vars: &mut HashMap<String, String>,
    visited: &mut Vec<PathBuf>,
) -> Result<(), ParseError> {
    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix("let ") {
            if let Some((k, v)) = rest.split_once('=') {
                vars.insert(k.trim().to_string(), v.trim().to_string());
                continue;
            }
            return Err(ParseError {
                line: line_no,
                message: "expected `let name = value`".into(),
            });
        }

        let expanded = expand_vars(line, vars);
        let tokens = tokenize(&expanded).map_err(|msg| ParseError {
            line: line_no,
            message: msg,
        })?;
        if tokens.is_empty() {
            continue;
        }

        match tokens[0].as_str() {
            "include" => {
                let target = tokens.get(1).ok_or_else(|| ParseError {
                    line: line_no,
                    message: "include requires a file path".into(),
                })?;
                if visited.len() >= MAX_INCLUDE_DEPTH {
                    return Err(ParseError {
                        line: line_no,
                        message: format!("include depth exceeded limit ({MAX_INCLUDE_DEPTH})"),
                    });
                }
                let p = Path::new(target);
                let resolved = if p.is_absolute() {
                    p.to_path_buf()
                } else if let Some(base) = base_dir {
                    base.join(p)
                } else {
                    p.to_path_buf()
                };
                let canon = std::fs::canonicalize(&resolved).unwrap_or(resolved);
                if visited.contains(&canon) {
                    return Err(ParseError {
                        line: line_no,
                        message: format!("cyclic include detected: {}", canon.display()),
                    });
                }
                let sub_text = std::fs::read_to_string(&canon).map_err(|e| ParseError {
                    line: line_no,
                    message: format!("include `{}` failed: {e}", canon.display()),
                })?;
                let sub_base = canon.parent().map(Path::to_path_buf);
                visited.push(canon);
                let res =
                    parse_script_into(&sub_text, sub_base.as_deref(), scene, vars, visited);
                visited.pop();
                res?;
            }
            "canvas" => parse_canvas(&tokens[1..], scene, line_no)?,
            "preset" => apply_preset(&tokens[1..], scene, line_no)?,
            "grade" => parse_grade(&tokens[1..], base_dir, scene, line_no)?,
            "cam" | "camera" => parse_camera(&tokens[1..], scene, line_no)?,
            "rect" => scene.layers.push(parse_rect(&tokens[1..], line_no)?),
            "circle" => scene.layers.push(parse_circle(&tokens[1..], line_no)?),
            "line" => scene.layers.push(parse_line(&tokens[1..], line_no)?),
            "text" => scene.layers.push(parse_text(&tokens[1..], line_no)?),
            "svg" => scene.layers.push(parse_svg(&tokens[1..], line_no)?),
            "lottie" => scene.layers.push(parse_lottie(&tokens[1..], base_dir, line_no)?),
            "code_block" | "code" => {
                scene
                    .layers
                    .push(parse_code_block(&tokens[1..], base_dir, false, line_no)?)
            }
            "code_diff" => {
                scene
                    .layers
                    .push(parse_code_block(&tokens[1..], base_dir, true, line_no)?)
            }
            "poly" | "star" => scene.layers.push(parse_poly(&tokens[1..], line_no)?),
            "image" => scene.layers.push(parse_image(&tokens[1..], line_no)?),
            "seq" => scene.layers.push(parse_seq(&tokens[1..], line_no)?),
            "video" => scene.layers.push(parse_video(&tokens[1..], line_no)?),
            "chart" => scene.layers.push(parse_chart(&tokens[1..], line_no)?),
            "particles" => scene.layers.push(parse_particles(&tokens[1..], line_no)?),
            "grid" => scene.layers.push(parse_grid(&tokens[1..], line_no)?),
            "mesh" => scene.layers.push(parse_mesh(&tokens[1..], line_no)?),
            "audio_viz" | "spectrum" | "waveform" => {
                scene.layers.push(parse_audio_viz(&tokens[1..], line_no)?)
            }
            "group" => scene.layers.push(parse_group(&tokens[1..], line_no)?),
            "row" => scene.layers.push(parse_stack(&tokens[1..], StackDir::Row, line_no)?),
            "col" | "column" | "stack" => {
                scene.layers.push(parse_stack(&tokens[1..], StackDir::Col, line_no)?)
            }
            "anim" => scene.animations.push(parse_anim(&tokens[1..], line_no)?),
            "react" => scene.reactions.push(parse_react(&tokens[1..], line_no)?),
            "trans" | "transition" => scene.transitions.push(parse_trans(&tokens[1..], line_no)?),
            "audio" => scene.audio.push(parse_audio(&tokens[1..], line_no)?),
            "subtitles" | "subs" | "captions" => {
                parse_subtitles_directive(&tokens[1..], base_dir, scene, line_no)?;
            }
            other => {
                return Err(ParseError {
                    line: line_no,
                    message: format!("unknown directive `{other}`"),
                });
            }
        }
    }
    Ok(())
}

fn sanitize_f32(v: f32, default: f32, lo: f32, hi: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { default }
}

fn sanitize_scene(scene: &mut Scene) {
    scene.canvas.width = scene.canvas.width.clamp(16, 7680);
    scene.canvas.height = scene.canvas.height.clamp(16, 4320);
    scene.canvas.fps = scene.canvas.fps.clamp(1, 240);
    scene.canvas.duration = sanitize_f32(scene.canvas.duration, 1.0, 0.05, 3600.0);
    scene.canvas.shutter_angle = sanitize_f32(scene.canvas.shutter_angle, 0.0, 0.0, 360.0);
    scene.canvas.motion_samples = scene.canvas.motion_samples.clamp(1, 16);
    for l in &mut scene.layers {
        l.opacity = sanitize_f32(l.opacity, 1.0, 0.0, 1.0);
        l.blur = sanitize_f32(l.blur, 0.0, 0.0, 200.0);
        l.backdrop_blur = sanitize_f32(l.backdrop_blur, 0.0, 0.0, 200.0);
        l.transform.x = sanitize_f32(l.transform.x, 0.0, -50_000.0, 50_000.0);
        l.transform.y = sanitize_f32(l.transform.y, 0.0, -50_000.0, 50_000.0);
        l.transform.scale_x = sanitize_f32(l.transform.scale_x, 1.0, -100.0, 100.0);
        l.transform.scale_y = sanitize_f32(l.transform.scale_y, 1.0, -100.0, 100.0);
        l.transform.rotation_deg = sanitize_f32(l.transform.rotation_deg, 0.0, -36_000.0, 36_000.0);
        l.transform.rot_x_deg = sanitize_f32(l.transform.rot_x_deg, 0.0, -85.0, 85.0);
        l.transform.rot_y_deg = sanitize_f32(l.transform.rot_y_deg, 0.0, -85.0, 85.0);
        l.transform.perspective = sanitize_f32(l.transform.perspective, 1200.0, 180.0, 10_000.0);
    }
    for a in &mut scene.audio {
        a.start = sanitize_f32(a.start, 0.0, 0.0, 3600.0);
        a.duration = a.duration.map(|d| sanitize_f32(d, 0.5, 0.01, 3600.0));
        a.freq = sanitize_f32(a.freq, 220.0, 20.0, 16_000.0);
        a.volume_db = sanitize_f32(a.volume_db, -6.0, -96.0, 12.0);
    }
    scene.resolve_auto_layouts();
}

/// Canonical serialization back to JSON (or readable compact Kyne-Pipe).
pub fn serialize_scene(scene: &Scene) -> String {
    serde_json::to_string_pretty(scene).unwrap_or_else(|_| "{}".to_string())
}

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch == '#' && !in_quotes {
            // Allow hex colors like `#FFFFFF` when preceded by `=`, `,`, `(`, `:`, or whitespace+hex?
            // Comments start at line beginning or after whitespace followed by space/non-hex or `##`.
            let before_is_delim = i == 0 || line[..i].ends_with([' ', '\t']);
            let rest = &line[i + 1..];
            let looks_like_hex = (rest.len() >= 3)
                && rest
                    .chars()
                    .take_while(|c| !c.is_whitespace() && ![',', ')', ':'].contains(c))
                    .all(|c| c.is_ascii_hexdigit())
                && matches!(
                    rest.chars()
                        .take_while(|c| !c.is_whitespace() && ![',', ')', ':'].contains(c))
                        .count(),
                    3 | 4 | 6 | 8
                );
            if before_is_delim && !looks_like_hex {
                return &line[..i];
            }
        }
    }
    line
}

fn expand_vars(line: &str, vars: &HashMap<String, String>) -> String {
    if vars.is_empty() || !line.contains('$') {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
            {
                end += 1;
            }
            if end > start {
                let name = &line[start..end];
                if let Some(val) = vars.get(name) {
                    out.push_str(val);
                    i = end;
                    continue;
                }
            }
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn tokenize(line: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    let mut paren_depth: usize = 0;

    while let Some(ch) = chars.next() {
        if in_quotes {
            match ch {
                '\\' => {
                    if let Some(next) = chars.next() {
                        match next {
                            'n' => cur.push('\n'),
                            't' => cur.push('\t'),
                            '"' => cur.push('"'),
                            '\\' => cur.push('\\'),
                            other => {
                                cur.push('\\');
                                cur.push(other);
                            }
                        }
                    }
                }
                '"' => {
                    in_quotes = false;
                }
                other => cur.push(other),
            }
        } else {
            match ch {
                '"' => {
                    in_quotes = true;
                }
                '(' => {
                    paren_depth += 1;
                    cur.push(ch);
                }
                ')' => {
                    paren_depth = paren_depth.saturating_sub(1);
                    cur.push(ch);
                }
                c if c.is_whitespace() && paren_depth == 0 => {
                    if !cur.is_empty() {
                        tokens.push(std::mem::take(&mut cur));
                    }
                }
                other => cur.push(other),
            }
        }
    }
    if in_quotes {
        return Err("unterminated string literal".into());
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    Ok(tokens)
}

fn parse_kv(tokens: &[String]) -> (Vec<&str>, HashMap<&str, &str>) {
    let mut pos = Vec::new();
    let mut kv = HashMap::new();
    for tok in tokens {
        if let Some((k, v)) = tok.split_once('=')
            && !k.is_empty()
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            kv.insert(k, v);
            continue;
        }
        pos.push(tok.as_str());
    }
    (pos, kv)
}

fn f32_kv(kv: &HashMap<&str, &str>, key: &str, default: f32) -> Result<f32, String> {
    match kv.get(key) {
        Some(v) => {
            let parsed = v
                .parse::<f32>()
                .map_err(|_| format!("invalid number for `{key}={v}`"))?;
            if !parsed.is_finite() {
                return Err(format!("non-finite number for `{key}={v}`"));
            }
            Ok(parsed)
        }
        None => Ok(default),
    }
}

fn parse_range(raw: &str) -> Result<(f32, f32), String> {
    let (a, b) = raw
        .split_once("..")
        .ok_or_else(|| format!("expected range `start..end`, got `{raw}`"))?;
    let s = a.trim().parse::<f32>().map_err(|_| format!("invalid start `{a}`"))?;
    let e = b.trim().parse::<f32>().map_err(|_| format!("invalid end `{b}`"))?;
    if !s.is_finite() || !e.is_finite() {
        return Err(format!("non-finite range `{raw}`"));
    }
    Ok((s, e))
}

fn parse_canvas(tokens: &[String], scene: &mut Scene, line: usize) -> Result<(), ParseError> {
    let (pos, kv) = parse_kv(tokens);
    for p in pos {
        if let Some((w, h)) = p.split_once('x')
            && let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>())
        {
            scene.canvas.width = w.clamp(16, 7680);
            scene.canvas.height = h.clamp(16, 4320);
        } else if let Some(fps_str) = p.strip_prefix('@')
            && let Ok(fps) = fps_str.parse::<u32>()
        {
            scene.canvas.fps = fps.clamp(1, 240);
        }
    }
    if let Some(w) = kv.get("w") {
        scene.canvas.width = w.parse::<u32>().map_err(|_| ParseError {
            line,
            message: format!("invalid canvas width `{w}`"),
        })?.clamp(16, 7680);
    }
    if let Some(h) = kv.get("h") {
        scene.canvas.height = h.parse::<u32>().map_err(|_| ParseError {
            line,
            message: format!("invalid canvas height `{h}`"),
        })?.clamp(16, 4320);
    }
    if let Some(fps) = kv.get("fps") {
        scene.canvas.fps = fps.parse::<u32>().map_err(|_| ParseError {
            line,
            message: format!("invalid fps `{fps}`"),
        })?.clamp(1, 240);
    }
    if let Some(dur) = kv.get("dur").or_else(|| kv.get("duration")) {
        let parsed = dur
            .trim_end_matches('s')
            .parse::<f32>()
            .map_err(|_| ParseError {
                line,
                message: format!("invalid duration `{dur}`"),
            })?;
        if !parsed.is_finite() {
            return Err(ParseError {
                line,
                message: format!("non-finite duration `{dur}`"),
            });
        }
        scene.canvas.duration = parsed.clamp(0.05, 3600.0);
    }
    if let Some(bg) = kv.get("bg") {
        scene.canvas.background = Fill::parse(bg).ok_or_else(|| ParseError {
            line,
            message: format!("invalid bg `{bg}`"),
        })?;
    }
    if let Some(sh) = kv.get("shutter") {
        scene.canvas.shutter_angle = sh.parse::<f32>().unwrap_or(0.0).clamp(0.0, 360.0);
    }
    if let Some(s) = kv.get("samples") {
        scene.canvas.motion_samples = s.parse::<u32>().unwrap_or(1).clamp(1, 16);
    }
    Ok(())
}

fn apply_preset(tokens: &[String], scene: &mut Scene, line: usize) -> Result<(), ParseError> {
    let name = tokens.first().map(String::as_str).unwrap_or("");
    match name {
        "apple-dark" | "linear" => {
            scene.canvas.background =
                Fill::parse("radial(#141B30,#06080E)").unwrap_or_default();
            scene.grade.tone_map = ToneMap::Aces;
            scene.grade.exposure = 1.04;
            scene.grade.contrast = 1.05;
            scene.grade.saturation = 1.06;
            scene.grade.vignette = 0.22;
            scene.grade.grain = 0.012;
            scene.grade.bloom_intensity = 0.28;
            scene.grade.bloom_threshold = 0.72;
            scene.grade.bloom_anamorphic = 1.3;
        }
        "apple-light" | "editorial" => {
            scene.canvas.background =
                Fill::parse("linear(180,#F8FAFC,#E2E8F0)").unwrap_or_default();
            scene.grade.tone_map = ToneMap::None;
            scene.grade.contrast = 1.02;
            scene.grade.vignette = 0.06;
        }
        "cinema" => {
            scene.canvas.background = Fill::solid(Rgba8::new(4, 5, 8, 255));
            scene.grade.tone_map = ToneMap::Agx;
            scene.grade.exposure = 1.06;
            scene.grade.contrast = 1.08;
            scene.grade.saturation = 1.05;
            scene.grade.vignette = 0.34;
            scene.grade.grain = 0.018;
            scene.grade.chromatic_aberration = 0.0022;
            scene.grade.bloom_intensity = 0.42;
            scene.grade.bloom_threshold = 0.68;
            scene.grade.bloom_anamorphic = 2.4;
            scene.grade.letterbox = 2.39;
        }
        other => {
            return Err(ParseError {
                line,
                message: format!("unknown preset `{other}`"),
            });
        }
    }
    Ok(())
}

fn parse_grade(
    tokens: &[String],
    base_dir: Option<&Path>,
    scene: &mut Scene,
    line: usize,
) -> Result<(), ParseError> {
    let (pos, kv) = parse_kv(tokens);
    for p in pos {
        match p {
            "aces" => scene.grade.tone_map = ToneMap::Aces,
            "agx" => scene.grade.tone_map = ToneMap::Agx,
            "none" => scene.grade.tone_map = ToneMap::None,
            _ => {}
        }
    }
    if let Some(tm) = kv.get("tone") {
        scene.grade.tone_map = match *tm {
            "aces" => ToneMap::Aces,
            "agx" => ToneMap::Agx,
            _ => ToneMap::None,
        };
    }
    scene.grade.exposure = f32_kv(&kv, "exp", scene.grade.exposure)
        .map_err(|message| ParseError { line, message })?;
    scene.grade.contrast = f32_kv(&kv, "contrast", scene.grade.contrast)
        .map_err(|message| ParseError { line, message })?;
    scene.grade.saturation = f32_kv(&kv, "sat", scene.grade.saturation)
        .map_err(|message| ParseError { line, message })?;
    scene.grade.temperature = f32_kv(&kv, "temp", scene.grade.temperature)
        .map_err(|message| ParseError { line, message })?;
    scene.grade.tint = f32_kv(&kv, "tint", scene.grade.tint)
        .map_err(|message| ParseError { line, message })?;
    scene.grade.vignette = f32_kv(&kv, "vig", scene.grade.vignette)
        .map_err(|message| ParseError { line, message })?;
    scene.grade.grain = f32_kv(&kv, "grain", scene.grade.grain)
        .map_err(|message| ParseError { line, message })?;
    scene.grade.chromatic_aberration = f32_kv(&kv, "chroma", scene.grade.chromatic_aberration)
        .map_err(|message| ParseError { line, message })?;
    scene.grade.letterbox = f32_kv(&kv, "letterbox", scene.grade.letterbox)
        .map_err(|message| ParseError { line, message })?;
    if let Some(bloom) = kv.get("bloom") {
        let parts: Vec<&str> = bloom.split(':').collect();
        if let Some(i) = parts.first().and_then(|v| v.parse::<f32>().ok()) {
            scene.grade.bloom_intensity = i.max(0.0);
        }
        if let Some(th) = parts.get(1).and_then(|v| v.parse::<f32>().ok()) {
            scene.grade.bloom_threshold = th.clamp(0.05, 4.0);
        }
        if let Some(an) = parts.get(2).and_then(|v| v.parse::<f32>().ok()) {
            scene.grade.bloom_anamorphic = an.clamp(0.5, 6.0);
        }
    }
    if let Some(lut_raw) = kv.get("lut") {
        let trimmed = lut_raw.trim();
        if trimmed.eq_ignore_ascii_case("none") || trimmed.is_empty() {
            scene.grade.lut = None;
        } else {
            let is_builtin = matches!(
                trimmed.to_ascii_lowercase().as_str(),
                "kodak" | "teal-orange" | "teal_orange" | "fuji" | "noir"
            );
            if is_builtin {
                scene.grade.lut = Some(trimmed.to_string());
            } else {
                let p = Path::new(trimmed);
                let resolved = if p.is_absolute() {
                    p.to_path_buf()
                } else if let Some(base) = base_dir {
                    let cand = base.join(p);
                    if cand.exists() { cand } else { p.to_path_buf() }
                } else {
                    p.to_path_buf()
                };
                scene.grade.lut = Some(resolved.to_string_lossy().into_owned());
            }
        }
    }
    scene.grade.lut_strength = f32_kv(&kv, "lut_strength", scene.grade.lut_strength)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1.0);
    Ok(())
}

fn parse_camera(tokens: &[String], scene: &mut Scene, line: usize) -> Result<(), ParseError> {
    let (_, kv) = parse_kv(tokens);
    scene.camera.x =
        f32_kv(&kv, "x", scene.camera.x).map_err(|message| ParseError { line, message })?;
    scene.camera.y =
        f32_kv(&kv, "y", scene.camera.y).map_err(|message| ParseError { line, message })?;
    scene.camera.zoom = f32_kv(&kv, "zoom", scene.camera.zoom)
        .map_err(|message| ParseError { line, message })?
        .max(0.05);
    scene.camera.rotation_deg = f32_kv(&kv, "rot", scene.camera.rotation_deg)
        .map_err(|message| ParseError { line, message })?;
    scene.camera.shake =
        f32_kv(&kv, "shake", scene.camera.shake).map_err(|message| ParseError { line, message })?;
    Ok(())
}

fn apply_common_layer_attrs(
    layer: &mut Layer,
    kv: &HashMap<&str, &str>,
    line: usize,
) -> Result<(), ParseError> {
    let has_parent = kv.contains_key("parent");
    let default_x = if has_parent { 0.0 } else { layer.transform.x };
    let default_y = if has_parent { 0.0 } else { layer.transform.y };
    layer.transform.x =
        f32_kv(kv, "x", default_x).map_err(|message| ParseError { line, message })?;
    layer.transform.y =
        f32_kv(kv, "y", default_y).map_err(|message| ParseError { line, message })?;
    if let Some(s) = kv.get("scale") {
        let v = s.parse::<f32>().map_err(|_| ParseError {
            line,
            message: format!("invalid scale `{s}`"),
        })?;
        layer.transform.scale_x = v;
        layer.transform.scale_y = v;
    }
    layer.transform.scale_x = f32_kv(kv, "sx", layer.transform.scale_x)
        .map_err(|message| ParseError { line, message })?;
    layer.transform.scale_y = f32_kv(kv, "sy", layer.transform.scale_y)
        .map_err(|message| ParseError { line, message })?;
    layer.transform.rotation_deg = f32_kv(kv, "rot", layer.transform.rotation_deg)
        .map_err(|message| ParseError { line, message })?;
    layer.transform.rot_x_deg = f32_kv(kv, "rx", layer.transform.rot_x_deg)
        .map_err(|message| ParseError { line, message })?
        .clamp(-85.0, 85.0);
    layer.transform.rot_y_deg = f32_kv(kv, "ry", layer.transform.rot_y_deg)
        .map_err(|message| ParseError { line, message })?
        .clamp(-85.0, 85.0);
    layer.transform.perspective = f32_kv(kv, "persp", layer.transform.perspective)
        .map_err(|message| ParseError { line, message })?
        .clamp(180.0, 10_000.0);
    layer.transform.anchor_x = f32_kv(kv, "ax", layer.transform.anchor_x)
        .map_err(|message| ParseError { line, message })?;
    layer.transform.anchor_y = f32_kv(kv, "ay", layer.transform.anchor_y)
        .map_err(|message| ParseError { line, message })?;
    layer.opacity = f32_kv(kv, "opacity", layer.opacity)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1.0);
    layer.blur = f32_kv(kv, "blur", layer.blur)
        .map_err(|message| ParseError { line, message })?
        .max(0.0);
    layer.backdrop_blur = f32_kv(kv, "backdrop_blur", layer.backdrop_blur)
        .map_err(|message| ParseError { line, message })?
        .max(0.0);
    if let Some(z) = kv.get("z") {
        layer.z_index = z.parse::<i32>().unwrap_or(0);
    }
    if let Some(p) = kv.get("parent") {
        layer.parent = Some((*p).to_string());
    }
    if let Some(b) = kv.get("blend") {
        layer.blend = BlendMode::parse(b).ok_or_else(|| ParseError {
            line,
            message: format!("unknown blend mode `{b}`"),
        })?;
    }
    if let Some(t) = kv.get("t") {
        let (s, e) = parse_range(t).map_err(|message| ParseError { line, message })?;
        layer.start = s;
        layer.end = Some(e);
    }
    if let Some(sh) = kv.get("shadow") {
        layer.shadow = parse_shadow(sh);
    }
    if let Some(ent) = kv.get("enter") {
        layer.enter = Some(parse_enter_exit(ent));
    }
    if let Some(ex) = kv.get("exit") {
        layer.exit = Some(parse_enter_exit(ex));
    }
    if let Some(m) = kv.get("mask") {
        layer.mask = Some((*m).to_string());
    }
    if kv.get("invert_mask").is_some_and(|v| *v == "true" || *v == "1") {
        layer.invert_mask = true;
    }
    Ok(())
}

fn parse_enter_exit(raw: &str) -> EnterExit {
    if let Some((kind, dur)) = raw.split_once(':') {
        EnterExit {
            kind: kind.to_string(),
            duration: dur.parse::<f32>().unwrap_or(0.55).max(0.05),
        }
    } else {
        EnterExit {
            kind: raw.to_string(),
            duration: 0.55,
        }
    }
}

fn parse_stroke(raw: &str) -> Option<Stroke> {
    let (c, w) = raw.split_once(':').unwrap_or((raw, "2.0"));
    Some(Stroke {
        color: Rgba8::parse_hex(c)?,
        width: w.parse::<f32>().ok()?.max(0.25),
    })
}

fn parse_shadow(raw: &str) -> Option<Shadow> {
    let parts: Vec<&str> = raw.split(':').collect();
    if parts.len() == 4 {
        Some(Shadow {
            dx: parts[0].parse().ok()?,
            dy: parts[1].parse().ok()?,
            blur: parts[2].parse::<f32>().ok()?.max(0.0),
            color: Rgba8::parse_hex(parts[3])?,
        })
    } else {
        None
    }
}

fn parse_rect(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("rect");
    let w = f32_kv(&kv, "w", 300.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 200.0).map_err(|message| ParseError { line, message })?;
    let radius = f32_kv(&kv, "r", 0.0).map_err(|message| ParseError { line, message })?;
    let fill = kv
        .get("fill")
        .and_then(|v| Fill::parse(v))
        .unwrap_or_else(|| Fill::solid(Rgba8::new(30, 41, 59, 255)));
    let stroke = kv.get("stroke").and_then(|v| parse_stroke(v));
    let mut layer = Layer::new(
        id,
        LayerKind::Rect {
            w,
            h,
            radius,
            fill,
            stroke,
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_circle(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("circle");
    let radius = f32_kv(&kv, "r", 80.0).map_err(|message| ParseError { line, message })?;
    let fill = kv
        .get("fill")
        .and_then(|v| Fill::parse(v))
        .unwrap_or_else(|| Fill::solid(Rgba8::new(96, 165, 250, 255)));
    let stroke = kv.get("stroke").and_then(|v| parse_stroke(v));
    let arc_start_deg =
        f32_kv(&kv, "arc_start", -90.0).map_err(|message| ParseError { line, message })?;
    let arc_sweep_deg =
        f32_kv(&kv, "arc", 360.0).map_err(|message| ParseError { line, message })?;
    let mut layer = Layer::new(
        id,
        LayerKind::Circle {
            radius,
            fill,
            stroke,
            arc_start_deg,
            arc_sweep_deg,
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_line(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("line");
    let x2 = f32_kv(&kv, "x2", 1200.0).map_err(|message| ParseError { line, message })?;
    let y2 = f32_kv(&kv, "y2", 540.0).map_err(|message| ParseError { line, message })?;
    let stroke = kv
        .get("stroke")
        .and_then(|v| parse_stroke(v))
        .unwrap_or(Stroke {
            color: Rgba8::WHITE,
            width: 2.0,
        });
    let mut layer = Layer::new(id, LayerKind::Line { x2, y2, stroke });
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_text(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("text");
    let content = pos
        .get(1)
        .copied()
        .or_else(|| kv.get("text").copied())
        .unwrap_or("")
        .to_string();
    let size = f32_kv(&kv, "size", 48.0).map_err(|message| ParseError { line, message })?;
    let weight = kv
        .get("weight")
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(500);
    let fill = kv
        .get("fill")
        .or_else(|| kv.get("color"))
        .and_then(|v| Fill::parse(v))
        .unwrap_or_else(|| Fill::solid(Rgba8::WHITE));
    let align = match kv.get("align").copied().unwrap_or("center") {
        "left" => TextAlign::Left,
        "right" => TextAlign::Right,
        _ => TextAlign::Center,
    };
    let tracking = f32_kv(&kv, "tracking", 0.0).map_err(|message| ParseError { line, message })?;
    let line_height =
        f32_kv(&kv, "lh", 1.25).map_err(|message| ParseError { line, message })?;
    let max_width = kv.get("max_w").and_then(|v| v.parse::<f32>().ok());
    let font = kv.get("font").map(|s| (*s).to_string());
    let mono = kv.get("mono").is_some_and(|v| *v == "true" || *v == "1");
    let tabular = kv.get("tabular").is_some_and(|v| *v == "true" || *v == "1");
    let reveal = f32_kv(&kv, "reveal", 1.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1.0);
    let stagger = match kv
        .get("stagger")
        .copied()
        .unwrap_or("none")
        .to_ascii_lowercase()
        .as_str()
    {
        "char" | "chars" | "letter" => TextStagger::Char,
        "word" | "words" => TextStagger::Word,
        "mask" | "clip" | "baseline" => TextStagger::Mask,
        _ => TextStagger::None,
    };
    let karaoke = f32_kv(&kv, "karaoke", 0.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1.0);
    let highlight = kv.get("highlight").and_then(|v| Fill::parse(v));
    let active_pill = kv.get("pill").and_then(|v| Rgba8::parse_hex(v));
    let glow = kv.get("glow").and_then(|v| parse_glow(v));
    let mut layer = Layer::new(
        id,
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
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_glow(raw: &str) -> Option<Shadow> {
    let (a, b) = raw.split_once(':')?;
    if let Ok(r) = a.trim().parse::<f32>() {
        let color = Rgba8::parse_hex(b.trim())?;
        Some(Shadow {
            dx: 0.0,
            dy: 0.0,
            blur: r.clamp(1.0, 80.0),
            color,
        })
    } else {
        let color = Rgba8::parse_hex(a.trim())?;
        let r = b.trim().parse::<f32>().ok()?;
        Some(Shadow {
            dx: 0.0,
            dy: 0.0,
            blur: r.clamp(1.0, 80.0),
            color,
        })
    }
}

fn parse_svg(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("svg");
    let w = f32_kv(&kv, "w", 128.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 128.0).map_err(|message| ParseError { line, message })?;
    let (source, is_path_only) = if let Some(p) = kv.get("path") {
        ((*p).to_string(), true)
    } else if let Some(s) = kv.get("src").or_else(|| kv.get("svg")) {
        ((*s).to_string(), false)
    } else if let Some(p) = pos.get(1) {
        ((*p).to_string(), !p.trim_start().starts_with('<'))
    } else {
        (String::new(), true)
    };
    let fill = kv.get("fill").and_then(|v| Fill::parse(v));
    let stroke = kv.get("stroke").and_then(|v| parse_stroke(v));
    let (mut trim_start, mut trim_end) = (0.0f32, 1.0f32);
    if let Some(tr) = kv.get("trim")
        && let Ok((s, e)) = parse_range(tr)
    {
        trim_start = s.clamp(0.0, 1.0);
        trim_end = e.clamp(0.0, 1.0);
    }
    if let Some(ts) = kv.get("trim_start")
        && let Ok(v) = ts.parse::<f32>()
    {
        trim_start = v.clamp(0.0, 1.0);
    }
    if let Some(te) = kv.get("trim_end")
        && let Ok(v) = te.parse::<f32>()
    {
        trim_end = v.clamp(0.0, 1.0);
    }
    let tip_glow = kv.get("tip_glow").is_some_and(|v| *v == "true" || *v == "1");
    let morph_to = kv.get("morph_to").map(|s| (*s).to_string());
    let morph = f32_kv(&kv, "morph", 0.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1.0);
    let mut layer = Layer::new(
        id,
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
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_lottie(
    tokens: &[String],
    base_dir: Option<&Path>,
    line: usize,
) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let (id, raw_src) = if let Some(src) = kv.get("src") {
        let id = pos.first().copied().unwrap_or("lottie");
        (id, *src)
    } else if pos.len() >= 2 {
        (pos[0], pos[1])
    } else if let Some(first) = pos.first() {
        ("lottie", *first)
    } else {
        return Err(ParseError {
            line,
            message: "lottie requires a JSON path (e.g. `lottie \"anim.json\"`)".into(),
        });
    };

    let resolved_src = if raw_src.trim_start().starts_with('{') {
        raw_src.to_string()
    } else {
        let p = Path::new(raw_src);
        let resolved = if p.is_absolute() {
            p.to_path_buf()
        } else if let Some(base) = base_dir {
            let cand = base.join(p);
            if cand.exists() { cand } else { p.to_path_buf() }
        } else {
            p.to_path_buf()
        };
        resolved.to_string_lossy().into_owned()
    };

    let w = f32_kv(&kv, "w", 320.0)
        .map_err(|message| ParseError { line, message })?
        .max(1.0);
    let h = f32_kv(&kv, "h", w)
        .map_err(|message| ParseError { line, message })?
        .max(1.0);
    let loop_anim = kv
        .get("loop")
        .is_none_or(|v| *v != "false" && *v != "0");
    let speed = f32_kv(&kv, "speed", 1.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.05, 16.0);

    let mut layer = Layer::new(
        id,
        LayerKind::Lottie {
            src: resolved_src,
            w,
            h,
            loop_anim,
            speed,
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_poly(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("poly");
    let sides = kv
        .get("sides")
        .or_else(|| kv.get("points"))
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(6)
        .clamp(3, 64);
    let r = f32_kv(&kv, "r", 64.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(2.0, 2000.0);
    let inner_r = kv
        .get("inner_r")
        .and_then(|v| v.parse::<f32>().ok())
        .map(|v| v.clamp(1.0, r));
    let fill = kv.get("fill").and_then(|v| Fill::parse(v));
    let stroke = kv.get("stroke").and_then(|v| parse_stroke(v));
    let (mut trim_start, mut trim_end) = (0.0f32, 1.0f32);
    if let Some(tr) = kv.get("trim")
        && let Ok((s, e)) = parse_range(tr)
    {
        trim_start = s.clamp(0.0, 1.0);
        trim_end = e.clamp(0.0, 1.0);
    }
    let tip_glow = kv.get("tip_glow").is_some_and(|v| *v == "true" || *v == "1");

    // Build centered regular polygon or star SVG document in [0..2r, 0..2r] viewBox
    let dim = r * 2.0;
    let cx = r;
    let cy = r;
    let mut d = String::new();
    let total_verts = if inner_r.is_some() { sides * 2 } else { sides };
    for i in 0..total_verts {
        let ang = -std::f32::consts::FRAC_PI_2
            + (i as f32 / total_verts as f32) * std::f32::consts::TAU;
        let rad = if let Some(ir) = inner_r
            && i % 2 == 1
        {
            ir
        } else {
            r * 0.92
        };
        let px = cx + ang.cos() * rad;
        let py = cy + ang.sin() * rad;
        if i == 0 {
            d.push_str(&format!("M{px:.2} {py:.2}"));
        } else {
            d.push_str(&format!(" L{px:.2} {py:.2}"));
        }
    }
    d.push_str(" Z");
    let svg_src = format!(
        "<svg viewBox='0 0 {dim:.1} {dim:.1}'><path d='{d}'/></svg>"
    );
    let morph_to = kv.get("morph_to").map(|s| (*s).to_string());
    let morph = f32_kv(&kv, "morph", 0.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1.0);
    let mut layer = Layer::new(
        id,
        LayerKind::Svg {
            w: dim,
            h: dim,
            source: svg_src,
            is_path_only: false,
            fill,
            stroke,
            trim_start,
            trim_end,
            tip_glow,
            morph_to,
            morph,
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_image(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("image");
    let src = kv
        .get("src")
        .copied()
        .or_else(|| pos.get(1).copied())
        .unwrap_or("")
        .to_string();
    let w = f32_kv(&kv, "w", 1920.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 1080.0).map_err(|message| ParseError { line, message })?;
    let radius = f32_kv(&kv, "r", 0.0).map_err(|message| ParseError { line, message })?;
    let fit = match kv.get("fit").copied().unwrap_or("cover") {
        "contain" => FitMode::Contain,
        "stretch" => FitMode::Stretch,
        _ => FitMode::Cover,
    };
    let mut layer = Layer::new(id, LayerKind::Image { src, w, h, radius, fit });
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_seq(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("seq");
    let dir = kv
        .get("dir")
        .copied()
        .or_else(|| pos.get(1).copied())
        .unwrap_or("")
        .to_string();
    let pattern = kv.get("pattern").map(|s| (*s).to_string());
    let fps = f32_kv(&kv, "fps", 30.0).map_err(|message| ParseError { line, message })?;
    let loop_seq = kv
        .get("loop")
        .is_none_or(|v| *v != "false" && *v != "0");
    let speed = f32_kv(&kv, "speed", 1.0).map_err(|message| ParseError { line, message })?;
    let w = f32_kv(&kv, "w", 1920.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 1080.0).map_err(|message| ParseError { line, message })?;
    let radius = f32_kv(&kv, "r", 0.0).map_err(|message| ParseError { line, message })?;
    let fit = match kv.get("fit").copied().unwrap_or("cover") {
        "contain" => FitMode::Contain,
        "stretch" => FitMode::Stretch,
        _ => FitMode::Cover,
    };
    let mut layer = Layer::new(
        id,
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
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_video(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("video");
    let src = kv
        .get("src")
        .copied()
        .or_else(|| pos.get(1).copied())
        .unwrap_or("")
        .to_string();
    let (mut trim_start, mut trim_end) = (0.0f32, None);
    if let Some(tr) = kv.get("trim")
        && let Ok((s, e)) = parse_range(tr)
    {
        trim_start = s.max(0.0);
        if e > trim_start {
            trim_end = Some(e);
        }
    }
    let speed = f32_kv(&kv, "speed", 1.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.05, 16.0);
    let loop_video = kv
        .get("loop")
        .is_none_or(|v| *v != "false" && *v != "0");
    let w = f32_kv(&kv, "w", 1920.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 1080.0).map_err(|message| ParseError { line, message })?;
    let radius = f32_kv(&kv, "r", 0.0).map_err(|message| ParseError { line, message })?;
    let fit = match kv.get("fit").copied().unwrap_or("cover") {
        "contain" => FitMode::Contain,
        "stretch" => FitMode::Stretch,
        _ => FitMode::Cover,
    };
    let mut layer = Layer::new(
        id,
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
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_chart(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("chart");
    let chart_kind = match kv.get("type").copied().unwrap_or("bar_race") {
        "line" => ChartKind::Line,
        "area" => ChartKind::Area,
        "donut" => ChartKind::Donut,
        "kpi" => ChartKind::Kpi,
        _ => ChartKind::BarRace,
    };
    let w = f32_kv(&kv, "w", 1400.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 680.0).map_err(|message| ParseError { line, message })?;
    let title = kv.get("title").copied().unwrap_or("").to_string();
    let unit = kv.get("unit").copied().unwrap_or("").to_string();
    let mut series = Vec::new();
    if let Some(data) = kv.get("data") {
        let palette = [
            Rgba8::new(96, 165, 250, 255),
            Rgba8::new(167, 139, 250, 255),
            Rgba8::new(52, 211, 153, 255),
            Rgba8::new(251, 146, 60, 255),
            Rgba8::new(244, 114, 182, 255),
            Rgba8::new(56, 189, 248, 255),
        ];
        for (idx, item) in data.split(';').filter(|s| !s.trim().is_empty()).enumerate() {
            let parts: Vec<&str> = item.split(':').collect();
            if parts.len() >= 2 {
                let label = parts[0].trim().to_string();
                let values: Vec<f32> = parts[1]
                    .split('>')
                    .filter_map(|v| v.trim().parse::<f32>().ok())
                    .collect();
                let color = parts
                    .get(2)
                    .and_then(|c| Rgba8::parse_hex(c))
                    .unwrap_or(palette[idx % palette.len()]);
                series.push(ChartSeries {
                    label,
                    values,
                    color,
                });
            }
        }
    }
    let time_labels: Vec<String> = kv
        .get("labels")
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect())
        .unwrap_or_default();
    let mut layer = Layer::new(
        id,
        LayerKind::Chart {
            chart_kind,
            w,
            h,
            title,
            unit,
            series,
            time_labels,
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_particles(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("particles");
    let w = f32_kv(&kv, "w", 1920.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 1080.0).map_err(|message| ParseError { line, message })?;
    let count = kv
        .get("count")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(48)
        .min(500);
    let color = kv
        .get("color")
        .and_then(|v| Rgba8::parse_hex(v))
        .unwrap_or(Rgba8::new(147, 197, 253, 140));
    let min_radius = f32_kv(&kv, "min_r", 2.0).map_err(|message| ParseError { line, message })?;
    let max_radius = f32_kv(&kv, "max_r", 10.0).map_err(|message| ParseError { line, message })?;
    let speed = f32_kv(&kv, "speed", 28.0).map_err(|message| ParseError { line, message })?;
    let seed = kv
        .get("seed")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(42);
    let mut layer = Layer::new(
        id,
        LayerKind::Particles {
            w,
            h,
            config: ParticlesConfig {
                count,
                color,
                min_radius,
                max_radius,
                speed,
                seed,
            },
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_grid(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("grid");
    let style = match kv
        .get("style")
        .or_else(|| kv.get("type"))
        .copied()
        .unwrap_or("dots")
        .to_ascii_lowercase()
        .as_str()
    {
        "lines" | "blueprint" | "wire" => GridStyle::Lines,
        "perspective" | "cyber" | "floor" => GridStyle::Perspective,
        _ => GridStyle::Dots,
    };
    let w = f32_kv(&kv, "w", 1920.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 1080.0).map_err(|message| ParseError { line, message })?;
    let spacing = f32_kv(&kv, "spacing", 48.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(6.0, 400.0);
    let thickness = f32_kv(&kv, "thickness", 1.5)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.4, 24.0);
    let color = kv
        .get("color")
        .and_then(|v| Rgba8::parse_hex(v))
        .unwrap_or(Rgba8::new(148, 163, 184, 72));
    let fade = f32_kv(&kv, "fade", 0.80)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1.0);
    let scroll_x = f32_kv(&kv, "scroll_x", 0.0).map_err(|message| ParseError { line, message })?;
    let scroll_y = f32_kv(&kv, "scroll_y", 0.0).map_err(|message| ParseError { line, message })?;
    let mut layer = Layer::new(
        id,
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
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_mesh(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("mesh");
    let w = f32_kv(&kv, "w", 1920.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 1080.0).map_err(|message| ParseError { line, message })?;
    let mut colors = [
        Rgba8::new(99, 102, 241, 255),
        Rgba8::new(14, 165, 233, 255),
        Rgba8::new(236, 72, 153, 255),
        Rgba8::new(15, 23, 42, 255),
    ];
    if let Some(raw) = kv.get("colors") {
        for (i, part) in raw.split(',').take(4).enumerate() {
            if let Some(c) = Rgba8::parse_hex(part.trim()) {
                colors[i] = c;
            }
        }
    }
    let speed = f32_kv(&kv, "speed", 0.6).map_err(|message| ParseError { line, message })?;
    let scale = f32_kv(&kv, "scale", 1.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.2, 6.0);
    let seed = f32_kv(&kv, "seed", 1.0).map_err(|message| ParseError { line, message })?;
    let mut layer = Layer::new(
        id,
        LayerKind::MeshGradient {
            w,
            h,
            colors,
            speed,
            scale,
            seed,
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_audio_viz(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("audio_viz");
    let style = match kv
        .get("style")
        .or_else(|| kv.get("type"))
        .copied()
        .unwrap_or("bars")
        .to_ascii_lowercase()
        .as_str()
    {
        "wave" | "waveform" | "osc" => AudioVizStyle::Wave,
        "ring" | "circle" | "radial" => AudioVizStyle::Ring,
        _ => AudioVizStyle::Bars,
    };
    let w = f32_kv(&kv, "w", 720.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 180.0).map_err(|message| ParseError { line, message })?;
    let bars = kv
        .get("bars")
        .or_else(|| kv.get("count"))
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(32)
        .clamp(4, 128);
    let fill = kv
        .get("fill")
        .or_else(|| kv.get("color"))
        .and_then(|v| Fill::parse(v))
        .unwrap_or_else(|| {
            Fill::parse("linear(0,#6366F1,#38BDF8,#34D399)")
                .unwrap_or_else(|| Fill::solid(Rgba8::new(56, 189, 248, 255)))
        });
    let mirror = kv
        .get("mirror")
        .is_none_or(|v| *v != "false" && *v != "0");
    let gain = f32_kv(&kv, "gain", 1.5)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.1, 8.0);
    let mut layer = Layer::new(
        id,
        LayerKind::AudioViz {
            style,
            w,
            h,
            bars,
            fill,
            mirror,
            gain,
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_group(tokens: &[String], line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("group");
    let mut layer = Layer::new(id, LayerKind::Group);
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_stack(tokens: &[String], direction: StackDir, line: usize) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("stack");
    let gap = f32_kv(&kv, "gap", 20.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1000.0);
    let pad = f32_kv(&kv, "pad", 0.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1000.0);
    let align = match kv
        .get("align")
        .copied()
        .unwrap_or("center")
        .to_ascii_lowercase()
        .as_str()
    {
        "start" | "left" | "top" => StackAlign::Start,
        "end" | "right" | "bottom" => StackAlign::End,
        _ => StackAlign::Center,
    };
    let mut layer = Layer::new(
        id,
        LayerKind::Stack {
            direction,
            gap,
            align,
            pad,
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_anim(tokens: &[String], line: usize) -> Result<AnimTrack, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let first = pos.first().copied().ok_or_else(|| ParseError {
        line,
        message: "anim requires `target.prop` or `target prop`".into(),
    })?;
    let (target, property, val_start) = if let Some((t, p)) = first.split_once('.') {
        (t, p, 1usize)
    } else if pos.len() >= 2 {
        (first, pos[1], 2usize)
    } else {
        return Err(ParseError {
            line,
            message: format!("expected `target.prop` or `target prop`, got `{first}`"),
        });
    };

    // Accept either `from -> to` or `from->to`.
    let (from, to, after_vals) = if let Some(arrow_tok) = pos.get(val_start)
        && let Some((a, b)) = arrow_tok.split_once("->")
    {
        (
            a.parse::<f32>().map_err(|_| ParseError {
                line,
                message: format!("invalid anim from `{a}`"),
            })?,
            b.parse::<f32>().map_err(|_| ParseError {
                line,
                message: format!("invalid anim to `{b}`"),
            })?,
            val_start + 1,
        )
    } else if pos.len() >= val_start + 3 && pos[val_start + 1] == "->" {
        (
            pos[val_start].parse::<f32>().map_err(|_| ParseError {
                line,
                message: format!("invalid anim from `{}`", pos[val_start]),
            })?,
            pos[val_start + 2].parse::<f32>().map_err(|_| ParseError {
                line,
                message: format!("invalid anim to `{}`", pos[val_start + 2]),
            })?,
            val_start + 3,
        )
    } else {
        return Err(ParseError {
            line,
            message: "expected `from -> to` in anim".into(),
        });
    };

    let (start, end) = if let Some(r) = kv.get("t") {
        parse_range(r).map_err(|message| ParseError { line, message })?
    } else if let Some(r) = pos.get(after_vals)
        && r.contains("..")
    {
        parse_range(r).map_err(|message| ParseError { line, message })?
    } else {
        (0.0, 1.0)
    };
    let easing = kv
        .get("ease")
        .map(|e| parse_easing(e))
        .transpose()
        .map_err(|message| ParseError { line, message })?
        .unwrap_or(Easing::OutCubic);

    Ok(AnimTrack {
        target: target.to_string(),
        property: property.to_string(),
        from,
        to,
        start,
        end,
        easing,
    })
}

fn parse_react(tokens: &[String], line: usize) -> Result<AudioReactTrack, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let first = pos.first().copied().ok_or_else(|| ParseError {
        line,
        message: "react requires `<target> <prop> beat|bass|energy`".into(),
    })?;
    let (target, property, src_idx) = if let Some((t, p)) = first.split_once('.') {
        (t, p, 1usize)
    } else if pos.len() >= 2 {
        (first, pos[1], 2usize)
    } else {
        return Err(ParseError {
            line,
            message: "react requires `<target> <prop> beat|bass|energy`".into(),
        });
    };
    let src_raw = pos
        .get(src_idx)
        .copied()
        .or_else(|| kv.get("src").copied())
        .or_else(|| kv.get("source").copied())
        .unwrap_or("beat");
    let source = match src_raw.trim_start_matches('@').to_ascii_lowercase().as_str() {
        "beat" | "onset" | "pulse" => AudioReactSource::Beat,
        "bass" | "sub" | "low" => AudioReactSource::Bass,
        "energy" | "rms" | "loudness" | "level" => AudioReactSource::Energy,
        other => {
            return Err(ParseError {
                line,
                message: format!("unknown react audio source `{other}` (use beat, bass, or energy)"),
            });
        }
    };
    let (def_min, def_max) = match property {
        "zoom" | "scale" | "sx" | "sy" => (1.0, 1.15),
        "bloom" => (0.25, 0.65),
        "opacity" => (0.65, 1.0),
        "rot" => (-4.0, 4.0),
        _ => (0.0, 1.0),
    };
    let min = f32_kv(&kv, "min", def_min).map_err(|message| ParseError { line, message })?;
    let max = f32_kv(&kv, "max", def_max).map_err(|message| ParseError { line, message })?;
    let smoothing = f32_kv(&kv, "smoothing", 0.16)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.02, 2.0);
    let (start, end) = if let Some(tr) = kv.get("t") {
        let (s, e) = parse_range(tr).map_err(|message| ParseError { line, message })?;
        (s, Some(e))
    } else {
        (0.0, None)
    };
    Ok(AudioReactTrack {
        target: target.to_string(),
        property: property.to_string(),
        source,
        min,
        max,
        smoothing,
        start,
        end,
    })
}

pub fn parse_easing(raw: &str) -> Result<Easing, String> {
    let s = raw.trim();
    if let Some(inner) = s
        .strip_prefix("spring(")
        .and_then(|v| v.strip_suffix(')'))
    {
        let p: Vec<f32> = inner
            .split(',')
            .filter_map(|x| x.trim().parse::<f32>().ok())
            .collect();
        let stiffness = p.first().copied().unwrap_or(180.0).max(1.0);
        let damping = p.get(1).copied().unwrap_or(18.0).max(0.1);
        let mass = p.get(2).copied().unwrap_or(1.0).max(0.05);
        return Ok(Easing::Spring {
            stiffness,
            damping,
            mass,
        });
    }
    if let Some(inner) = s
        .strip_prefix("bezier(")
        .and_then(|v| v.strip_suffix(')'))
    {
        let p: Vec<f32> = inner
            .split(',')
            .filter_map(|x| x.trim().parse::<f32>().ok())
            .collect();
        if p.len() == 4 {
            return Ok(Easing::CubicBezier {
                x1: p[0].clamp(0.0, 1.0),
                y1: p[1],
                x2: p[2].clamp(0.0, 1.0),
                y2: p[3],
            });
        }
        return Err(format!("bezier requires 4 floats, got `{raw}`"));
    }
    match s.to_ascii_lowercase().as_str() {
        "linear" => Ok(Easing::Linear),
        "in_quad" => Ok(Easing::InQuad),
        "out_quad" => Ok(Easing::OutQuad),
        "in_out_quad" => Ok(Easing::InOutQuad),
        "in_cubic" => Ok(Easing::InCubic),
        "out_cubic" => Ok(Easing::OutCubic),
        "in_out_cubic" => Ok(Easing::InOutCubic),
        "out_expo" => Ok(Easing::OutExpo),
        "in_out_expo" => Ok(Easing::InOutExpo),
        "out_back" => Ok(Easing::OutBack),
        "in_out_sine" => Ok(Easing::InOutSine),
        "spring" => Ok(Easing::Spring {
            stiffness: 180.0,
            damping: 20.0,
            mass: 1.0,
        }),
        other => Err(format!("unknown easing `{other}`")),
    }
}

fn parse_code_block(
    tokens: &[String],
    base_dir: Option<&Path>,
    default_diff: bool,
    line: usize,
) -> Result<Layer, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let id = pos.first().copied().unwrap_or("code");
    let lang = kv
        .get("lang")
        .map(|v| crate::code::CodeLanguage::parse(v))
        .unwrap_or(crate::code::CodeLanguage::Rust);
    let title = kv.get("title").map(|s| (*s).to_string());
    let w = f32_kv(&kv, "w", 1040.0).map_err(|message| ParseError { line, message })?;
    let h = f32_kv(&kv, "h", 520.0).map_err(|message| ParseError { line, message })?;
    let size = f32_kv(&kv, "size", 24.0).map_err(|message| ParseError { line, message })?;
    let radius = f32_kv(&kv, "r", 22.0).map_err(|message| ParseError { line, message })?;
    let bg = kv
        .get("bg")
        .or_else(|| kv.get("fill"))
        .and_then(|v| Fill::parse(v))
        .unwrap_or_else(|| Fill::solid(Rgba8::new(10, 16, 30, 238)));
    let stroke = kv
        .get("stroke")
        .and_then(|v| parse_stroke(v))
        .or(Some(Stroke {
            color: Rgba8::new(148, 163, 184, 72),
            width: 1.5,
        }));
    let type_progress = f32_kv(&kv, "type_progress", 1.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(0.0, 1.0);
    let cursor = kv
        .get("cursor")
        .map(|v| *v != "false" && *v != "0")
        .unwrap_or(true);
    let line_numbers = kv
        .get("lines")
        .or_else(|| kv.get("line_numbers"))
        .map(|v| *v != "false" && *v != "0")
        .unwrap_or(true);
    let chrome = kv
        .get("chrome")
        .map(|v| *v != "false" && *v != "0")
        .unwrap_or(true);
    let focus_lines = kv
        .get("focus_lines")
        .or_else(|| kv.get("focus"))
        .map(|s| (*s).to_string());
    let diff = kv
        .get("diff")
        .map(|v| *v == "true" || *v == "1")
        .unwrap_or(default_diff);
    let diff_lines = kv.get("diff_lines").map(|s| (*s).to_string());

    let code = if let Some(inline) = kv.get("code") {
        (*inline).to_string()
    } else if let Some(src) = kv.get("src") {
        let p = Path::new(src);
        let resolved = if p.is_absolute() {
            p.to_path_buf()
        } else if let Some(dir) = base_dir {
            let cand = dir.join(p);
            if cand.exists() { cand } else { p.to_path_buf() }
        } else {
            p.to_path_buf()
        };
        std::fs::read_to_string(&resolved).map_err(|e| ParseError {
            line,
            message: format!("failed to read code src `{}`: {e}", resolved.display()),
        })?
    } else if let Some(inline) = pos.get(1) {
        (*inline).to_string()
    } else {
        String::new()
    };

    let mut layer = Layer::new(
        id,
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
        },
    );
    apply_common_layer_attrs(&mut layer, &kv, line)?;
    Ok(layer)
}

fn parse_trans_kind(raw: &str) -> Option<TransitionKind> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "dissolve" | "crossfade" | "fade" => Some(TransitionKind::Dissolve),
        "wipe_left" => Some(TransitionKind::WipeLeft),
        "wipe_right" => Some(TransitionKind::WipeRight),
        "wipe_up" => Some(TransitionKind::WipeUp),
        "slide_left" => Some(TransitionKind::SlideLeft),
        "zoom_in" => Some(TransitionKind::ZoomIn),
        "zoom_blur" => Some(TransitionKind::ZoomBlur),
        "radial" => Some(TransitionKind::Radial),
        "glitch" => Some(TransitionKind::Glitch),
        _ => None,
    }
}

fn parse_secs(raw: &str) -> Option<f32> {
    raw.trim().trim_end_matches('s').parse::<f32>().ok()
}

fn parse_trans(tokens: &[String], line: usize) -> Result<Transition, ParseError> {
    let (pos, kv) = parse_kv(tokens);

    // Ergonomic multi-scene syntax: `transition crossfade|wipe-left|wipe-up|zoom-in|slide-left 0.8s at 3.0s`
    if let Some(first) = pos.first().copied()
        && let Some(kind) = parse_trans_kind(first)
        && !kv.contains_key("type")
    {
        let mut dur = 0.6f32;
        let mut at_time: Option<f32> = kv.get("at").and_then(|v| parse_secs(v));
        if let Some(d_kv) = kv.get("dur").and_then(|v| parse_secs(v)) {
            dur = d_kv.max(0.05);
        }
        let mut idx = 1usize;
        while idx < pos.len() {
            if pos[idx].eq_ignore_ascii_case("at") {
                if let Some(v) = pos.get(idx + 1).and_then(|s| parse_secs(s)) {
                    at_time = Some(v);
                }
                idx += 2;
                continue;
            }
            if let Some(v) = parse_secs(pos[idx]) {
                dur = v.max(0.05);
            }
            idx += 1;
        }
        let (start, end, cut) = if let Some(r) = kv.get("t") {
            let (s, e) = parse_range(r).map_err(|message| ParseError { line, message })?;
            (s, e, Some((s + e) * 0.5))
        } else {
            let c = at_time.unwrap_or(dur * 0.5);
            let half = dur * 0.5;
            ((c - half).max(0.0), c + half, Some(c))
        };
        let target = kv.get("layer").or_else(|| kv.get("to")).map(|s| (*s).to_string());
        return Ok(Transition {
            id: format!("trans_{line}"),
            kind,
            start,
            end,
            target,
            cut,
        });
    }

    let id = pos.first().copied().unwrap_or("trans").to_string();
    let kind = kv
        .get("type")
        .and_then(|v| parse_trans_kind(v))
        .unwrap_or(TransitionKind::Dissolve);
    let (start, end) = match kv.get("t") {
        Some(r) => parse_range(r).map_err(|message| ParseError { line, message })?,
        None => (0.0, 0.5),
    };
    let cut = kv.get("at").and_then(|v| parse_secs(v));
    let target = kv.get("layer").or_else(|| kv.get("to")).map(|s| (*s).to_string());
    Ok(Transition {
        id,
        kind,
        start,
        end,
        target,
        cut,
    })
}

fn parse_audio(tokens: &[String], line: usize) -> Result<AudioTrack, ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let mut track = AudioTrack {
        id: pos.first().copied().unwrap_or("audio").to_string(),
        ..Default::default()
    };
    if let Some(src) = kv.get("src") {
        track.src = Some((*src).to_string());
    }
    if let Some(synth) = kv.get("synth") {
        track.synth = match *synth {
            "sub_hit" | "hit" | "impact" => Some(AudioSynthKind::SubHit),
            "whoosh" | "swoosh" => Some(AudioSynthKind::Whoosh),
            "chime" | "bell" => Some(AudioSynthKind::Chime),
            "click" | "tick" => Some(AudioSynthKind::Click),
            "pad" | "ambient" => Some(AudioSynthKind::Pad),
            "pulse" | "beat" => Some(AudioSynthKind::Pulse),
            "riser" => Some(AudioSynthKind::Riser),
            "arp" => Some(AudioSynthKind::Arp),
            other => {
                return Err(ParseError {
                    line,
                    message: format!("unknown audio synth `{other}`"),
                });
            }
        };
    }
    track.start = f32_kv(&kv, "t", 0.0).map_err(|message| ParseError { line, message })?;
    if let Some(d) = kv.get("dur") {
        track.duration = d.trim_end_matches('s').parse::<f32>().ok();
    }
    track.freq = f32_kv(&kv, "freq", 220.0).map_err(|message| ParseError { line, message })?;
    if let Some(vol) = kv.get("vol") {
        let cleaned = vol.trim_end_matches("db").trim_end_matches("dB");
        track.volume_db = cleaned.parse::<f32>().unwrap_or(-6.0);
    }
    track.pan = f32_kv(&kv, "pan", 0.0)
        .map_err(|message| ParseError { line, message })?
        .clamp(-1.0, 1.0);
    if let Some(fade) = kv.get("fade") {
        let mut it = fade.split(':');
        if let Some(fi) = it.next().and_then(|v| v.parse::<f32>().ok()) {
            track.fade_in = fi.max(0.0);
        }
        if let Some(fo) = it.next().and_then(|v| v.parse::<f32>().ok()) {
            track.fade_out = fo.max(0.0);
        }
    }
    track.lowpass_hz = kv.get("lowpass").and_then(|v| v.parse::<f32>().ok());
    track.highpass_hz = kv.get("highpass").and_then(|v| v.parse::<f32>().ok());
    Ok(track)
}

fn parse_subtitles_directive(
    tokens: &[String],
    base_dir: Option<&Path>,
    scene: &mut Scene,
    line: usize,
) -> Result<(), ParseError> {
    let (pos, kv) = parse_kv(tokens);
    let (id_prefix, raw_src) = if let Some(src) = kv.get("src") {
        let prefix = pos.first().copied().unwrap_or("sub");
        (prefix.to_string(), *src)
    } else if pos.len() >= 2 {
        (pos[0].to_string(), pos[1])
    } else if let Some(first) = pos.first() {
        ("sub".to_string(), *first)
    } else {
        return Err(ParseError {
            line,
            message: "subtitles requires a `.srt`, `.vtt`, or `.json` file path".into(),
        });
    };

    let p = Path::new(raw_src);
    let resolved = if p.is_absolute() {
        p.to_path_buf()
    } else if let Some(base) = base_dir {
        let candidate = base.join(p);
        if candidate.exists() {
            candidate
        } else {
            p.to_path_buf()
        }
    } else {
        p.to_path_buf()
    };

    let text = std::fs::read_to_string(&resolved).map_err(|e| ParseError {
        line,
        message: format!("subtitles `{}` failed: {e}", resolved.display()),
    })?;
    let cues = parse_subtitles(&text).map_err(|message| ParseError { line, message })?;

    let mut cfg = SubtitleConfig {
        id_prefix,
        ..Default::default()
    };
    if let Some(v) = kv.get("x").and_then(|s| s.parse::<f32>().ok())
        && v.is_finite()
    {
        cfg.x = Some(v);
    }
    if let Some(v) = kv.get("y").and_then(|s| s.parse::<f32>().ok())
        && v.is_finite()
    {
        cfg.y = Some(v);
    }
    if let Some(v) = kv.get("size").and_then(|s| s.parse::<f32>().ok())
        && v.is_finite()
    {
        cfg.size = Some(v);
    }
    if let Some(v) = kv.get("weight").and_then(|s| s.parse::<u16>().ok()) {
        cfg.weight = v.clamp(100, 900);
    }
    if let Some(st) = kv.get("style") {
        cfg.style = SubtitleStyle::parse(st);
    }
    if let Some(acc) = kv.get("accent").and_then(|s| Rgba8::parse_hex(s)) {
        cfg.accent = acc;
    }
    if let Some(fill) = kv.get("fill").and_then(|s| Fill::parse(s)) {
        cfg.fill = Some(fill);
    }
    if let Some(bg) = kv.get("bg").and_then(|s| Rgba8::parse_hex(s)) {
        cfg.bg_color = Some(bg);
    }
    if let Some(mw) = kv.get("max_words").and_then(|s| s.parse::<usize>().ok()) {
        cfg.max_words = mw.clamp(1, 24);
    }
    if let Some(font) = kv.get("font") {
        cfg.font = Some((*font).to_string());
    }
    if let Some(sm) = kv.get("safe_margin").and_then(|s| s.parse::<f32>().ok())
        && sm.is_finite()
    {
        cfg.safe_margin = Some(sm);
    }
    if let Some(mw) = kv.get("max_w").and_then(|s| s.parse::<f32>().ok())
        && mw.is_finite()
    {
        cfg.max_width = Some(mw);
    }
    if let Some(z) = kv.get("z").and_then(|s| s.parse::<i32>().ok()) {
        cfg.z_index = z;
    }

    let (sub_layers, sub_anims) =
        synthesize_subtitle_layers(&cues, &cfg, scene.canvas.width, scene.canvas.height);
    scene.layers.extend(sub_layers);
    scene.animations.extend(sub_anims);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kyne_pipe_script() {
        let script = r#"
            # Hero test
            canvas 1920x1080 @60 dur=4.0 bg=radial(#121A30,#06080E)
            let accent = #5E6AD2
            grade aces exp=1.05 sat=1.08 vig=0.25 bloom=0.3:0.75:1.5
            rect card x=960 y=540 w=700 h=380 r=28 fill=#111827CC stroke=#FFFFFF22:1.5 shadow=0:20:50:#00000099
            text title "Kyne Engine 引擎" x=960 y=520 size=72 weight=700 fill=$accent align=center
            anim card.y 640 -> 540 t=0.2..1.2 ease=spring(180,18,1)
            audio hit synth=sub_hit t=0.2 vol=-6db
        "#;
        let scene = parse_scene(script).unwrap();
        assert_eq!(scene.canvas.width, 1920);
        assert_eq!(scene.canvas.fps, 60);
        assert_eq!(scene.total_frames(), 240);
        assert_eq!(scene.layers.len(), 2);
        assert_eq!(scene.animations.len(), 1);
        assert_eq!(scene.audio.len(), 1);
    }

    #[test]
    fn json_roundtrip_works() {
        let scene = parse_scene("canvas 1280x720 @30 dur=2.0\nrect a w=100 h=100").unwrap();
        let json = serialize_scene(&scene);
        let parsed = parse_scene(&json).unwrap();
        assert_eq!(parsed.canvas.width, 1280);
        assert_eq!(parsed.layers.len(), 1);
    }
}
