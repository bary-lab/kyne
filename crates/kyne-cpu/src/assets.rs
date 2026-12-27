use crate::framebuffer::FrameBuffer;
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

static IMAGE_CACHE: OnceLock<RwLock<HashMap<String, Arc<FrameBuffer>>>> = OnceLock::new();
static RAW_RGBA8_CACHE: OnceLock<RwLock<HashMap<String, Arc<RawImageRgba8>>>> = OnceLock::new();
static SEQ_LIST_CACHE: OnceLock<RwLock<HashMap<String, Arc<Vec<PathBuf>>>>> = OnceLock::new();

#[derive(Debug)]
pub struct RawImageRgba8 {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn img_cache() -> &'static RwLock<HashMap<String, Arc<FrameBuffer>>> {
    IMAGE_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn raw_cache() -> &'static RwLock<HashMap<String, Arc<RawImageRgba8>>> {
    RAW_RGBA8_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn seq_cache() -> &'static RwLock<HashMap<String, Arc<Vec<PathBuf>>>> {
    SEQ_LIST_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn decode_png_reader_rgba8<R: std::io::BufRead + std::io::Seek>(r: R) -> Option<RawImageRgba8> {
    let mut decoder = png::Decoder::new(r);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let w = info.width;
    let h = info.height;
    let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(bytes),
        png::ColorType::Rgb => {
            for c in bytes.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for c in bytes.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[c[0], c[0], c[0], c[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in bytes {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        _ => return None,
    }
    Some(RawImageRgba8 {
        width: w,
        height: h,
        rgba,
    })
}

/// Decode in-memory PNG bytes into sRGB RGBA8.
pub fn decode_png_bytes_rgba8(bytes: &[u8]) -> Option<RawImageRgba8> {
    decode_png_reader_rgba8(std::io::Cursor::new(bytes))
}

/// Fast direct PNG -> sRGB RGBA8 cached loader for zero-overhead GPU image/sequence upload.
pub fn load_cached_image_rgba8(path: &str) -> Option<Arc<RawImageRgba8>> {
    if path.is_empty() {
        return None;
    }
    if let Ok(cache) = raw_cache().read()
        && let Some(img) = cache.get(path)
    {
        return Some(Arc::clone(img));
    }
    let file = File::open(path).ok()?;
    let arc = Arc::new(decode_png_reader_rgba8(BufReader::new(file))?);
    if let Ok(mut cache) = raw_cache().write() {
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(path.to_string(), Arc::clone(&arc));
    }
    Some(arc)
}

/// Load and cache a PNG image into linear-light premultiplied `FrameBuffer`.
pub fn load_cached_image(path: &str) -> Option<Arc<FrameBuffer>> {
    if path.is_empty() {
        return None;
    }
    if let Ok(cache) = img_cache().read()
        && let Some(fb) = cache.get(path)
    {
        return Some(Arc::clone(fb));
    }
    let fb = Arc::new(FrameBuffer::load_png(path).ok()?);
    if let Ok(mut cache) = img_cache().write() {
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(path.to_string(), Arc::clone(&fb));
    }
    Some(fb)
}

/// Discover sorted PNG frame files in a directory (compatible with `bary` rendered sequences).
pub fn list_sequence_frames(dir: &str, pattern: Option<&str>) -> Arc<Vec<PathBuf>> {
    let key = format!("{dir}|{}", pattern.unwrap_or(""));
    if let Ok(cache) = seq_cache().read()
        && let Some(list) = cache.get(&key)
    {
        return Arc::clone(list);
    }

    let mut files: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(Path::new(dir)) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
            {
                if let Some(pat) = pattern {
                    let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if !fname.contains(pat) {
                        continue;
                    }
                }
                files.push(p);
            }
        }
    }
    // Natural numeric sort (`frame_2.png` before `frame_10.png`, `frame_0001.png` etc.)
    files.sort_by(|a, b| {
        let sa = a.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let sb = b.file_name().and_then(|n| n.to_str()).unwrap_or("");
        natural_cmp(sa, sb)
    });

    let arc = Arc::new(files);
    if let Ok(mut cache) = seq_cache().write() {
        cache.insert(key, Arc::clone(&arc));
    }
    arc
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();
    loop {
        match (ia.peek(), ib.peek()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na: u64 = 0;
                while let Some(&c) = ia.peek()
                    && c.is_ascii_digit()
                {
                    na = na.saturating_mul(10).saturating_add((c as u8 - b'0') as u64);
                    ia.next();
                }
                let mut nb: u64 = 0;
                while let Some(&c) = ib.peek()
                    && c.is_ascii_digit()
                {
                    nb = nb.saturating_mul(10).saturating_add((c as u8 - b'0') as u64);
                    ib.next();
                }
                match na.cmp(&nb) {
                    std::cmp::Ordering::Equal => {}
                    ord => return ord,
                }
            }
            (Some(_), Some(_)) => {
                let ca = ia.next().unwrap();
                let cb = ib.next().unwrap();
                match ca.cmp(&cb) {
                    std::cmp::Ordering::Equal => {}
                    ord => return ord,
                }
            }
        }
    }
}
