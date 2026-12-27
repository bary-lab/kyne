//! Pure-Rust Adobe `.cube` 3D LUT parser, exact tetrahedral 3D LUT interpolation,
//! and 4 built-in cinema 3D LUT presets (`kodak`, `teal-orange`, `fuji`, `noir`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};

#[derive(Debug, Clone)]
pub struct Lut3D {
    pub size: u32,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    /// Adobe `.cube` layout: R fastest, then G, then B (`idx = (b * size + g) * size + r`).
    pub table: Vec<[f32; 3]>,
    /// Pre-packed 10-bit-per-channel RGB (`r10 | g10<<10 | b10<<20`) bytes for zero-copy GPU upload.
    pub packed_u32_bytes: Arc<Vec<u8>>,
    pub signature: u64,
}

impl Lut3D {
    pub fn from_table(
        size: u32,
        domain_min: [f32; 3],
        domain_max: [f32; 3],
        table: Vec<[f32; 3]>,
    ) -> Result<Self, String> {
        let n = size as usize;
        if !(2..=65).contains(&n) {
            return Err(format!("LUT_3D_SIZE must be in 2..=65, got {size}"));
        }
        let expected = n * n * n;
        if table.len() != expected {
            return Err(format!(
                "3D LUT expected {expected} entries for size {size}, got {}",
                table.len()
            ));
        }

        let mut packed = Vec::with_capacity(expected * 4);
        let mut sig = 0x9E37_79B9_7F4A_7C15u64 ^ (size as u64);
        for &[r, g, b] in &table {
            let r10 = (r.clamp(0.0, 1.0) * 1023.0 + 0.5) as u32;
            let g10 = (g.clamp(0.0, 1.0) * 1023.0 + 0.5) as u32;
            let b10 = (b.clamp(0.0, 1.0) * 1023.0 + 0.5) as u32;
            let word = r10 | (g10 << 10) | (b10 << 20);
            packed.extend_from_slice(&word.to_le_bytes());
            sig = sig.rotate_left(7) ^ (word as u64);
        }

        Ok(Self {
            size,
            domain_min,
            domain_max,
            table,
            packed_u32_bytes: Arc::new(packed),
            signature: sig,
        })
    }

    #[inline]
    fn fetch(&self, ri: usize, gi: usize, bi: usize) -> [f32; 3] {
        let n = self.size as usize;
        self.table[(bi * n + gi) * n + ri]
    }

    /// Exact 6-tetrahedron barycentric 3D LUT interpolation in `[0, 1]^3` sRGB space.
    #[inline]
    pub fn sample_tetrahedral(&self, r: f32, g: f32, b: f32) -> [f32; 3] {
        let nr = ((r - self.domain_min[0]) / (self.domain_max[0] - self.domain_min[0]).max(1e-5))
            .clamp(0.0, 1.0);
        let ng = ((g - self.domain_min[1]) / (self.domain_max[1] - self.domain_min[1]).max(1e-5))
            .clamp(0.0, 1.0);
        let nb = ((b - self.domain_min[2]) / (self.domain_max[2] - self.domain_min[2]).max(1e-5))
            .clamp(0.0, 1.0);

        let max_idx = (self.size - 1) as f32;
        let rx = nr * max_idx;
        let gx = ng * max_idx;
        let bx = nb * max_idx;

        let r0 = (rx.floor() as usize).min(self.size as usize - 1);
        let g0 = (gx.floor() as usize).min(self.size as usize - 1);
        let b0 = (bx.floor() as usize).min(self.size as usize - 1);
        let r1 = (r0 + 1).min(self.size as usize - 1);
        let g1 = (g0 + 1).min(self.size as usize - 1);
        let b1 = (b0 + 1).min(self.size as usize - 1);

        let fr = rx - r0 as f32;
        let fg = gx - g0 as f32;
        let fb = bx - b0 as f32;

        let c000 = self.fetch(r0, g0, b0);
        let c111 = self.fetch(r1, g1, b1);

        let (c_a, c_b, wa, wb, wc) = if fr >= fg {
            if fg >= fb {
                // fr >= fg >= fb
                (self.fetch(r1, g0, b0), self.fetch(r1, g1, b0), fr - fg, fg - fb, fb)
            } else if fr >= fb {
                // fr >= fb > fg
                (self.fetch(r1, g0, b0), self.fetch(r1, g0, b1), fr - fb, fb - fg, fg)
            } else {
                // fb > fr >= fg
                (self.fetch(r0, g0, b1), self.fetch(r1, g0, b1), fb - fr, fr - fg, fg)
            }
        } else if fb > fg {
            // fb > fg > fr
            (self.fetch(r0, g0, b1), self.fetch(r0, g1, b1), fb - fg, fg - fr, fr)
        } else if fb > fr {
            // fg >= fb > fr
            (self.fetch(r0, g1, b0), self.fetch(r0, g1, b1), fg - fb, fb - fr, fr)
        } else {
            // fg > fr >= fb
            (self.fetch(r0, g1, b0), self.fetch(r1, g1, b0), fg - fr, fr - fb, fb)
        };

        let w0 = 1.0 - wa - wb - wc;
        [
            (c000[0] * w0 + c_a[0] * wa + c_b[0] * wb + c111[0] * wc).clamp(0.0, 1.0),
            (c000[1] * w0 + c_a[1] * wa + c_b[1] * wb + c111[1] * wc).clamp(0.0, 1.0),
            (c000[2] * w0 + c_a[2] * wa + c_b[2] * wb + c111[2] * wc).clamp(0.0, 1.0),
        ]
    }
}

/// Parse an Adobe `.cube` 3D LUT file (`LUT_3D_SIZE`, optional `DOMAIN_MIN`/`DOMAIN_MAX`).
pub fn parse_cube_lut(input: &str) -> Result<Lut3D, String> {
    let mut size: Option<u32> = None;
    let mut domain_min = [0.0f32; 3];
    let mut domain_max = [1.0f32; 3];
    let mut table = Vec::new();

    for (line_no, raw_line) in input.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(head) = parts.next() else {
            continue;
        };
        match head {
            "TITLE" => {}
            "LUT_3D_SIZE" => {
                let s = parts
                    .next()
                    .and_then(|v| v.parse::<u32>().ok())
                    .ok_or_else(|| format!("line {}: invalid LUT_3D_SIZE", line_no + 1))?;
                size = Some(s);
                table.reserve((s as usize).saturating_pow(3).min(300_000));
            }
            "DOMAIN_MIN" => {
                let nums: Vec<f32> = parts.filter_map(|v| v.parse::<f32>().ok()).collect();
                if nums.len() == 3 {
                    domain_min = [nums[0], nums[1], nums[2]];
                }
            }
            "DOMAIN_MAX" => {
                let nums: Vec<f32> = parts.filter_map(|v| v.parse::<f32>().ok()).collect();
                if nums.len() == 3 {
                    domain_max = [nums[0], nums[1], nums[2]];
                }
            }
            "LUT_1D_SIZE" => {
                return Err("only 3D .cube LUTs (LUT_3D_SIZE) are supported".into());
            }
            _ => {
                let r: f32 = head
                    .parse()
                    .map_err(|_| format!("line {}: invalid LUT token `{head}`", line_no + 1))?;
                let g: f32 = parts
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("line {}: missing G channel", line_no + 1))?;
                let b: f32 = parts
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("line {}: missing B channel", line_no + 1))?;
                if !r.is_finite() || !g.is_finite() || !b.is_finite() {
                    return Err(format!("line {}: non-finite LUT value", line_no + 1));
                }
                table.push([r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]);
            }
        }
    }

    let sz = size.ok_or("missing LUT_3D_SIZE header in .cube file")?;
    Lut3D::from_table(sz, domain_min, domain_max, table)
}

#[inline]
fn filmic_s_curve(x: f32, strength: f32) -> f32 {
    let smooth = x * x * (3.0 - 2.0 * x);
    (x + (smooth - x) * strength).clamp(0.0, 1.0)
}

fn build_procedural_preset(name: &str) -> Option<Lut3D> {
    const N: u32 = 17;
    let inv = 1.0 / (N - 1) as f32;
    let mut table = Vec::with_capacity((N * N * N) as usize);

    for bi in 0..N {
        let b0 = bi as f32 * inv;
        for gi in 0..N {
            let g0 = gi as f32 * inv;
            for ri in 0..N {
                let r0 = ri as f32 * inv;
                let luma = 0.2126 * r0 + 0.7152 * g0 + 0.0722 * b0;
                let shadow_w = (1.0 - luma * 1.45).clamp(0.0, 1.0).powi(2);
                let hi_w = ((luma - 0.35) * 1.54).clamp(0.0, 1.0).powi(2);
                let mid_w = (1.0 - (luma - 0.5).abs() * 2.0).clamp(0.0, 1.0);

                let rgb = match name {
                    // Kodak 2383 Print: golden-amber highlights, subtle cool teal-navy shadows, rich S-curve
                    "kodak" => {
                        let r = filmic_s_curve(r0, 0.30) + hi_w * 0.065 + mid_w * 0.020 - shadow_w * 0.035;
                        let g = filmic_s_curve(g0, 0.28) + hi_w * 0.025 + shadow_w * 0.010;
                        let b = filmic_s_curve(b0, 0.30) + shadow_w * 0.055 - hi_w * 0.060;
                        [r, g, b]
                    }
                    // Hollywood Blockbuster Teal & Orange: strong complementary shadow/highlight split
                    "teal-orange" | "teal_orange" => {
                        let warm_mask = (r0 - b0).clamp(-1.0, 1.0);
                        let r = filmic_s_curve(r0, 0.38)
                            + hi_w * 0.085
                            + warm_mask.max(0.0) * 0.075
                            - shadow_w * 0.070;
                        let g = filmic_s_curve(g0, 0.32) + shadow_w * 0.035 + hi_w * 0.015;
                        let b = filmic_s_curve(b0, 0.36)
                            + shadow_w * 0.095
                            + (-warm_mask).max(0.0) * 0.045
                            - hi_w * 0.095;
                        [r, g, b]
                    }
                    // Fuji Eterna/Velvia: crisp emerald-cyan shadows, vibrant greens & clean cool highlights
                    "fuji" => {
                        let r = filmic_s_curve(r0, 0.24) - shadow_w * 0.045 + hi_w * 0.010;
                        let g = filmic_s_curve(g0, 0.26) + mid_w * 0.045 + shadow_w * 0.035;
                        let b = filmic_s_curve(b0, 0.24) + shadow_w * 0.045 + hi_w * 0.030;
                        [r, g, b]
                    }
                    // Cinema Noir: crisp silver-gelatin monochrome with deep velvety blacks & cool silver top
                    "noir" => {
                        let mono = filmic_s_curve(0.299 * r0 + 0.587 * g0 + 0.114 * b0, 0.52);
                        let lift = (mono * 1.04 - 0.02).clamp(0.0, 1.0);
                        [lift * 0.985, lift, (lift * 1.025).min(1.0)]
                    }
                    _ => return None,
                };
                table.push([
                    rgb[0].clamp(0.0, 1.0),
                    rgb[1].clamp(0.0, 1.0),
                    rgb[2].clamp(0.0, 1.0),
                ]);
            }
        }
    }

    Lut3D::from_table(N, [0.0; 3], [1.0; 3], table).ok()
}

/// Resolve and cache either a built-in cinema preset (`kodak`, `teal-orange`, `fuji`, `noir`)
/// or an external Adobe `.cube` 3D LUT file.
pub fn load_cached_lut(spec: &str) -> Option<Arc<Lut3D>> {
    static LUT_CACHE: OnceLock<RwLock<HashMap<String, Arc<Lut3D>>>> = OnceLock::new();
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let cache = LUT_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(guard) = cache.read()
        && let Some(hit) = guard.get(trimmed)
    {
        return Some(Arc::clone(hit));
    }

    let lower = trimmed.to_ascii_lowercase();
    let loaded = if let Some(preset) = build_procedural_preset(&lower) {
        Some(preset)
    } else if Path::new(trimmed).exists() {
        std::fs::read_to_string(trimmed)
            .ok()
            .and_then(|txt| parse_cube_lut(&txt).ok())
    } else {
        None
    }?;

    let arc = Arc::new(loaded);
    if let Ok(mut guard) = cache.write() {
        if guard.len() > 32 {
            guard.clear();
        }
        guard.insert(trimmed.to_string(), Arc::clone(&arc));
    }
    Some(arc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_adobe_cube_and_interpolates_tetrahedrally() {
        // 2x2x2 identity-swapped cube (R <-> B) to verify exact axis ordering & tetrahedral interp!
        let cube = r#"
            # Test RGB -> BGR 3D LUT
            TITLE "Channel Swap"
            LUT_3D_SIZE 2
            DOMAIN_MIN 0.0 0.0 0.0
            DOMAIN_MAX 1.0 1.0 1.0
            0.0 0.0 0.0
            0.0 0.0 1.0
            0.0 1.0 0.0
            0.0 1.0 1.0
            1.0 0.0 0.0
            1.0 0.0 1.0
            1.0 1.0 0.0
            1.0 1.0 1.0
        "#;
        let lut = parse_cube_lut(cube).expect("valid .cube parses");
        let out = lut.sample_tetrahedral(0.8, 0.3, 0.1);
        assert!((out[0] - 0.1).abs() < 1e-4, "expected swapped R=0.1, got {}", out[0]);
        assert!((out[1] - 0.3).abs() < 1e-4, "expected G=0.3, got {}", out[1]);
        assert!((out[2] - 0.8).abs() < 1e-4, "expected swapped B=0.8, got {}", out[2]);
    }

    #[test]
    fn built_in_cinema_lut_presets_transform_color_character() {
        let kodak = load_cached_lut("kodak").expect("kodak preset");
        let teal = load_cached_lut("teal-orange").expect("teal-orange preset");
        let fuji = load_cached_lut("fuji").expect("fuji preset");
        let noir = load_cached_lut("noir").expect("noir preset");

        // Kodak warms highlights (R > B on neutral 0.8 gray)
        let k_hi = kodak.sample_tetrahedral(0.8, 0.8, 0.8);
        assert!(k_hi[0] > k_hi[2] + 0.05, "kodak highlight should be warm: {k_hi:?}");

        // Teal-Orange cools shadows (B > R on dark 0.15 gray) & warms highlights (R > B on 0.85)
        let t_sh = teal.sample_tetrahedral(0.15, 0.15, 0.15);
        let t_hi = teal.sample_tetrahedral(0.85, 0.85, 0.85);
        assert!(t_sh[2] > t_sh[0] + 0.03, "teal-orange shadow should be cool: {t_sh:?}");
        assert!(t_hi[0] > t_hi[2] + 0.05, "teal-orange highlight should be warm: {t_hi:?}");

        // Fuji boosts emerald-cyan midtones
        let f_mid = fuji.sample_tetrahedral(0.45, 0.50, 0.45);
        assert!(f_mid[1] > f_mid[0] + 0.04, "fuji midtone should favor emerald: {f_mid:?}");

        // Noir desaturates saturated red into near-monochrome silver
        let n_red = noir.sample_tetrahedral(0.95, 0.15, 0.15);
        assert!((n_red[0] - n_red[2]).abs() < 0.04, "noir should be monochrome: {n_red:?}");
    }
}
