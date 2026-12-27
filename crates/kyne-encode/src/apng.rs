//! Pure-Rust zero-FFmpeg 24-bit RGB + 8-bit Alpha Animated PNG (APNG) encoder.
//! Emits standards-compliant `acTL`, `fcTL`, `IDAT`, and `fdAT` chunks with full straight alpha
//! across macOS, Linux, and Windows without any external tools or 256-color quantization.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

/// Encode a sequence of RGBA8 frames (`width * height * 4` bytes each) into an infinite-loop APNG.
pub fn write_animated_apng(
    path: impl AsRef<Path>,
    width: u32,
    height: u32,
    fps: u32,
    frames_rgba8: &[Vec<u8>],
) -> Result<(), String> {
    if frames_rgba8.is_empty() || width == 0 || height == 0 {
        return Err("cannot write APNG with 0 frames or 0 dimensions".into());
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| format!("APNG dimensions overflow: {width}x{height}"))?;

    for (i, frame) in frames_rgba8.iter().enumerate() {
        if frame.len() != expected_len {
            return Err(format!(
                "APNG frame {i} has {} bytes, expected {} ({width}x{height} RGBA8)",
                frame.len(),
                expected_len
            ));
        }
    }

    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }

    let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let writer_buf = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer_buf, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .set_animated(frames_rgba8.len() as u32, 0)
        .map_err(|e| format!("apng set_animated: {e}"))?;
    let delay_den = fps.clamp(1, 120) as u16;
    encoder
        .set_frame_delay(1, delay_den)
        .map_err(|e| format!("apng set_frame_delay: {e}"))?;
    encoder
        .set_dispose_op(png::DisposeOp::Background)
        .map_err(|e| format!("apng set_dispose_op: {e}"))?;
    encoder
        .set_blend_op(png::BlendOp::Source)
        .map_err(|e| format!("apng set_blend_op: {e}"))?;

    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("apng write_header: {e}"))?;
    for (i, frame) in frames_rgba8.iter().enumerate() {
        writer
            .write_image_data(frame)
            .map_err(|e| format!("apng write frame {i}: {e}"))?;
    }
    writer
        .finish()
        .map_err(|e| format!("apng finish: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_transparent_24bit_alpha_apng() {
        let w = 64u32;
        let h = 40u32;
        let out = std::env::temp_dir().join("kyne_test_v43_alpha.apng");
        let mut frames = Vec::new();
        for fi in 0..4u32 {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            // Moving opaque block with full 24-bit RGB gradient over transparent background (alpha=0)
            let x0 = (8 + fi * 10) as usize;
            for y in 10..30usize {
                for x in x0..(x0 + 16) {
                    let o = (y * w as usize + x) * 4;
                    rgba[o] = (fi * 60 + 40) as u8;
                    rgba[o + 1] = 189;
                    rgba[o + 2] = 248;
                    rgba[o + 3] = 255;
                }
            }
            frames.push(rgba);
        }

        write_animated_apng(&out, w, h, 24, &frames).expect("write APNG");
        let bytes = std::fs::read(&out).expect("read APNG");
        assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n", "missing PNG signature");
        assert!(bytes.windows(4).any(|c| c == b"acTL"), "missing acTL chunk");
        assert!(bytes.windows(4).any(|c| c == b"fcTL"), "missing fcTL chunk");
        assert!(bytes.windows(4).any(|c| c == b"IDAT"), "missing IDAT chunk");
        assert!(bytes.windows(4).any(|c| c == b"fdAT"), "missing fdAT chunk");

        // Round-trip decode all 4 frames with `png::Decoder` and verify exact RGB + Alpha preservation!
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes.as_slice()));
        let mut reader = decoder.read_info().expect("read APNG header");
        let actl = reader
            .info()
            .animation_control()
            .expect("animation_control present");
        assert_eq!(actl.num_frames, 4);
        assert_eq!(actl.num_plays, 0);

        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        for (fi, expected) in frames.iter().enumerate() {
            let info = reader.next_frame(&mut buf).expect("decode APNG frame");
            let got = &buf[..info.buffer_size()];
            assert_eq!(got, expected.as_slice(), "APNG frame {fi} mismatch");
        }
        let _ = std::fs::remove_file(&out);
    }
}
