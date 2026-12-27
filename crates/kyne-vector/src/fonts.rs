use crate::raster::{CoverageMask, FillRule, Path, rasterize_path_tight};
use kyne_core::TextAlign;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

#[derive(Debug, Clone)]
struct LoadedFont {
    data: Arc<Vec<u8>>,
    face_index: u32,
    supports_variation: bool,
}

struct FontBank {
    sans_weights: Vec<(u16, LoadedFont)>,
    mono_weights: Vec<(u16, LoadedFont)>,
    cjk_weights: Vec<(u16, LoadedFont)>,
    custom: RwLock<HashMap<String, LoadedFont>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphCacheKey {
    role_id: u32,
    glyph_id: u16,
    size_tenths: u32,
    weight_bucket: u16,
    sub_x: u8,
}

static FONT_BANK: OnceLock<FontBank> = OnceLock::new();
static GLYPH_CACHE: OnceLock<RwLock<HashMap<GlyphCacheKey, Arc<CoverageMask>>>> = OnceLock::new();
static LAYOUT_CACHE: OnceLock<RwLock<HashMap<u64, TextLayout>>> = OnceLock::new();

fn font_bank() -> &'static FontBank {
    FONT_BANK.get_or_init(discover_system_fonts)
}

fn glyph_cache() -> &'static RwLock<HashMap<GlyphCacheKey, Arc<CoverageMask>>> {
    GLYPH_CACHE.get_or_init(|| RwLock::new(HashMap::with_capacity(2048)))
}

fn layout_cache() -> &'static RwLock<HashMap<u64, TextLayout>> {
    LAYOUT_CACHE.get_or_init(|| RwLock::new(HashMap::with_capacity(512)))
}

struct NullOutline {
    count: usize,
}
impl OutlineBuilder for NullOutline {
    fn move_to(&mut self, _: f32, _: f32) {
        self.count += 1;
    }
    fn line_to(&mut self, _: f32, _: f32) {
        self.count += 1;
    }
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.count += 1;
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.count += 1;
    }
    fn close(&mut self) {}
}

fn probe_outline(face: &Face<'_>, probe_char: char) -> bool {
    let Some(gid) = face.glyph_index(probe_char) else {
        return false;
    };
    let mut null = NullOutline { count: 0 };
    face.outline_glyph(gid, &mut null).is_some() && null.count > 0
}

fn load_font_file(path: &FsPath, preferred_index: u32, probe_char: char) -> Option<LoadedFont> {
    let bytes = std::fs::read(path).ok()?;
    let shared = Arc::new(bytes);
    let mut face = Face::parse(&shared, preferred_index).ok()?;
    let mut supports_variation = false;
    if face.is_variable() {
        let _ = face.set_variation(Tag::from_bytes(b"wght"), 700.0);
        if probe_outline(&face, probe_char) {
            supports_variation = true;
        } else {
            // Re-parse without variation to test static default outlines.
            face = Face::parse(&shared, preferred_index).ok()?;
            if !probe_outline(&face, probe_char) {
                return None;
            }
        }
    } else if !probe_outline(&face, probe_char) {
        return None;
    }
    Some(LoadedFont {
        data: shared,
        face_index: preferred_index,
        supports_variation,
    })
}

fn discover_pingfang_ttc() -> Option<PathBuf> {
    let direct = PathBuf::from("/System/Library/Fonts/PingFang.ttc");
    if direct.exists() {
        return Some(direct);
    }
    let assets_root = FsPath::new("/System/Library/AssetsV2");
    if let Ok(entries) = std::fs::read_dir(assets_root) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if s.contains("MobileAsset_Font")
                && let Ok(sub_entries) = std::fs::read_dir(entry.path())
            {
                for sub in sub_entries.flatten() {
                    let candidate = sub.path().join("AssetData/PingFang.ttc");
                    if candidate.exists() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    None
}

fn load_ttc_weights(
    path: &FsPath,
    prefer_sc: bool,
    probe_char: char,
    exclude_italic_condensed: bool,
) -> Vec<(u16, LoadedFont)> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let shared = Arc::new(bytes);
    let count = ttf_parser::fonts_in_collection(&shared).unwrap_or(1);
    let mut best: HashMap<u16, (i32, LoadedFont)> = HashMap::new();

    for idx in 0..count {
        let Ok(face) = Face::parse(&shared, idx) else {
            continue;
        };
        if exclude_italic_condensed && (face.is_italic() || face.is_oblique()) {
            continue;
        }
        if !probe_outline(&face, probe_char) {
            continue;
        }
        let weight = face.weight().to_number();
        let mut score = 0i32;
        let mut skip = false;
        for name in face.names() {
            if let Some(s) = name.to_string() {
                if exclude_italic_condensed
                    && (s.contains("Condensed") || s.contains("Italic") || s.contains("Oblique"))
                {
                    skip = true;
                }
                if prefer_sc {
                    if s.contains("SC") || s.contains("GB") {
                        score += 20;
                    } else if s.contains("TC") || s.contains("HK") {
                        score -= 5;
                    }
                }
                if s.contains("Regular") || s.contains("Medium") || s.contains("Bold") {
                    score += 2;
                }
            }
        }
        if skip {
            continue;
        }
        let mut supports_variation = false;
        if face.is_variable()
            && let Ok(mut vf) = Face::parse(&shared, idx)
        {
            let _ = vf.set_variation(Tag::from_bytes(b"wght"), 700.0);
            supports_variation = probe_outline(&vf, probe_char);
        }
        let entry = LoadedFont {
            data: Arc::clone(&shared),
            face_index: idx,
            supports_variation,
        };
        let replace = best.get(&weight).is_none_or(|(old_s, _)| score > *old_s);
        if replace {
            best.insert(weight, (score, entry));
        }
    }
    let mut vec: Vec<(u16, LoadedFont)> = best.into_iter().map(|(w, (_, f))| (w, f)).collect();
    vec.sort_by_key(|(w, _)| *w);
    vec
}

fn load_weight_family(candidates: &[(u16, PathBuf)], probe_char: char) -> Vec<(u16, LoadedFont)> {
    let mut weights = Vec::new();
    for (w, p) in candidates {
        if let Some(f) = load_font_file(p, 0, probe_char) {
            weights.push((*w, f));
        }
    }
    weights.sort_by_key(|(w, _)| *w);
    weights
}

fn windows_fonts_dir() -> PathBuf {
    std::env::var_os("WINDIR")
        .map(|w| PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"))
}

fn discover_system_fonts() -> FontBank {
    // Prefer rich multi-weight sans collections (HelveticaNeue / Avenir Next / SFNS if supported).
    let mut sans_weights = Vec::new();
    let sans_ttc_candidates = [
        "/System/Library/Fonts/HelveticaNeue.ttc",
        "/System/Library/Fonts/Avenir Next.ttc",
        "/System/Library/Fonts/Helvetica.ttc",
    ];
    for p in sans_ttc_candidates {
        let pb = FsPath::new(p);
        if pb.exists() {
            sans_weights = load_ttc_weights(pb, false, 'A', true);
            if sans_weights.len() >= 3 {
                break;
            }
        }
    }
    if sans_weights.is_empty() {
        let win_fonts = windows_fonts_dir();
        let sans_families: Vec<Vec<(u16, PathBuf)>> = vec![
            vec![
                (300, win_fonts.join("segoeuil.ttf")),
                (400, win_fonts.join("segoeui.ttf")),
                (600, win_fonts.join("seguisb.ttf")),
                (700, win_fonts.join("segoeuib.ttf")),
            ],
            vec![
                (400, win_fonts.join("arial.ttf")),
                (700, win_fonts.join("arialbd.ttf")),
            ],
            vec![
                (400, PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf")),
                (700, PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf")),
            ],
            vec![
                (400, PathBuf::from("/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf")),
                (700, PathBuf::from("/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf")),
            ],
            vec![
                (400, PathBuf::from("/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf")),
                (700, PathBuf::from("/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf")),
            ],
            vec![
                (400, PathBuf::from("/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf")),
                (700, PathBuf::from("/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf")),
            ],
            vec![
                (400, PathBuf::from("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf")),
                (700, PathBuf::from("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf")),
            ],
            vec![(400, PathBuf::from("/System/Library/Fonts/SFNS.ttf"))],
            vec![(400, PathBuf::from("/System/Library/Fonts/Supplemental/Arial.ttf"))],
        ];
        for fam in sans_families {
            sans_weights = load_weight_family(&fam, 'A');
            if !sans_weights.is_empty() {
                break;
            }
        }
    }

    let mut mono_weights = Vec::new();
    let mono_ttc = ["/System/Library/Fonts/Menlo.ttc", "/System/Library/Fonts/Courier.ttc"];
    for p in mono_ttc {
        let pb = FsPath::new(p);
        if pb.exists() {
            mono_weights = load_ttc_weights(pb, false, '0', true);
            if !mono_weights.is_empty() {
                break;
            }
        }
    }
    if mono_weights.is_empty() {
        let win_fonts = windows_fonts_dir();
        let mono_families: Vec<Vec<(u16, PathBuf)>> = vec![
            vec![
                (400, win_fonts.join("consola.ttf")),
                (700, win_fonts.join("consolab.ttf")),
            ],
            vec![(400, win_fonts.join("lucon.ttf"))],
            vec![
                (400, PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf")),
                (700, PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf")),
            ],
            vec![
                (400, PathBuf::from("/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf")),
                (700, PathBuf::from("/usr/share/fonts/truetype/liberation/LiberationMono-Bold.ttf")),
            ],
            vec![(400, PathBuf::from("/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf"))],
            vec![(400, PathBuf::from("/System/Library/Fonts/SFNSMono.ttf"))],
            vec![(400, PathBuf::from("/System/Library/Fonts/Monaco.ttf"))],
        ];
        for fam in mono_families {
            mono_weights = load_weight_family(&fam, '0');
            if !mono_weights.is_empty() {
                break;
            }
        }
    }

    let mut cjk_weights = Vec::new();
    if let Some(pf) = discover_pingfang_ttc() {
        cjk_weights = load_ttc_weights(&pf, true, '永', true);
    }
    if cjk_weights.is_empty() {
        let win_fonts = windows_fonts_dir();
        let cjk_fallbacks = [
            PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"),
            PathBuf::from("/System/Library/Fonts/STHeiti Medium.ttc"),
            PathBuf::from("/System/Library/Fonts/STHeiti Light.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"),
            win_fonts.join("msyh.ttc"),
            win_fonts.join("simsun.ttc"),
            win_fonts.join("YuGothR.ttc"),
        ];
        for pb in &cjk_fallbacks {
            if pb.exists() {
                cjk_weights = load_ttc_weights(pb, true, '永', true);
                if !cjk_weights.is_empty() {
                    break;
                }
            }
        }
    }

    FontBank {
        sans_weights,
        mono_weights,
        cjk_weights,
        custom: RwLock::new(HashMap::new()),
    }
}

fn select_by_weight(list: &[(u16, LoadedFont)], weight: u16) -> Option<&LoadedFont> {
    if list.is_empty() {
        return None;
    }
    list.iter()
        .min_by_key(|(w, _)| (*w as i32 - weight as i32).abs())
        .map(|(_, f)| f)
}

fn load_custom_font(bank: &FontBank, path: &str) -> Option<LoadedFont> {
    if let Ok(guard) = bank.custom.read()
        && let Some(f) = guard.get(path)
    {
        return Some(f.clone());
    }
    let loaded = load_font_file(FsPath::new(path), 0, 'A')?;
    if let Ok(mut guard) = bank.custom.write() {
        guard.insert(path.to_string(), loaded.clone());
    }
    Some(loaded)
}

#[inline]
pub fn is_cjk_char(ch: char) -> bool {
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

#[inline]
fn is_kinsoku_no_start(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。'
            | '、'
            | '！'
            | '？'
            | '：'
            | '；'
            | '）'
            | '】'
            | '》'
            | '」'
            | '”'
            | '.'
            | ','
            | '!'
            | '?'
            | ':'
            | ';'
            | ')'
            | ']'
    )
}

#[inline]
fn is_ascii_alnum(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
}

/// Positioned glyph ready for compositing.
#[derive(Debug, Clone)]
pub struct PositionedGlyph {
    pub ch: char,
    pub x: f32,
    pub baseline_y: f32,
    pub mask: Option<Arc<CoverageMask>>,
    pub char_index: usize,
}

/// Complete laid-out text block with tight bounding metrics (also used by `eval --autofix`).
#[derive(Debug, Clone)]
pub struct TextLayout {
    pub glyphs: Vec<PositionedGlyph>,
    pub width: f32,
    pub height: f32,
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub line_count: usize,
    pub total_chars: usize,
}

#[derive(Debug, Clone)]
pub struct TextStyle<'a> {
    pub size: f32,
    pub weight: u16,
    pub align: TextAlign,
    pub tracking: f32,
    pub line_height: f32,
    pub max_width: Option<f32>,
    pub font_path: Option<&'a str>,
    pub mono: bool,
    pub tabular: bool,
}

struct GlyphOutlineAdapter<'a> {
    path: &'a mut Path,
    scale: f32,
    offset_x: f32,
}

impl OutlineBuilder for GlyphOutlineAdapter<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(x * self.scale + self.offset_x, -y * self.scale);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(x * self.scale + self.offset_x, -y * self.scale);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(
            x1 * self.scale + self.offset_x,
            -y1 * self.scale,
            x * self.scale + self.offset_x,
            -y * self.scale,
        );
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.cubic_to(
            x1 * self.scale + self.offset_x,
            -y1 * self.scale,
            x2 * self.scale + self.offset_x,
            -y2 * self.scale,
            x * self.scale + self.offset_x,
            -y * self.scale,
        );
    }
    fn close(&mut self) {
        self.path.close();
    }
}

fn prepare_face<'a>(loaded: &'a LoadedFont, weight: u16) -> Option<Face<'a>> {
    let mut face = Face::parse(&loaded.data, loaded.face_index).ok()?;
    if loaded.supports_variation {
        let _ = face.set_variation(Tag::from_bytes(b"wght"), weight.clamp(100, 900) as f32);
    }
    Some(face)
}

fn compute_tabular_digit_advance(face: &Face<'_>, scale: f32) -> f32 {
    let mut max_adv = 0.0f32;
    for d in '0'..='9' {
        if let Some(gid) = face.glyph_index(d)
            && let Some(adv) = face.glyph_hor_advance(gid)
        {
            max_adv = max_adv.max(adv as f32 * scale);
        }
    }
    max_adv
}

fn rasterize_cached_glyph(
    face: &Face<'_>,
    role_id: u32,
    gid: GlyphId,
    size_px: f32,
    weight: u16,
    sub_x_frac: f32,
) -> Option<Arc<CoverageMask>> {
    let sub_bucket = ((sub_x_frac.rem_euclid(1.0) * 4.0).floor() as u8).min(3);
    let weight_bucket = ((weight + 25) / 50) * 50;
    let key = GlyphCacheKey {
        role_id,
        glyph_id: gid.0,
        size_tenths: (size_px * 10.0).round() as u32,
        weight_bucket,
        sub_x: sub_bucket,
    };

    if let Ok(cache) = glyph_cache().read()
        && let Some(mask) = cache.get(&key)
    {
        return Some(Arc::clone(mask));
    }

    let upem = face.units_per_em().max(1) as f32;
    let scale = size_px / upem;
    let mut path = Path::new();
    let mut adapter = GlyphOutlineAdapter {
        path: &mut path,
        scale,
        offset_x: sub_bucket as f32 * 0.25,
    };
    face.outline_glyph(gid, &mut adapter)?;
    let mask = Arc::new(rasterize_path_tight(&path, FillRule::NonZero)?);

    if let Ok(mut cache) = glyph_cache().write() {
        if cache.len() > 8192 {
            cache.clear();
        }
        cache.insert(key, Arc::clone(&mask));
    }
    Some(mask)
}

struct ShapedChar {
    ch: char,
    role_id: u32,
    gid: Option<GlyphId>,
    advance: f32,
    x_offset: f32,
    y_offset: f32,
    char_index: usize,
    use_cjk_face: bool,
    use_mono_face: bool,
}

/// Lay out UTF-8 / CJK+Latin mixed text centered vertically around local `(0, 0)` with
/// horizontal alignment relative to `x = 0`.
pub fn layout_text(text: &str, style: &TextStyle<'_>, rasterize_glyphs: bool) -> TextLayout {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    style.size.to_bits().hash(&mut hasher);
    style.weight.hash(&mut hasher);
    (style.align as u8).hash(&mut hasher);
    style.tracking.to_bits().hash(&mut hasher);
    style.line_height.to_bits().hash(&mut hasher);
    style.max_width.map(f32::to_bits).hash(&mut hasher);
    style.font_path.hash(&mut hasher);
    style.mono.hash(&mut hasher);
    style.tabular.hash(&mut hasher);
    rasterize_glyphs.hash(&mut hasher);
    let cache_key = hasher.finish();

    if let Ok(cache) = layout_cache().read()
        && let Some(hit) = cache.get(&cache_key)
    {
        return hit.clone();
    }

    let computed = layout_text_uncached(text, style, rasterize_glyphs);
    if let Ok(mut cache) = layout_cache().write() {
        if cache.len() > 1024 {
            cache.clear();
        }
        cache.insert(cache_key, computed.clone());
    }
    computed
}

fn layout_text_uncached(text: &str, style: &TextStyle<'_>, rasterize_glyphs: bool) -> TextLayout {
    let bank = font_bank();
    let size = style.size.max(4.0);
    let weight = style.weight.clamp(100, 900);

    let custom_loaded = style.font_path.and_then(|p| load_custom_font(bank, p));
    let sans_loaded = select_by_weight(&bank.sans_weights, weight);
    let mono_loaded = select_by_weight(&bank.mono_weights, weight).or(sans_loaded);
    let cjk_loaded = select_by_weight(&bank.cjk_weights, weight).or(sans_loaded);
    let primary_loaded = custom_loaded
        .as_ref()
        .or(if style.mono { mono_loaded } else { sans_loaded })
        .or(cjk_loaded);

    let primary_face = primary_loaded.and_then(|f| prepare_face(f, weight));
    let mono_face = mono_loaded.and_then(|f| prepare_face(f, weight));
    let cjk_face = cjk_loaded.and_then(|f| prepare_face(f, weight));

    let primary_role_base = primary_loaded.map_or(100, |f| 100 + f.face_index);
    let mono_role_base = mono_loaded.map_or(200, |f| 200 + f.face_index);
    let cjk_role_base = cjk_loaded.map_or(300, |f| 300 + f.face_index);

    let primary_scale = primary_face
        .as_ref()
        .map_or(size / 1000.0, |f| size / f.units_per_em().max(1) as f32);
    let mono_scale = mono_face
        .as_ref()
        .map_or(size / 1000.0, |f| size / f.units_per_em().max(1) as f32);
    // Optical 0.94em CJK sizing harmonizes Helvetica/SF Latin cap-height with PingFang ideographs.
    let cjk_size = size * 0.94;
    let cjk_scale = cjk_face
        .as_ref()
        .map_or(cjk_size / 1000.0, |f| cjk_size / f.units_per_em().max(1) as f32);

    let tab_adv = if style.tabular || style.mono {
        primary_face
            .as_ref()
            .map_or(size * 0.6, |f| compute_tabular_digit_advance(f, primary_scale))
    } else {
        0.0
    };

    let mut lines: Vec<Vec<ShapedChar>> = Vec::new();
    let mut char_counter = 0usize;

    for raw_para in text.split('\n') {
        let mut shaped_para: Vec<ShapedChar> = Vec::new();
        let chars: Vec<char> = raw_para.chars().collect();
        let mut prev_gid: Option<(u32, GlyphId)> = None;
        let mut prev_char: Option<char> = None;

        for ch in chars {
            let want_cjk = is_cjk_char(ch);
            let want_mono = style.mono && !want_cjk;
            let (face_opt, role_id, scale, use_cjk, use_mono) = if want_cjk {
                if let Some(ref cf) = cjk_face
                    && cf.glyph_index(ch).is_some()
                {
                    (Some(cf), cjk_role_base, cjk_scale, true, false)
                } else {
                    (primary_face.as_ref(), primary_role_base, primary_scale, false, false)
                }
            } else if want_mono {
                (mono_face.as_ref(), mono_role_base, mono_scale, false, true)
            } else if let Some(ref pf) = primary_face
                && pf.glyph_index(ch).is_some()
            {
                (Some(pf), primary_role_base, primary_scale, false, false)
            } else if let Some(ref cf) = cjk_face
                && cf.glyph_index(ch).is_some()
            {
                (Some(cf), cjk_role_base, cjk_scale, true, false)
            } else {
                (primary_face.as_ref(), primary_role_base, primary_scale, false, false)
            };

            let gid = face_opt.and_then(|f| f.glyph_index(ch));
            let mut adv = match (face_opt, gid) {
                (Some(f), Some(g)) => f
                    .glyph_hor_advance(g)
                    .map_or(size * 0.55, |a| a as f32 * scale),
                _ => {
                    if ch == ' ' {
                        size * 0.28
                    } else if want_cjk {
                        cjk_size
                    } else {
                        size * 0.55
                    }
                }
            };

            let mut x_offset = 0.0f32;
            if (style.tabular || style.mono) && ch.is_ascii_digit() && tab_adv > 0.0 {
                x_offset += (tab_adv - adv) * 0.5;
                adv = tab_adv;
            }

            if let (Some((p_role, p_gid)), Some(f), Some(g)) = (prev_gid, face_opt, gid)
                && p_role == role_id
                && let Some(kern) = f.tables().kern
            {
                for sub in kern.subtables {
                    if sub.horizontal
                        && !sub.variable
                        && let Some(k) = sub.glyphs_kerning(p_gid, g)
                    {
                        x_offset += k as f32 * scale;
                        adv += k as f32 * scale;
                        break;
                    }
                }
            }

            // Optical CJK-Latin hair spacing (0.14em).
            if let Some(pch) = prev_char {
                let boundary = (is_cjk_char(pch) && is_ascii_alnum(ch))
                    || (is_ascii_alnum(pch) && is_cjk_char(ch));
                if boundary {
                    let gap = size * 0.14;
                    if let Some(last) = shaped_para.last_mut() {
                        last.advance += gap;
                    }
                }
            }

            let y_offset = if use_cjk { size * 0.025 } else { 0.0 };

            shaped_para.push(ShapedChar {
                ch,
                role_id,
                gid,
                advance: adv + style.tracking,
                x_offset,
                y_offset,
                char_index: char_counter,
                use_cjk_face: use_cjk,
                use_mono_face: use_mono,
            });
            char_counter += 1;
            prev_gid = gid.map(|g| (role_id, g));
            prev_char = Some(ch);
        }

        if let Some(max_w) = style.max_width {
            wrap_shaped_line(shaped_para, max_w, &mut lines);
        } else {
            lines.push(shaped_para);
        }
    }

    if lines.is_empty() {
        return TextLayout {
            glyphs: Vec::new(),
            width: 0.0,
            height: 0.0,
            min_x: 0.0,
            min_y: 0.0,
            max_x: 0.0,
            max_y: 0.0,
            line_count: 0,
            total_chars: 0,
        };
    }

    let line_step = size * style.line_height.max(0.8);
    let line_count = lines.len();
    let total_height = size + (line_count.saturating_sub(1) as f32) * line_step;
    let cap_height = size * 0.72;
    let first_baseline_y = -total_height * 0.5 + cap_height + (size - cap_height) * 0.35;

    let mut glyphs = Vec::with_capacity(char_counter);
    let mut max_line_w = 0.0f32;
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for (li, line) in lines.into_iter().enumerate() {
        let line_w: f32 = line.iter().map(|c| c.advance).sum::<f32>().max(0.0);
        max_line_w = max_line_w.max(line_w);
        let start_x = match style.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => -line_w * 0.5,
            TextAlign::Right => -line_w,
        };
        let baseline_y = first_baseline_y + li as f32 * line_step;
        let mut cursor_x = start_x;

        min_x = min_x.min(start_x);
        max_x = max_x.max(start_x + line_w);
        min_y = min_y.min(baseline_y - size * 0.85);
        max_y = max_y.max(baseline_y + size * 0.25);

        for sc in line {
            let gx = cursor_x + sc.x_offset;
            let gy = baseline_y + sc.y_offset;
            let mask = if rasterize_glyphs && !sc.ch.is_whitespace() {
                if let Some(gid) = sc.gid {
                    let (face_opt, g_size) = if sc.use_cjk_face {
                        (cjk_face.as_ref(), cjk_size)
                    } else if sc.use_mono_face {
                        (mono_face.as_ref(), size)
                    } else {
                        (primary_face.as_ref(), size)
                    };
                    face_opt
                        .and_then(|f| {
                            rasterize_cached_glyph(f, sc.role_id, gid, g_size, weight, gx)
                        })
                        .or_else(|| {
                            cjk_face.as_ref().and_then(|cf| {
                                let cg = cf.glyph_index(sc.ch)?;
                                rasterize_cached_glyph(cf, cjk_role_base, cg, cjk_size, weight, gx)
                            })
                        })
                } else {
                    None
                }
            } else {
                None
            };
            glyphs.push(PositionedGlyph {
                ch: sc.ch,
                x: gx,
                baseline_y: gy,
                mask,
                char_index: sc.char_index,
            });
            cursor_x += sc.advance;
        }
    }

    if !min_x.is_finite() {
        min_x = 0.0;
        min_y = 0.0;
        max_x = 0.0;
        max_y = 0.0;
    }

    TextLayout {
        glyphs,
        width: max_line_w,
        height: total_height,
        min_x,
        min_y,
        max_x,
        max_y,
        line_count,
        total_chars: char_counter,
    }
}

fn wrap_shaped_line(
    shaped: Vec<ShapedChar>,
    max_width: f32,
    out_lines: &mut Vec<Vec<ShapedChar>>,
) {
    if shaped.is_empty() {
        out_lines.push(Vec::new());
        return;
    }
    let mut cur: Vec<ShapedChar> = Vec::new();
    let mut cur_w = 0.0f32;
    let mut last_break_idx: Option<usize> = None;

    for sc in shaped {
        let next_w = cur_w + sc.advance;
        if next_w > max_width && !cur.is_empty() {
            if let Some(brk) = last_break_idx {
                let mut rest = cur.split_off(brk);
                while cur.last().is_some_and(|c| c.ch.is_whitespace()) {
                    cur.pop();
                }
                while rest.first().is_some_and(|c| c.ch.is_whitespace()) {
                    rest.remove(0);
                }
                out_lines.push(cur);
                cur = rest;
                cur_w = cur.iter().map(|c| c.advance).sum();
                last_break_idx = None;
            } else if !is_kinsoku_no_start(sc.ch) {
                out_lines.push(std::mem::take(&mut cur));
                cur_w = 0.0;
            }
        }
        let is_break_after = sc.ch.is_whitespace() || is_cjk_char(sc.ch);
        cur_w += sc.advance;
        cur.push(sc);
        if is_break_after {
            last_break_idx = Some(cur.len());
        }
    }
    if !cur.is_empty() {
        out_lines.push(cur);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lays_out_mixed_cjk_latin_with_glyph_masks() {
        let style = TextStyle {
            size: 64.0,
            weight: 700,
            align: TextAlign::Center,
            tracking: -1.0,
            line_height: 1.25,
            max_width: None,
            font_path: None,
            mono: false,
            tabular: true,
        };
        let layout = layout_text("Kyne 2.0 极速渲染引擎", &style, true);
        let rasterized = layout.glyphs.iter().filter(|g| g.mask.is_some()).count();
        assert!(
            rasterized >= 7,
            "expected at least all 7 Latin glyphs rasterized, got {rasterized}"
        );
        if !font_bank().cjk_weights.is_empty() {
            assert!(layout.width > 300.0, "width={}", layout.width);
            assert_eq!(rasterized, 13, "expected all 13 non-space glyphs rasterized");
        } else {
            assert!(layout.width > 120.0, "width={}", layout.width);
        }
    }

    #[test]
    fn lays_out_latin_sans_and_mono_across_all_oses() {
        let sans_style = TextStyle {
            size: 48.0,
            weight: 700,
            align: TextAlign::Left,
            tracking: 0.0,
            line_height: 1.2,
            max_width: None,
            font_path: None,
            mono: false,
            tabular: false,
        };
        let sans = layout_text("Kyne 4.1 Motion", &sans_style, true);
        let sans_masks = sans.glyphs.iter().filter(|g| g.mask.is_some()).count();
        assert_eq!(sans_masks, 13, "expected 13 sans glyph masks");
        assert!(sans.width > 200.0, "sans width={}", sans.width);

        let mono_style = TextStyle {
            mono: true,
            tabular: true,
            weight: 400,
            ..sans_style
        };
        let mono = layout_text("FPS 220.6", &mono_style, true);
        let mono_masks = mono.glyphs.iter().filter(|g| g.mask.is_some()).count();
        assert_eq!(mono_masks, 8, "expected 8 mono glyph masks");
        assert!(mono.width > 140.0, "mono width={}", mono.width);
    }
}
