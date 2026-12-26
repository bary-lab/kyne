//! Zero-dependency pure-Rust Animated GIF89a encoder with Median-Cut 256-color quantization,
//! Floyd-Steinberg error-diffusion dithering, and variable-width LZW compression.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Encode a sequence of RGBA8 frames (`width * height * 4` each) into a looping animated GIF89a.
pub fn write_animated_gif(
    path: impl AsRef<Path>,
    width: u16,
    height: u16,
    fps: u32,
    frames_rgba8: &[Vec<u8>],
) -> Result<(), String> {
    if frames_rgba8.is_empty() || width == 0 || height == 0 {
        return Err("cannot write GIF with 0 frames or 0 dimensions".into());
    }
    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }

    // 1. Sample up to ~24k RGB pixels uniformly across all frames to build an optimal 256-color palette
    let palette = build_median_cut_palette(frames_rgba8);
    // Precompute fast 5-bit RGB -> palette index lookup cube (32x32x32 = 32 KB, O(1) per pixel!)
    let lut = build_rgb5_lut(&palette);

    let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut w = BufWriter::new(file);

    // Header: GIF89a
    w.write_all(b"GIF89a").map_err(|e| e.to_string())?;
    // Logical Screen Descriptor: global color table present (0x80), 8-bit color res (0x70), size=256 (0x07) -> 0xF7
    w.write_all(&width.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&height.to_le_bytes()).map_err(|e| e.to_string())?;
    w.write_all(&[0xF7, 0x00, 0x00]).map_err(|e| e.to_string())?;

    // Global Color Table (256 * 3 bytes)
    for rgb in &palette {
        w.write_all(rgb).map_err(|e| e.to_string())?;
    }

    // NETSCAPE2.0 Application Extension (infinite loop)
    w.write_all(&[
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 0x03,
        0x01, 0x00, 0x00, 0x00,
    ])
    .map_err(|e| e.to_string())?;

    // Delay in centiseconds (1/100 s)
    let delay_cs = ((100.0 / fps.max(1) as f32).round() as u16).max(2);
    let w_usize = width as usize;
    let h_usize = height as usize;

    for frame in frames_rgba8 {
        if frame.len() < w_usize * h_usize * 4 {
            return Err("GIF frame buffer smaller than dimensions".into());
        }
        // Graphic Control Extension
        w.write_all(&[
            0x21,
            0xF9,
            0x04,
            0x04, // disposal = do not dispose
            (delay_cs & 0xFF) as u8,
            (delay_cs >> 8) as u8,
            0x00,
            0x00,
        ])
        .map_err(|e| e.to_string())?;

        // Image Descriptor
        w.write_all(&[0x2C]).map_err(|e| e.to_string())?;
        w.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&width.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&height.to_le_bytes()).map_err(|e| e.to_string())?;
        w.write_all(&[0x00]).map_err(|e| e.to_string())?; // use global color table

        // Quantize with gentle Floyd-Steinberg error-diffusion dither
        let indices = quantize_dither(frame, w_usize, h_usize, &palette, &lut);
        // LZW Minimum Code Size = 8
        w.write_all(&[8u8]).map_err(|e| e.to_string())?;
        let lzw = lzw_encode_8bit(&indices);
        // Write GIF data sub-blocks (max 255 bytes each)
        for chunk in lzw.chunks(255) {
            w.write_all(&[chunk.len() as u8]).map_err(|e| e.to_string())?;
            w.write_all(chunk).map_err(|e| e.to_string())?;
        }
        w.write_all(&[0x00]).map_err(|e| e.to_string())?; // block terminator
    }

    w.write_all(&[0x3B]).map_err(|e| e.to_string())?; // GIF Trailer
    w.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn build_median_cut_palette(frames: &[Vec<u8>]) -> [[u8; 3]; 256] {
    let mut samples: Vec<[u8; 3]> = Vec::with_capacity(24_000);
    let max_frames = frames.len().min(12);
    for fi in 0..max_frames {
        let f = &frames[(fi * frames.len()) / max_frames];
        let total_px = f.len() / 4;
        let stride = (total_px / 2000).max(1);
        for p in (0..total_px).step_by(stride) {
            let o = p * 4;
            samples.push([f[o], f[o + 1], f[o + 2]]);
        }
    }
    if samples.is_empty() {
        samples.push([0, 0, 0]);
    }

    let mut boxes: Vec<Vec<[u8; 3]>> = vec![samples];
    while boxes.len() < 256 {
        // Pick box with largest channel range (and > 1 sample)
        let mut best_idx = None;
        let mut best_score = 0u32;
        let mut best_ch = 0usize;
        for (i, b) in boxes.iter().enumerate() {
            if b.len() < 2 {
                continue;
            }
            let (mut min_c, mut max_c) = ([255u8; 3], [0u8; 3]);
            for px in b {
                for ch in 0..3 {
                    min_c[ch] = min_c[ch].min(px[ch]);
                    max_c[ch] = max_c[ch].max(px[ch]);
                }
            }
            let mut ch_max = 0usize;
            let mut range = 0u32;
            for ch in 0..3 {
                let r = (max_c[ch] - min_c[ch]) as u32;
                if r > range {
                    range = r;
                    ch_max = ch;
                }
            }
            let score = range * ((b.len() as u32).isqrt().max(1));
            if score > best_score {
                best_score = score;
                best_idx = Some(i);
                best_ch = ch_max;
            }
        }
        let Some(idx) = best_idx else {
            break;
        };
        let mut bucket = boxes.swap_remove(idx);
        bucket.sort_unstable_by_key(|px| px[best_ch]);
        let mid = bucket.len() / 2;
        let right = bucket.split_off(mid);
        boxes.push(bucket);
        boxes.push(right);
    }

    let mut palette = [[0u8; 3]; 256];
    for (i, b) in boxes.iter().take(256).enumerate() {
        if b.is_empty() {
            continue;
        }
        let (mut sr, mut sg, mut sb) = (0u64, 0u64, 0u64);
        for px in b {
            sr += px[0] as u64;
            sg += px[1] as u64;
            sb += px[2] as u64;
        }
        let n = b.len() as u64;
        palette[i] = [(sr / n) as u8, (sg / n) as u8, (sb / n) as u8];
    }
    palette
}

fn build_rgb5_lut(palette: &[[u8; 3]; 256]) -> Vec<u8> {
    let mut lut = vec![0u8; 32 * 32 * 32];
    for r5 in 0..32u32 {
        let r = (r5 * 255 / 31) as i32;
        for g5 in 0..32u32 {
            let g = (g5 * 255 / 31) as i32;
            for b5 in 0..32u32 {
                let b = (b5 * 255 / 31) as i32;
                let mut best_i = 0u8;
                let mut best_d = i32::MAX;
                for (i, p) in palette.iter().enumerate() {
                    let dr = r - p[0] as i32;
                    let dg = g - p[1] as i32;
                    let db = b - p[2] as i32;
                    let d = dr * dr * 2 + dg * dg * 4 + db * db;
                    if d < best_d {
                        best_d = d;
                        best_i = i as u8;
                    }
                }
                lut[((r5 << 10) | (g5 << 5) | b5) as usize] = best_i;
            }
        }
    }
    lut
}

fn quantize_dither(
    rgba: &[u8],
    w: usize,
    h: usize,
    palette: &[[u8; 3]; 256],
    lut: &[u8],
) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    let mut err_cur = vec![[0i16; 3]; w + 2];
    let mut err_nxt = vec![[0i16; 3]; w + 2];

    for y in 0..h {
        err_nxt.fill([0; 3]);
        for x in 0..w {
            let o = (y * w + x) * 4;
            let r = (rgba[o] as i16 + err_cur[x + 1][0]).clamp(0, 255);
            let g = (rgba[o + 1] as i16 + err_cur[x + 1][1]).clamp(0, 255);
            let b = (rgba[o + 2] as i16 + err_cur[x + 1][2]).clamp(0, 255);
            let idx = lut[((r as usize >> 3) << 10) | ((g as usize >> 3) << 5) | (b as usize >> 3)];
            out[y * w + x] = idx;
            let p = palette[idx as usize];
            // Clamp propagated error gently to prevent dark-field dither worms
            let er = ((r - p[0] as i16) * 3 / 4).clamp(-24, 24);
            let eg = ((g - p[1] as i16) * 3 / 4).clamp(-24, 24);
            let eb = ((b - p[2] as i16) * 3 / 4).clamp(-24, 24);
            err_cur[x + 2][0] += (er * 7) >> 4;
            err_cur[x + 2][1] += (eg * 7) >> 4;
            err_cur[x + 2][2] += (eb * 7) >> 4;
            err_nxt[x][0] += (er * 3) >> 4;
            err_nxt[x][1] += (eg * 3) >> 4;
            err_nxt[x][2] += (eb * 3) >> 4;
            err_nxt[x + 1][0] += (er * 5) >> 4;
            err_nxt[x + 1][1] += (eg * 5) >> 4;
            err_nxt[x + 1][2] += (eb * 5) >> 4;
            err_nxt[x + 2][0] += er >> 4;
            err_nxt[x + 2][1] += eg >> 4;
            err_nxt[x + 2][2] += eb >> 4;
        }
        std::mem::swap(&mut err_cur, &mut err_nxt);
    }
    out
}

/// Variable-width 8-to-12-bit GIF LZW compressor using a fast flat hash dictionary.
fn lzw_encode_8bit(indices: &[u8]) -> Vec<u8> {
    const CLEAR: u16 = 256;
    const EOI: u16 = 257;
    const HASH_SIZE: usize = 8192;

    let mut out = Vec::with_capacity(indices.len() / 2 + 64);
    let mut bit_buf: u32 = 0;
    let mut bit_cnt: u32 = 0;

    let emit = |code: u16, bits: u32, buf: &mut u32, cnt: &mut u32, out: &mut Vec<u8>| {
        *buf |= (code as u32) << *cnt;
        *cnt += bits;
        while *cnt >= 8 {
            out.push((*buf & 0xFF) as u8);
            *buf >>= 8;
            *cnt -= 8;
        }
    };

    let mut keys = vec![u32::MAX; HASH_SIZE];
    let mut vals = vec![0u16; HASH_SIZE];
    let mut next_code = 258u16;
    let mut code_size = 9u32;

    emit(CLEAR, code_size, &mut bit_buf, &mut bit_cnt, &mut out);
    if indices.is_empty() {
        emit(EOI, code_size, &mut bit_buf, &mut bit_cnt, &mut out);
        if bit_cnt > 0 {
            out.push((bit_buf & 0xFF) as u8);
        }
        return out;
    }

    let mut prefix = indices[0] as u16;
    for &byte in &indices[1..] {
        let key = ((prefix as u32) << 8) | (byte as u32);
        let mut h = ((key.wrapping_mul(2_654_435_761)) >> 19) as usize & (HASH_SIZE - 1);
        let mut found = None;
        while keys[h] != u32::MAX {
            if keys[h] == key {
                found = Some(vals[h]);
                break;
            }
            h = (h + 1) & (HASH_SIZE - 1);
        }
        if let Some(code) = found {
            prefix = code;
        } else {
            emit(prefix, code_size, &mut bit_buf, &mut bit_cnt, &mut out);
            if next_code < 4096 {
                keys[h] = key;
                vals[h] = next_code;
                if next_code == (1u16 << code_size) && code_size < 12 {
                    code_size += 1;
                }
                next_code += 1;
            } else {
                emit(CLEAR, code_size, &mut bit_buf, &mut bit_cnt, &mut out);
                keys.fill(u32::MAX);
                next_code = 258;
                code_size = 9;
            }
            prefix = byte as u16;
        }
    }
    emit(prefix, code_size, &mut bit_buf, &mut bit_cnt, &mut out);
    emit(EOI, code_size, &mut bit_buf, &mut bit_cnt, &mut out);
    if bit_cnt > 0 {
        out.push((bit_buf & 0xFF) as u8);
    }
    out
}
