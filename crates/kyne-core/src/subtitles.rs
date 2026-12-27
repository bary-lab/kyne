//! Zero-dependency `.srt` (SubRip), `.vtt` (WebVTT), and Whisper JSON word-timestamp parser
//! + declarative word-level animated TikTok / Reels / Shorts caption synthesizer.

use crate::color::{BlendMode, Fill, Rgba8};
use crate::scene::{
    AnimTrack, Easing, EnterExit, Layer, LayerKind, Shadow, Stroke, TextAlign, TextStagger,
    Transform2D,
};

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleWord {
    pub text: String,
    pub start: f32,
    pub end: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleCue {
    pub start: f32,
    pub end: f32,
    pub text: String,
    /// Optional explicit per-word timestamps (from Whisper JSON or WebVTT inline `<HH:MM:SS.mmm>` tags).
    pub words: Vec<SubtitleWord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubtitleStyle {
    /// Viral Shorts/TikTok/Reels style: broadcast-safe dark frosted pill + active-word accent highlight pill.
    #[default]
    Pill,
    /// Frosted dark backdrop + sequential word-by-word glowing karaoke highlight.
    Karaoke,
    /// Clean broadcast cinema lower-third caption with subtle dark scrim.
    Cinema,
    /// Bold solid dark high-contrast box with active-word accent highlight.
    Boxed,
}

impl SubtitleStyle {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "karaoke" | "glow" => Self::Karaoke,
            "cinema" | "clean" | "film" => Self::Cinema,
            "boxed" | "box" | "broadcast" => Self::Boxed,
            _ => Self::Pill,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SubtitleConfig {
    pub id_prefix: String,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub size: Option<f32>,
    pub weight: u16,
    pub style: SubtitleStyle,
    pub accent: Rgba8,
    pub fill: Option<Fill>,
    pub bg_color: Option<Rgba8>,
    pub max_words: usize,
    pub font: Option<String>,
    pub safe_margin: Option<f32>,
    pub max_width: Option<f32>,
    pub z_index: i32,
}

impl Default for SubtitleConfig {
    fn default() -> Self {
        Self {
            id_prefix: "sub".into(),
            x: None,
            y: None,
            size: None,
            weight: 800,
            style: SubtitleStyle::Pill,
            accent: Rgba8::new(56, 189, 248, 255),
            fill: None,
            bg_color: None,
            max_words: 4,
            font: None,
            safe_margin: None,
            max_width: None,
            z_index: 50,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CaptionChunk {
    pub start: f32,
    pub end: f32,
    pub text: String,
    pub words: Vec<SubtitleWord>,
}

/// Auto-detect and parse `.srt` (SubRip), `.vtt` (WebVTT), or Whisper-style JSON subtitles.
/// Resilient to BOM, Windows CRLF, inline HTML/ASS tags, and malformed SRT/VTT cue blocks.
pub fn parse_subtitles(input: &str) -> Result<Vec<SubtitleCue>, String> {
    let cleaned = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return parse_whisper_json(trimmed);
    }
    if trimmed.starts_with("WEBVTT") {
        return Ok(parse_vtt(cleaned));
    }
    Ok(parse_srt(cleaned))
}

fn parse_whisper_json(input: &str) -> Result<Vec<SubtitleCue>, String> {
    let val: serde_json::Value =
        serde_json::from_str(input).map_err(|e| format!("invalid subtitle JSON: {e}"))?;

    let mut cues = Vec::new();

    if let Some(segments) = val.get("segments").and_then(|v| v.as_array()) {
        for seg in segments {
            if let Some(cue) = parse_json_cue(seg) {
                cues.push(cue);
            }
        }
        return Ok(cues);
    }

    if let Some(words_arr) = val.get("words").and_then(|v| v.as_array()) {
        let words = parse_json_words(words_arr);
        if !words.is_empty() {
            let start = words.first().map_or(0.0, |w| w.start);
            let end = words.last().map_or(start + 0.5, |w| w.end);
            let text = join_word_texts(&words);
            cues.push(SubtitleCue {
                start,
                end,
                text,
                words,
            });
        }
        return Ok(cues);
    }

    if let Some(arr) = val.as_array() {
        // Distinguish array of word objects (`{"word": ...}`) vs array of cue objects (`{"text": ...}`).
        let is_word_list = arr
            .first()
            .is_some_and(|item| item.get("word").is_some() && item.get("text").is_none());
        if is_word_list {
            let words = parse_json_words(arr);
            if !words.is_empty() {
                let start = words.first().map_or(0.0, |w| w.start);
                let end = words.last().map_or(start + 0.5, |w| w.end);
                let text = join_word_texts(&words);
                cues.push(SubtitleCue {
                    start,
                    end,
                    text,
                    words,
                });
            }
        } else {
            for item in arr {
                if let Some(cue) = parse_json_cue(item) {
                    cues.push(cue);
                }
            }
        }
        return Ok(cues);
    }

    Err("unrecognized subtitle JSON structure (expected `segments`, `words`, or cue array)".into())
}

fn json_f32(v: &serde_json::Value) -> Option<f32> {
    v.as_f64()
        .map(|n| n as f32)
        .or_else(|| v.as_str().and_then(parse_timestamp_or_seconds))
        .filter(|n| n.is_finite() && *n >= 0.0)
}

fn parse_json_words(arr: &[serde_json::Value]) -> Vec<SubtitleWord> {
    let mut out = Vec::new();
    for item in arr {
        let raw_text = item
            .get("word")
            .or_else(|| item.get("text"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let text = strip_markup_tags(raw_text).trim().to_string();
        if text.is_empty() {
            continue;
        }
        let Some(start) = item.get("start").and_then(json_f32) else {
            continue;
        };
        let end = item
            .get("end")
            .and_then(json_f32)
            .unwrap_or(start + 0.25)
            .max(start + 0.02);
        out.push(SubtitleWord { text, start, end });
    }
    out
}

fn parse_json_cue(item: &serde_json::Value) -> Option<SubtitleCue> {
    let words = item
        .get("words")
        .and_then(|v| v.as_array())
        .map(|a| parse_json_words(a))
        .unwrap_or_default();
    let raw_text = item
        .get("text")
        .or_else(|| item.get("word"))
        .and_then(|v| v.as_str())
        .map(strip_markup_tags)
        .unwrap_or_else(|| join_word_texts(&words));
    let text = normalize_whitespace(&raw_text);
    if text.is_empty() && words.is_empty() {
        return None;
    }
    let start = item
        .get("start")
        .and_then(json_f32)
        .or_else(|| words.first().map(|w| w.start))?;
    let end = item
        .get("end")
        .and_then(json_f32)
        .or_else(|| words.last().map(|w| w.end))
        .unwrap_or(start + 1.0);
    if !end.is_finite() || end <= start {
        return None;
    }
    Some(SubtitleCue {
        start,
        end,
        text: if text.is_empty() {
            join_word_texts(&words)
        } else {
            text
        },
        words,
    })
}

fn parse_srt(input: &str) -> Vec<SubtitleCue> {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let Some(ts_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let Some((start, end)) = parse_time_range(lines[ts_idx]) else {
            continue;
        };
        if ts_idx + 1 >= lines.len() {
            continue;
        }
        let raw_text = lines[ts_idx + 1..].join(" ");
        let text = normalize_whitespace(&strip_markup_tags(&raw_text));
        if text.is_empty() {
            continue;
        }
        cues.push(SubtitleCue {
            start,
            end,
            text,
            words: Vec::new(),
        });
    }
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    cues
}

fn parse_vtt(input: &str) -> Vec<SubtitleCue> {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for (idx, block) in normalized.split("\n\n").enumerate() {
        let trimmed = block.trim();
        if trimmed.is_empty() {
            continue;
        }
        if idx == 0 && trimmed.starts_with("WEBVTT") {
            continue;
        }
        if trimmed.starts_with("NOTE")
            || trimmed.starts_with("STYLE")
            || trimmed.starts_with("REGION")
        {
            continue;
        }
        let lines: Vec<&str> = trimmed
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let Some(ts_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let Some((start, end)) = parse_time_range(lines[ts_idx]) else {
            continue;
        };
        if ts_idx + 1 >= lines.len() {
            continue;
        }
        let raw_body = lines[ts_idx + 1..].join(" ");
        let words = parse_vtt_inline_word_timestamps(&raw_body, start, end);
        let text = normalize_whitespace(&strip_markup_tags(&raw_body));
        if text.is_empty() {
            continue;
        }
        cues.push(SubtitleCue {
            start,
            end,
            text,
            words,
        });
    }
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    cues
}

/// Extract WebVTT karaoke inline timestamps like `Word <00:00:01.200>two <00:00:01.600>three`.
fn parse_vtt_inline_word_timestamps(raw: &str, cue_start: f32, cue_end: f32) -> Vec<SubtitleWord> {
    if !raw.contains('<') {
        return Vec::new();
    }
    let mut segments: Vec<(f32, String)> = Vec::new();
    let mut cur_t = cue_start;
    let mut cur_buf = String::new();
    let mut found_inline_ts = false;
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_end) = raw[i + 1..].find('>')
        {
            let tag = &raw[i + 1..i + 1 + rel_end];
            if let Some(ts) = parse_timestamp(tag.trim()) {
                found_inline_ts = true;
                let cleaned = normalize_whitespace(&strip_markup_tags(&cur_buf));
                if !cleaned.is_empty() {
                    segments.push((cur_t, cleaned));
                }
                cur_buf.clear();
                cur_t = ts.clamp(cue_start, cue_end);
                i += rel_end + 2;
                continue;
            }
            // Skip non-timestamp VTT markup tag (`<c>`, `</c>`, `<v Speaker>`, etc.)
            i += rel_end + 2;
            continue;
        }
        let ch = raw[i..].chars().next().unwrap();
        cur_buf.push(ch);
        i += ch.len_utf8();
    }
    if !found_inline_ts {
        return Vec::new();
    }
    let cleaned = normalize_whitespace(&strip_markup_tags(&cur_buf));
    if !cleaned.is_empty() {
        segments.push((cur_t, cleaned));
    }

    let mut words = Vec::new();
    for (idx, (seg_start, seg_text)) in segments.iter().enumerate() {
        let seg_end = segments
            .get(idx + 1)
            .map_or(cue_end, |(next_t, _)| *next_t)
            .max(*seg_start + 0.02);
        let sub_tokens = tokenize_caption_units(seg_text);
        distribute_words(&sub_tokens, *seg_start, seg_end, &mut words);
    }
    words
}

fn parse_time_range(line: &str) -> Option<(f32, f32)> {
    let (left, right) = line.split_once("-->")?;
    let start_tok = left.split_whitespace().next()?;
    let end_tok = right.split_whitespace().next()?;
    let start = parse_timestamp(start_tok)?;
    let end = parse_timestamp(end_tok)?;
    if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
        return None;
    }
    Some((start, end))
}

fn parse_timestamp_or_seconds(s: &str) -> Option<f32> {
    let t = s.trim();
    if t.contains(':') {
        parse_timestamp(t)
    } else {
        t.parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0)
    }
}

/// Parse `HH:MM:SS,mmm`, `HH:MM:SS.mmm`, or `MM:SS.mmm` / `MM:SS,mmm` into seconds.
pub fn parse_timestamp(raw: &str) -> Option<f32> {
    let s = raw.trim().replace(',', ".");
    let parts: Vec<&str> = s.split(':').collect();
    match parts.as_slice() {
        [hh, mm, ss] => {
            let h: f64 = hh.parse().ok()?;
            let m: f64 = mm.parse().ok()?;
            let sec: f64 = ss.parse().ok()?;
            if !h.is_finite() || !m.is_finite() || !sec.is_finite() || h < 0.0 || m < 0.0 || sec < 0.0
            {
                return None;
            }
            if m >= 60.0 || sec >= 60.0 {
                return None;
            }
            Some((h * 3600.0 + m * 60.0 + sec) as f32)
        }
        [mm, ss] => {
            let m: f64 = mm.parse().ok()?;
            let sec: f64 = ss.parse().ok()?;
            if !m.is_finite() || !sec.is_finite() || m < 0.0 || sec < 0.0 || sec >= 60.0 {
                return None;
            }
            Some((m * 60.0 + sec) as f32)
        }
        _ => None,
    }
}

fn strip_markup_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_angle = false;
    let mut in_brace = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_angle = true,
            '>' if in_angle => in_angle = false,
            '{' => in_brace = true,
            '}' if in_brace => in_brace = false,
            _ if !in_angle && !in_brace => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

fn normalize_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[inline]
fn is_cjk(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x2E80..=0x2FFF
            | 0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3100..=0x312F
            | 0x31F0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFFEF
            | 0x20000..=0x2A6DF
    )
}

/// Tokenize mixed Latin + CJK caption text into natural word units.
/// Latin/numeric sequences stay grouped as words; CJK ideograph runs split into crisp 2-char
/// rhythm units so `max_words=4` produces clean, readable bilingual short-form captions.
pub fn tokenize_caption_units(text: &str) -> Vec<String> {
    let mut units = Vec::new();
    for raw_tok in text.split_whitespace() {
        let mut latin_buf = String::new();
        let mut cjk_buf = String::new();
        let mut cjk_count = 0usize;

        for ch in raw_tok.chars() {
            if is_cjk(ch) {
                if !latin_buf.is_empty() {
                    units.push(std::mem::take(&mut latin_buf));
                }
                cjk_buf.push(ch);
                cjk_count += 1;
                if cjk_count >= 2 {
                    units.push(std::mem::take(&mut cjk_buf));
                    cjk_count = 0;
                }
            } else {
                if !cjk_buf.is_empty() {
                    units.push(std::mem::take(&mut cjk_buf));
                    cjk_count = 0;
                }
                latin_buf.push(ch);
            }
        }
        if !cjk_buf.is_empty() {
            units.push(cjk_buf);
        }
        if !latin_buf.is_empty() {
            units.push(latin_buf);
        }
    }
    units
}

fn word_speaking_weight(word: &str) -> f32 {
    let mut w = 0.0f32;
    for ch in word.chars() {
        if is_cjk(ch) {
            w += 1.8;
        } else if ch.is_alphanumeric() {
            w += 1.0;
        } else {
            w += 0.35;
        }
    }
    w.max(1.0)
}

fn distribute_words(tokens: &[String], start: f32, end: f32, out: &mut Vec<SubtitleWord>) {
    if tokens.is_empty() {
        return;
    }
    let dur = (end - start).max(0.05);
    let weights: Vec<f32> = tokens.iter().map(|t| word_speaking_weight(t)).collect();
    let total_w: f32 = weights.iter().sum::<f32>().max(1.0);
    let mut cursor = start;
    for (i, (tok, w)) in tokens.iter().zip(weights.iter()).enumerate() {
        let next = if i + 1 == tokens.len() {
            end.max(cursor + 0.02)
        } else {
            (cursor + dur * (*w / total_w)).min(end)
        };
        out.push(SubtitleWord {
            text: tok.clone(),
            start: cursor,
            end: next.max(cursor + 0.02),
        });
        cursor = next;
    }
}

fn join_word_texts(words: &[SubtitleWord]) -> String {
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            let prev_cjk = out.chars().last().is_some_and(is_cjk);
            let next_cjk = w.text.chars().next().is_some_and(is_cjk);
            if !(prev_cjk && next_cjk) {
                out.push(' ');
            }
        }
        out.push_str(&w.text);
    }
    out
}

impl SubtitleCue {
    /// Return explicit word timings when present, or synthesized weighted word timings.
    pub fn timed_words(&self) -> Vec<SubtitleWord> {
        if !self.words.is_empty() {
            return self.words.clone();
        }
        let tokens = tokenize_caption_units(&self.text);
        let mut words = Vec::with_capacity(tokens.len());
        distribute_words(&tokens, self.start, self.end, &mut words);
        words
    }
}

/// Split cues into short-form chunks of at most `max_words` tokens each with non-overlapping times.
pub fn chunk_subtitles(cues: &[SubtitleCue], max_words: usize) -> Vec<CaptionChunk> {
    let cap = max_words.clamp(1, 24);
    let mut chunks = Vec::new();
    for cue in cues {
        let words = cue.timed_words();
        if words.is_empty() {
            continue;
        }
        for group in words.chunks(cap) {
            let start = group.first().map_or(cue.start, |w| w.start);
            let end = group.last().map_or(cue.end, |w| w.end).max(start + 0.08);
            chunks.push(CaptionChunk {
                start,
                end,
                text: join_word_texts(group),
                words: group.to_vec(),
            });
        }
    }
    chunks.sort_by(|a, b| a.start.total_cmp(&b.start));
    // Clamp adjacent overlapping chunk end times so two captions never collide on screen.
    for i in 0..chunks.len().saturating_sub(1) {
        let next_start = chunks[i + 1].start;
        if chunks[i].end > next_start {
            chunks[i].end = (next_start - 0.015).max(chunks[i].start + 0.05);
        }
    }
    chunks
}

fn estimate_caption_box(text: &str, size: f32, max_width: f32) -> (f32, f32) {
    let mut units = 0.0f32;
    for ch in text.chars() {
        units += if is_cjk(ch) {
            1.02
        } else if ch.is_whitespace() {
            0.32
        } else {
            0.62
        };
    }
    let single_w = units * size;
    let lines = (single_w / max_width.max(size * 2.0)).ceil().clamp(1.0, 4.0);
    let w = (single_w.min(max_width) + size * 1.45).min(max_width + size * 0.9);
    let h = lines * size * 1.30 + size * 0.92;
    (w.max(size * 3.2), h.max(96.0))
}

/// Synthesize timed animated word-level caption layers + karaoke/spring `AnimTrack`s from cues.
pub fn synthesize_subtitle_layers(
    cues: &[SubtitleCue],
    cfg: &SubtitleConfig,
    canvas_w: u32,
    canvas_h: u32,
) -> (Vec<Layer>, Vec<AnimTrack>) {
    let chunks = chunk_subtitles(cues, cfg.max_words);
    if chunks.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let cw = canvas_w.max(64) as f32;
    let ch = canvas_h.max(64) as f32;
    let is_vertical = ch > cw;

    let safe_margin = cfg
        .safe_margin
        .unwrap_or_else(|| (cw * 0.075).max(64.0))
        .clamp(24.0, cw * 0.30);
    let default_size = if is_vertical {
        (cw * 0.048).clamp(36.0, 62.0)
    } else {
        (ch * 0.046).clamp(32.0, 56.0)
    };
    let size = cfg.size.unwrap_or(default_size).clamp(14.0, 160.0);
    let cx = cfg.x.unwrap_or(cw * 0.5);
    let cy = cfg
        .y
        .unwrap_or(if is_vertical { ch * 0.76 } else { ch * 0.85 })
        .clamp(ch * 0.10, ch * 0.90);
    let max_w = cfg
        .max_width
        .unwrap_or_else(|| (cw - safe_margin * 2.0).max(160.0))
        .clamp(120.0, (cw - safe_margin * 2.0).max(120.0));

    let accent = cfg.accent;
    // Choose crisp dark or white ink on top of the active-word accent pill for WCAG contrast!
    let accent_luma = (0.2126 * accent.r as f32 + 0.7152 * accent.g as f32 + 0.0722 * accent.b as f32) / 255.0;
    let pill_active_ink = if accent_luma > 0.56 {
        Rgba8::new(6, 10, 22, 255)
    } else {
        Rgba8::new(255, 255, 255, 255)
    };

    let mut layers = Vec::with_capacity(chunks.len() * 2);
    let mut anims = Vec::with_capacity(chunks.len() * 5);

    for (idx, chunk) in chunks.iter().enumerate() {
        let dur = (chunk.end - chunk.start).max(0.08);
        let enter = if chunk.start > 0.02 {
            Some(EnterExit {
                kind: "scale_pop".into(),
                duration: (dur * 0.16).clamp(0.06, 0.15),
            })
        } else {
            None
        };
        let exit = Some(EnterExit {
            kind: "fade".into(),
            duration: (dur * 0.10).clamp(0.04, 0.09),
        });

        let bg_id = format!("{}_bg_{idx:03}", cfg.id_prefix);
        let txt_id = format!("{}_txt_{idx:03}", cfg.id_prefix);
        let (box_w, box_h) = estimate_caption_box(&chunk.text, size, max_w);
        let clamped_box_w = box_w.min(cw - safe_margin * 1.4);

        let (bg_fill, bg_stroke, bg_blur, bg_radius, txt_fill, txt_hl, active_pill, txt_glow) =
            match cfg.style {
                SubtitleStyle::Pill => (
                    Fill::solid(cfg.bg_color.unwrap_or(Rgba8::new(7, 11, 24, 224))),
                    Some(Stroke {
                        color: Rgba8::new(accent.r, accent.g, accent.b, 92),
                        width: 1.6,
                    }),
                    18.0,
                    (box_h * 0.28).clamp(20.0, 32.0),
                    cfg.fill
                        .clone()
                        .unwrap_or_else(|| Fill::solid(Rgba8::new(226, 232, 240, 255))),
                    Some(Fill::solid(pill_active_ink)),
                    Some(accent),
                    None,
                ),
                SubtitleStyle::Karaoke => (
                    Fill::solid(cfg.bg_color.unwrap_or(Rgba8::new(9, 14, 30, 214))),
                    Some(Stroke {
                        color: Rgba8::new(accent.r, accent.g, accent.b, 76),
                        width: 1.4,
                    }),
                    20.0,
                    (box_h * 0.28).clamp(20.0, 32.0),
                    cfg.fill
                        .clone()
                        .unwrap_or_else(|| Fill::solid(Rgba8::new(148, 163, 184, 255))),
                    Some(Fill::solid(accent)),
                    None,
                    Some(Shadow {
                        dx: 0.0,
                        dy: 0.0,
                        blur: 10.0,
                        color: Rgba8::new(accent.r, accent.g, accent.b, 170),
                    }),
                ),
                SubtitleStyle::Cinema => (
                    Fill::solid(cfg.bg_color.unwrap_or(Rgba8::new(4, 7, 17, 186))),
                    None,
                    12.0,
                    18.0,
                    cfg.fill
                        .clone()
                        .unwrap_or_else(|| Fill::solid(Rgba8::new(248, 250, 252, 255))),
                    Some(Fill::solid(accent)),
                    None,
                    None,
                ),
                SubtitleStyle::Boxed => (
                    Fill::solid(cfg.bg_color.unwrap_or(Rgba8::new(9, 13, 22, 240))),
                    Some(Stroke {
                        color: Rgba8::new(255, 255, 255, 58),
                        width: 1.6,
                    }),
                    0.0,
                    16.0,
                    cfg.fill
                        .clone()
                        .unwrap_or_else(|| Fill::solid(Rgba8::new(255, 255, 255, 255))),
                    Some(Fill::solid(accent)),
                    None,
                    None,
                ),
            };

        // 1. Broadcast-safe backdrop pill / scrim layer
        layers.push(Layer {
            id: bg_id.clone(),
            parent: None,
            mask: None,
            invert_mask: false,
            start: chunk.start,
            end: Some(chunk.end),
            transform: Transform2D {
                x: cx,
                y: cy,
                ..Default::default()
            },
            opacity: 1.0,
            z_index: cfg.z_index,
            blend: BlendMode::Normal,
            blur: 0.0,
            backdrop_blur: bg_blur,
            shadow: Some(Shadow {
                dx: 0.0,
                dy: 14.0,
                blur: 36.0,
                color: Rgba8::new(0, 0, 0, 155),
            }),
            enter: enter.clone(),
            exit: exit.clone(),
            kind: LayerKind::Rect {
                w: clamped_box_w,
                h: box_h,
                radius: bg_radius,
                fill: bg_fill,
                stroke: bg_stroke,
            },
        });

        // 2. Word-level animated caption text layer
        layers.push(Layer {
            id: txt_id.clone(),
            parent: None,
            mask: None,
            invert_mask: false,
            start: chunk.start,
            end: Some(chunk.end),
            transform: Transform2D {
                x: cx,
                y: cy,
                ..Default::default()
            },
            opacity: 1.0,
            z_index: cfg.z_index + 1,
            blend: BlendMode::Normal,
            blur: 0.0,
            backdrop_blur: 0.0,
            shadow: Some(Shadow {
                dx: 0.0,
                dy: 3.0,
                blur: 10.0,
                color: Rgba8::new(0, 0, 0, 190),
            }),
            enter,
            exit,
            kind: LayerKind::Text {
                content: chunk.text.clone(),
                size,
                weight: if cfg.style == SubtitleStyle::Cinema {
                    600
                } else {
                    cfg.weight
                },
                fill: txt_fill,
                align: TextAlign::Center,
                tracking: -0.6,
                line_height: 1.28,
                max_width: Some(max_w),
                font: cfg.font.clone(),
                mono: false,
                tabular: false,
                reveal: 1.0,
                stagger: TextStagger::None,
                karaoke: 0.001,
                highlight: txt_hl,
                active_pill,
                glow: txt_glow,
            },
        });

        // 3. Piecewise exact word-timestamp karaoke tracks
        let n_words = chunk.words.len().max(1);
        for (wi, w) in chunk.words.iter().enumerate() {
            let k0 = (wi as f32 / n_words as f32).max(0.001);
            let k1 = ((wi + 1) as f32 / n_words as f32).min(1.0);
            let ws = w.start.clamp(chunk.start, chunk.end);
            let we = w.end.clamp(ws + 0.015, chunk.end.max(ws + 0.015));
            anims.push(AnimTrack {
                target: txt_id.clone(),
                property: "karaoke".into(),
                start: ws,
                end: we,
                from: k0,
                to: k1,
                easing: Easing::Linear,
            });
        }
    }

    (layers, anims)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_srt_with_cjk_latin_crlf_and_html_tags() {
        let srt = "\u{FEFF}1\r\n00:00:00,200 --> 00:00:01,800\r\n<i>Zero Chromium.</i>\r\n<b>纯 Rust 极速引擎!</b>\r\n\r\n2\r\n00:00:02,000 --> 00:00:03,500\r\n{\\an8}Ship 60fps AI Shorts\r\n";
        let cues = parse_subtitles(srt).expect("valid SRT parses");
        assert_eq!(cues.len(), 2);
        assert!((cues[0].start - 0.2).abs() < 1e-3);
        assert!((cues[0].end - 1.8).abs() < 1e-3);
        assert_eq!(cues[0].text, "Zero Chromium. 纯 Rust 极速引擎!");
        assert_eq!(cues[1].text, "Ship 60fps AI Shorts");
        let words = cues[0].timed_words();
        assert!(words.len() >= 5, "expected mixed Latin+CJK words: {words:?}");
        assert!((words.first().unwrap().start - 0.2).abs() < 1e-3);
        assert!((words.last().unwrap().end - 1.8).abs() < 1e-2);
    }

    #[test]
    fn parses_webvtt_with_notes_and_inline_word_timestamps() {
        let vtt = r#"WEBVTT

NOTE This comment block should be ignored

00:00.500 --> 00:02.100 align:center
<c>Kyne</c> <00:00:00.900>renders <00:00:01.400>native <00:00:01.800>video

00:02.400 --> 00:04.000
极速渲染引擎
"#;
        let cues = parse_subtitles(vtt).expect("valid VTT parses");
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].words.len(), 4);
        assert!((cues[0].words[1].start - 0.9).abs() < 1e-3);
        assert_eq!(cues[0].words[1].text, "renders");
        assert_eq!(cues[1].text, "极速渲染引擎");
    }

    #[test]
    fn parses_whisper_json_word_timestamps_and_rejects_broken_json() {
        let whisper = r#"{
            "segments": [
                {
                    "start": 0.1,
                    "end": 1.6,
                    "text": "One binary zero bloat",
                    "words": [
                        {"word": "One", "start": 0.1, "end": 0.4},
                        {"word": "binary", "start": 0.4, "end": 0.85},
                        {"word": "zero", "start": 0.85, "end": 1.2},
                        {"word": "bloat", "start": 1.2, "end": 1.6}
                    ]
                }
            ]
        }"#;
        let cues = parse_subtitles(whisper).expect("whisper JSON parses");
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].words.len(), 4);
        assert_eq!(cues[0].words[2].text, "zero");
        assert!((cues[0].words[2].start - 0.85).abs() < 1e-3);

        assert!(
            parse_subtitles("{ \"segments\": [ broken").is_err(),
            "malformed JSON must error cleanly"
        );
    }

    #[test]
    fn malformed_srt_timestamps_skip_safely_without_panicking() {
        let messy = r#"
1
not_a_timestamp --> still_bad
Should be skipped

2
00:00:05,000 --> 00:00:02,000
Inverted time should be skipped

3
00:99:99,000 --> 00:99:99,999
Out-of-range minutes should be skipped

4
00:00:01,000 --> 00:00:02,500
Surviving clean caption
"#;
        let cues = parse_subtitles(messy).expect("resilient SRT parse");
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "Surviving clean caption");
    }

    #[test]
    fn chunks_and_synthesizes_non_overlapping_caption_timeline() {
        let srt = "1\n00:00:00,000 --> 00:00:02,000\nOne two three four five six\n\n2\n00:00:01,950 --> 00:00:03,200\nNext beat drops\n";
        let cues = parse_subtitles(srt).unwrap();
        let cfg = SubtitleConfig {
            max_words: 3,
            style: SubtitleStyle::Pill,
            ..Default::default()
        };
        let (layers, anims) = synthesize_subtitle_layers(&cues, &cfg, 1080, 1920);
        // 3 chunks (3 words, 3 words, 3 words) * 2 layers (rect + text) = 6 layers
        assert_eq!(layers.len(), 6);
        // 9 total words -> 9 karaoke animation tracks
        assert_eq!(anims.len(), 9);
        // Verify strictly non-overlapping chunk times
        assert!(layers[0].end.unwrap() <= layers[4].start);
    }
}
