use kyne_core::{BlendMode, Fill, LinearRgba, Rgba8, linear_to_srgb_u8, srgb_u8_to_linear};
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

/// Linear-light premultiplied RGBA framebuffer (`[r, g, b, a]` per pixel, HDR-capable).
#[derive(Debug, Clone)]
pub struct FrameBuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<LinearRgba>,
}

impl FrameBuffer {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![LinearRgba::TRANSPARENT; (width as usize) * (height as usize)],
        }
    }

    pub fn clear(&mut self, color: LinearRgba) {
        self.pixels.fill(color);
    }

    /// Construct a premultiplied linear `FrameBuffer` from sRGB RGBA8 bytes using L1-cached LUTs.
    pub fn from_rgba8(width: u32, height: u32, rgba: &[u8]) -> Self {
        let mut pixels = Vec::with_capacity((width as usize) * (height as usize));
        for px in rgba.as_chunks::<4>().0 {
            let a = px[3] as f32 / 255.0;
            pixels.push(LinearRgba::new(
                srgb_u8_to_linear(px[0]) * a,
                srgb_u8_to_linear(px[1]) * a,
                srgb_u8_to_linear(px[2]) * a,
                a,
            ));
        }
        pixels.resize((width as usize) * (height as usize), LinearRgba::TRANSPARENT);
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn fill_background(&mut self, fill: &Fill) {
        let w = self.width as usize;
        let h = self.height as usize;
        let inv_w = 1.0 / (w.max(1) as f32);
        let inv_h = 1.0 / (h.max(1) as f32);
        match fill {
            Fill::Solid { color } => {
                self.clear(color.to_linear());
            }
            Fill::LinearGradient { angle_deg, stops } if stops.len() == 2 => {
                let rad = angle_deg.to_radians();
                let dx = rad.cos();
                let dy = rad.sin();
                let c0 = stops[0].color.to_linear_straight();
                let c1 = stops[1].color.to_linear_straight();
                let s0 = stops[0].offset;
                let inv_span = 1.0 / (stops[1].offset - s0).max(1e-6);
                for y in 0..h {
                    let v = (y as f32 + 0.5) * inv_h;
                    let base = (v - 0.5) * dy + 0.5;
                    let row = &mut self.pixels[y * w..(y + 1) * w];
                    for (x, px) in row.iter_mut().enumerate() {
                        let u = (x as f32 + 0.5) * inv_w;
                        let t = (((u - 0.5) * dx + base - s0) * inv_span).clamp(0.0, 1.0);
                        let inv = 1.0 - t;
                        let a = (c0[3] * inv + c1[3] * t).clamp(0.0, 1.0);
                        *px = LinearRgba::new(
                            (c0[0] * inv + c1[0] * t) * a,
                            (c0[1] * inv + c1[1] * t) * a,
                            (c0[2] * inv + c1[2] * t) * a,
                            a,
                        );
                    }
                }
            }
            Fill::RadialGradient { stops } if stops.len() == 2 => {
                let c0 = stops[0].color.to_linear_straight();
                let c1 = stops[1].color.to_linear_straight();
                let s0 = stops[0].offset;
                let inv_span = 1.0 / (stops[1].offset - s0).max(1e-6);
                for y in 0..h {
                    let dy = ((y as f32 + 0.5) * inv_h - 0.5) * 2.0;
                    let dy2 = dy * dy;
                    let row = &mut self.pixels[y * w..(y + 1) * w];
                    for (x, px) in row.iter_mut().enumerate() {
                        let dx = ((x as f32 + 0.5) * inv_w - 0.5) * 2.0;
                        let t = (((dx * dx + dy2).sqrt() - s0) * inv_span).clamp(0.0, 1.0);
                        let inv = 1.0 - t;
                        let a = (c0[3] * inv + c1[3] * t).clamp(0.0, 1.0);
                        *px = LinearRgba::new(
                            (c0[0] * inv + c1[0] * t) * a,
                            (c0[1] * inv + c1[1] * t) * a,
                            (c0[2] * inv + c1[2] * t) * a,
                            a,
                        );
                    }
                }
            }
            _ => {
                for y in 0..h {
                    let v = (y as f32 + 0.5) * inv_h;
                    let row = &mut self.pixels[y * w..(y + 1) * w];
                    for (x, px) in row.iter_mut().enumerate() {
                        let u = (x as f32 + 0.5) * inv_w;
                        *px = fill.sample_uv(u, v);
                    }
                }
            }
        }
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, src: LinearRgba, mode: BlendMode) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        let dst = self.pixels[idx];
        self.pixels[idx] = src.blend_over(dst, mode);
    }

    /// Convert linear premultiplied HDR pixels into straight 8-bit sRGB RGBA bytes.
    pub fn to_rgba8_bytes(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.pixels.len() * 4];
        for (px, chunk) in self.pixels.iter().zip(out.as_chunks_mut::<4>().0) {
            if px.a <= 1e-6 {
                continue;
            }
            let c = px.to_srgb_u8();
            chunk[0] = c.r;
            chunk[1] = c.g;
            chunk[2] = c.b;
            chunk[3] = c.a;
        }
        out
    }

    /// Convert opaque framebuffer to packed RGB24 bytes for fast encoding.
    pub fn to_rgb8_bytes(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.pixels.len() * 3];
        for (px, chunk) in self.pixels.iter().zip(out.as_chunks_mut::<3>().0) {
            chunk[0] = linear_to_srgb_u8(px.r);
            chunk[1] = linear_to_srgb_u8(px.g);
            chunk[2] = linear_to_srgb_u8(px.b);
        }
        out
    }

    pub fn from_rgba8_bytes(width: u32, height: u32, data: &[u8]) -> Self {
        let mut pixels = Vec::with_capacity((width as usize) * (height as usize));
        for chunk in data.as_chunks::<4>().0 {
            let a = chunk[3] as f32 * (1.0 / 255.0);
            let r = srgb_u8_to_linear(chunk[0]) * a;
            let g = srgb_u8_to_linear(chunk[1]) * a;
            let b = srgb_u8_to_linear(chunk[2]) * a;
            pixels.push(LinearRgba::new(r, g, b, a));
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Bilinear sample in normalized `[0, 1]` UV coordinates.
    pub fn sample_bilinear(&self, u: f32, v: f32) -> LinearRgba {
        if self.width == 0 || self.height == 0 {
            return LinearRgba::TRANSPARENT;
        }
        let fx = (u * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let fy = (v * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(self.width as usize - 1);
        let y1 = (y0 + 1).min(self.height as usize - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let w = self.width as usize;
        let c00 = self.pixels[y0 * w + x0];
        let c10 = self.pixels[y0 * w + x1];
        let c01 = self.pixels[y1 * w + x0];
        let c11 = self.pixels[y1 * w + x1];
        let top = c00.lerp(c10, tx);
        let bot = c01.lerp(c11, tx);
        top.lerp(bot, ty)
    }

    pub fn resize_bilinear(&self, new_w: u32, new_h: u32) -> Self {
        let mut out = Self::new(new_w, new_h);
        let inv_w = 1.0 / new_w.max(1) as f32;
        let inv_h = 1.0 / new_h.max(1) as f32;
        for y in 0..new_h as usize {
            let v = (y as f32 + 0.5) * inv_h;
            for x in 0..new_w as usize {
                let u = (x as f32 + 0.5) * inv_w;
                out.pixels[y * new_w as usize + x] = self.sample_bilinear(u, v);
            }
        }
        out
    }

    /// Save framebuffer to PNG with fast Deflate compression.
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
        let writer = BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut png_writer = encoder
            .write_header()
            .map_err(|e| format!("png header: {e}"))?;
        let rgba = self.to_rgba8_bytes();
        png_writer
            .write_image_data(&rgba)
            .map_err(|e| format!("png write: {e}"))?;
        Ok(())
    }

    /// Load a PNG image into a linear premultiplied `FrameBuffer`.
    pub fn load_png(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mut decoder = png::Decoder::new(BufReader::new(file));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|e| format!("png info: {e}"))?;
        let buf_size = reader
            .output_buffer_size()
            .ok_or_else(|| "png buffer size overflow".to_string())?;
        let mut buf = vec![0u8; buf_size];
        let info = reader
            .next_frame(&mut buf)
            .map_err(|e| format!("png decode: {e}"))?;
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
            _ => return Err("unsupported PNG color type".into()),
        }
        Ok(Self::from_rgba8_bytes(w, h, &rgba))
    }

    /// Encode this framebuffer to fast in-memory RGBA8 PNG bytes (ideal for HTTP streaming / studio).
    pub fn encode_png_bytes(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity((self.width as usize) * (self.height as usize));
        let mut enc = png::Encoder::new(&mut out, self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc
            .write_header()
            .map_err(|e| format!("png header: {e}"))?;
        let rgba = self.to_rgba8_bytes();
        writer
            .write_image_data(&rgba)
            .map_err(|e| format!("png write: {e}"))?;
        drop(writer);
        Ok(out)
    }

    /// Build a Contact Sheet grid from a slice of rendered frames for visual inspection.
    pub fn build_contact_sheet(
        frames: &[FrameBuffer],
        cols: u32,
        tile_w: u32,
        padding: u32,
        bg: Rgba8,
    ) -> FrameBuffer {
        if frames.is_empty() {
            return FrameBuffer::new(tile_w.max(64), tile_w.max(64));
        }
        let cols = cols.max(1);
        let rows = (frames.len() as u32).div_ceil(cols);
        let aspect = frames[0].height as f32 / frames[0].width.max(1) as f32;
        let tile_h = ((tile_w as f32 * aspect).round() as u32).max(16);
        let total_w = cols * tile_w + (cols + 1) * padding;
        let total_h = rows * tile_h + (rows + 1) * padding;
        let mut sheet = FrameBuffer::new(total_w, total_h);
        sheet.clear(bg.to_linear());
        let border_col = Rgba8::new(255, 255, 255, 40).to_linear();

        for (i, frame) in frames.iter().enumerate() {
            let c = (i as u32) % cols;
            let r = (i as u32) / cols;
            let ox = padding + c * (tile_w + padding);
            let oy = padding + r * (tile_h + padding);
            let thumb = frame.resize_bilinear(tile_w, tile_h);
            for y in 0..tile_h {
                let dst_y = (oy + y) as usize;
                let src_row = &thumb.pixels[(y * tile_w) as usize..((y + 1) * tile_w) as usize];
                let dst_row = &mut sheet.pixels
                    [dst_y * total_w as usize + ox as usize..dst_y * total_w as usize + (ox + tile_w) as usize];
                dst_row.copy_from_slice(src_row);
            }
            // Crisp 1px subtle border around each tile.
            for x in 0..tile_w {
                sheet.blend_pixel((ox + x) as i32, oy as i32, border_col, BlendMode::Normal);
                sheet.blend_pixel(
                    (ox + x) as i32,
                    (oy + tile_h - 1) as i32,
                    border_col,
                    BlendMode::Normal,
                );
            }
            for y in 0..tile_h {
                sheet.blend_pixel(ox as i32, (oy + y) as i32, border_col, BlendMode::Normal);
                sheet.blend_pixel(
                    (ox + tile_w - 1) as i32,
                    (oy + y) as i32,
                    border_col,
                    BlendMode::Normal,
                );
            }
        }
        sheet
    }
}

/// Fast separable Gaussian box-approximation blur (3-pass box blur ~= Gaussian within 1%).
pub fn blur_framebuffer(buf: &mut FrameBuffer, radius: f32) {
    if radius < 0.5 || buf.width == 0 || buf.height == 0 {
        return;
    }
    let w = buf.width as usize;
    let h = buf.height as usize;
    let r = (radius * 0.65).round().clamp(1.0, 120.0) as usize;
    let mut tmp = vec![LinearRgba::TRANSPARENT; buf.pixels.len()];

    for _pass in 0..3 {
        // Horizontal pass
        let inv = 1.0 / (2 * r + 1) as f32;
        for y in 0..h {
            let row_off = y * w;
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;
            let first = buf.pixels[row_off];
            sum_r += first.r * (r as f32 + 1.0);
            sum_g += first.g * (r as f32 + 1.0);
            sum_b += first.b * (r as f32 + 1.0);
            sum_a += first.a * (r as f32 + 1.0);
            for dx in 1..=r {
                let p = buf.pixels[row_off + dx.min(w - 1)];
                sum_r += p.r;
                sum_g += p.g;
                sum_b += p.b;
                sum_a += p.a;
            }
            for x in 0..w {
                tmp[row_off + x] = LinearRgba::new(sum_r * inv, sum_g * inv, sum_b * inv, sum_a * inv);
                let out_x = x.saturating_sub(r);
                let in_x = (x + r + 1).min(w - 1);
                let po = buf.pixels[row_off + out_x];
                let pi = buf.pixels[row_off + in_x];
                sum_r += pi.r - po.r;
                sum_g += pi.g - po.g;
                sum_b += pi.b - po.b;
                sum_a += pi.a - po.a;
            }
        }
        // Vertical pass
        for x in 0..w {
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;
            let first = tmp[x];
            sum_r += first.r * (r as f32 + 1.0);
            sum_g += first.g * (r as f32 + 1.0);
            sum_b += first.b * (r as f32 + 1.0);
            sum_a += first.a * (r as f32 + 1.0);
            for dy in 1..=r {
                let p = tmp[dy.min(h - 1) * w + x];
                sum_r += p.r;
                sum_g += p.g;
                sum_b += p.b;
                sum_a += p.a;
            }
            for y in 0..h {
                buf.pixels[y * w + x] =
                    LinearRgba::new(sum_r * inv, sum_g * inv, sum_b * inv, sum_a * inv);
                let out_y = y.saturating_sub(r);
                let in_y = (y + r + 1).min(h - 1);
                let po = tmp[out_y * w + x];
                let pi = tmp[in_y * w + x];
                sum_r += pi.r - po.r;
                sum_g += pi.g - po.g;
                sum_b += pi.b - po.b;
                sum_a += pi.a - po.a;
            }
        }
    }
}
