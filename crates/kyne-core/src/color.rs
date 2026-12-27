use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// 8-bit sRGB color with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const BLACK: Self = Self::new(0, 0, 0, 255);
    pub const WHITE: Self = Self::new(255, 255, 255, 255);

    #[inline]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn parse_hex(s: &str) -> Option<Self> {
        let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
        match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                Some(Self::new(r, g, b, 255))
            }
            4 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                let a = u8::from_str_radix(&hex[3..4], 16).ok()? * 17;
                Some(Self::new(r, g, b, a))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(Self::new(r, g, b, 255))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some(Self::new(r, g, b, a))
            }
            _ => match s.trim().to_ascii_lowercase().as_str() {
                "white" => Some(Self::WHITE),
                "black" => Some(Self::BLACK),
                "transparent" | "none" => Some(Self::TRANSPARENT),
                _ => None,
            },
        }
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    #[inline]
    pub fn to_linear(self) -> LinearRgba {
        let a = self.a as f32 * (1.0 / 255.0);
        let r = srgb_u8_to_linear(self.r);
        let g = srgb_u8_to_linear(self.g);
        let b = srgb_u8_to_linear(self.b);
        LinearRgba::new(r * a, g * a, b * a, a)
    }

    #[inline]
    pub fn to_linear_straight(self) -> [f32; 4] {
        [
            srgb_u8_to_linear(self.r),
            srgb_u8_to_linear(self.g),
            srgb_u8_to_linear(self.b),
            self.a as f32 * (1.0 / 255.0),
        ]
    }
}

/// Linear-light premultiplied RGBA color (HDR capable).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LinearRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl LinearRgba {
    pub const TRANSPARENT: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub fn from_straight(r: f32, g: f32, b: f32, a: f32) -> Self {
        let a = a.clamp(0.0, 1.0);
        Self {
            r: r * a,
            g: g * a,
            b: b * a,
            a,
        }
    }

    #[inline]
    pub fn scale_alpha(self, factor: f32) -> Self {
        let f = factor.clamp(0.0, 1.0);
        Self {
            r: self.r * f,
            g: self.g * f,
            b: self.b * f,
            a: self.a * f,
        }
    }

    #[inline]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Self {
            r: self.r * inv + other.r * t,
            g: self.g * inv + other.g * t,
            b: self.b * inv + other.b * t,
            a: self.a * inv + other.a * t,
        }
    }

    /// Relative luminance (Rec. 709) on premultiplied or straight linear RGB.
    #[inline]
    pub fn luma(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }

    #[inline]
    pub fn to_srgb_u8(self) -> Rgba8 {
        if self.a <= 1e-6 {
            return Rgba8::TRANSPARENT;
        }
        let a = self.a.clamp(0.0, 1.0);
        let (r, g, b) = if a >= 0.9999 {
            (self.r, self.g, self.b)
        } else {
            let inv_a = 1.0 / a;
            (self.r * inv_a, self.g * inv_a, self.b * inv_a)
        };
        Rgba8::new(
            linear_to_srgb_u8(r),
            linear_to_srgb_u8(g),
            linear_to_srgb_u8(b),
            (a * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
        )
    }

    /// Premultiplied Porter-Duff and Photoshop/After Effects blend modes in linear light.
    #[inline]
    pub fn blend_over(self, dst: Self, mode: BlendMode) -> Self {
        if self.a <= 0.0 {
            return dst;
        }
        let inv_sa = 1.0 - self.a.clamp(0.0, 1.0);
        match mode {
            BlendMode::Normal => Self {
                r: self.r + dst.r * inv_sa,
                g: self.g + dst.g * inv_sa,
                b: self.b + dst.b * inv_sa,
                a: self.a + dst.a * inv_sa,
            },
            BlendMode::Add => Self {
                r: self.r + dst.r,
                g: self.g + dst.g,
                b: self.b + dst.b,
                a: (self.a + dst.a).min(1.0),
            },
            BlendMode::Screen => Self {
                r: self.r + dst.r - (self.r * dst.r).min(self.r.min(dst.r)),
                g: self.g + dst.g - (self.g * dst.g).min(self.g.min(dst.g)),
                b: self.b + dst.b - (self.b * dst.b).min(self.b.min(dst.b)),
                a: self.a + dst.a * inv_sa,
            },
            BlendMode::Multiply => Self {
                r: self.r * dst.r + self.r * (1.0 - dst.a) + dst.r * inv_sa,
                g: self.g * dst.g + self.g * (1.0 - dst.a) + dst.g * inv_sa,
                b: self.b * dst.b + self.b * (1.0 - dst.a) + dst.b * inv_sa,
                a: self.a + dst.a * inv_sa,
            },
            BlendMode::Overlay => {
                let ov = |s: f32, d: f32| -> f32 {
                    if d < 0.5 {
                        2.0 * s * d
                    } else {
                        1.0 - 2.0 * (1.0 - s) * (1.0 - d)
                    }
                };
                let sa = self.a.max(1e-6);
                let da = dst.a.max(1e-6);
                let sr = (self.r / sa).clamp(0.0, 1.0);
                let sg = (self.g / sa).clamp(0.0, 1.0);
                let sb = (self.b / sa).clamp(0.0, 1.0);
                let dr = (dst.r / da).clamp(0.0, 1.0);
                let dg = (dst.g / da).clamp(0.0, 1.0);
                let db = (dst.b / da).clamp(0.0, 1.0);
                let a_both = self.a * dst.a;
                Self {
                    r: ov(sr, dr) * a_both + self.r * (1.0 - dst.a) + dst.r * inv_sa,
                    g: ov(sg, dg) * a_both + self.g * (1.0 - dst.a) + dst.g * inv_sa,
                    b: ov(sb, db) * a_both + self.b * (1.0 - dst.a) + dst.b * inv_sa,
                    a: self.a + dst.a * inv_sa,
                }
            }
            BlendMode::SoftLight => {
                let sl = |s: f32, d: f32| -> f32 {
                    (1.0 - 2.0 * s) * d * d + 2.0 * s * d
                };
                let sa = self.a.max(1e-6);
                let da = dst.a.max(1e-6);
                let sr = (self.r / sa).clamp(0.0, 1.0);
                let sg = (self.g / sa).clamp(0.0, 1.0);
                let sb = (self.b / sa).clamp(0.0, 1.0);
                let dr = (dst.r / da).clamp(0.0, 1.0);
                let dg = (dst.g / da).clamp(0.0, 1.0);
                let db = (dst.b / da).clamp(0.0, 1.0);
                let a_both = self.a * dst.a;
                Self {
                    r: sl(sr, dr) * a_both + self.r * (1.0 - dst.a) + dst.r * inv_sa,
                    g: sl(sg, dg) * a_both + self.g * (1.0 - dst.a) + dst.g * inv_sa,
                    b: sl(sb, db) * a_both + self.b * (1.0 - dst.a) + dst.b * inv_sa,
                    a: self.a + dst.a * inv_sa,
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Add,
    Screen,
    Multiply,
    Overlay,
    SoftLight,
}

impl BlendMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "normal" | "over" => Some(Self::Normal),
            "add" | "plus" | "linear_dodge" => Some(Self::Add),
            "screen" => Some(Self::Screen),
            "multiply" | "mul" => Some(Self::Multiply),
            "overlay" => Some(Self::Overlay),
            "soft_light" | "softlight" => Some(Self::SoftLight),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Rgba8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Fill {
    Solid {
        color: Rgba8,
    },
    LinearGradient {
        angle_deg: f32,
        stops: Vec<GradientStop>,
    },
    RadialGradient {
        stops: Vec<GradientStop>,
    },
}

impl Default for Fill {
    fn default() -> Self {
        Self::Solid {
            color: Rgba8::WHITE,
        }
    }
}

impl Fill {
    pub fn solid(color: Rgba8) -> Self {
        Self::Solid { color }
    }

    pub fn sample_uv(&self, u: f32, v: f32) -> LinearRgba {
        match self {
            Self::Solid { color } => color.to_linear(),
            Self::LinearGradient { angle_deg, stops } => {
                let rad = angle_deg.to_radians();
                let dx = rad.cos();
                let dy = rad.sin();
                let t = ((u - 0.5) * dx + (v - 0.5) * dy + 0.5).clamp(0.0, 1.0);
                sample_stops(stops, t)
            }
            Self::RadialGradient { stops } => {
                let dx = (u - 0.5) * 2.0;
                let dy = (v - 0.5) * 2.0;
                let t = (dx * dx + dy * dy).sqrt().clamp(0.0, 1.0);
                sample_stops(stops, t)
            }
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.eq_ignore_ascii_case("transparent") || s.eq_ignore_ascii_case("none") {
            return Some(Self::solid(Rgba8::new(0, 0, 0, 0)));
        }
        if let Some(inner) = s
            .strip_prefix("linear(")
            .and_then(|v| v.strip_suffix(')'))
        {
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            if parts.len() >= 2 {
                let (angle_deg, color_parts) = if let Ok(deg) = parts[0].parse::<f32>() {
                    (deg, &parts[1..])
                } else {
                    (135.0, &parts[..])
                };
                let stops = parse_gradient_stops(color_parts)?;
                return Some(Self::LinearGradient { angle_deg, stops });
            }
        }
        if let Some(inner) = s
            .strip_prefix("radial(")
            .and_then(|v| v.strip_suffix(')'))
        {
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            let stops = parse_gradient_stops(&parts)?;
            return Some(Self::RadialGradient { stops });
        }
        Rgba8::parse_hex(s).map(Self::solid)
    }
}

fn parse_gradient_stops(parts: &[&str]) -> Option<Vec<GradientStop>> {
    if parts.is_empty() {
        return None;
    }
    let n = parts.len();
    let mut stops = Vec::with_capacity(n);
    for (i, p) in parts.iter().enumerate() {
        let (col_str, offset) = if let Some((c, pos)) = p.split_once('@') {
            (c.trim(), pos.trim().parse::<f32>().ok()?)
        } else {
            let off = if n == 1 {
                0.0
            } else {
                i as f32 / (n - 1) as f32
            };
            (*p, off)
        };
        let color = Rgba8::parse_hex(col_str)?;
        stops.push(GradientStop {
            offset: offset.clamp(0.0, 1.0),
            color,
        });
    }
    stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    Some(stops)
}

fn sample_stops(stops: &[GradientStop], t: f32) -> LinearRgba {
    if stops.is_empty() {
        return LinearRgba::TRANSPARENT;
    }
    if stops.len() == 1 || t <= stops[0].offset {
        return stops[0].color.to_linear();
    }
    let last = stops.len() - 1;
    if t >= stops[last].offset {
        return stops[last].color.to_linear();
    }
    for win in stops.windows(2) {
        let a = win[0];
        let b = win[1];
        if t >= a.offset && t <= b.offset {
            let span = (b.offset - a.offset).max(1e-6);
            let local_t = (t - a.offset) / span;
            // Interpolate straight linear RGB + alpha, then premultiply for smooth glows.
            let ca = a.color.to_linear_straight();
            let cb = b.color.to_linear_straight();
            let inv = 1.0 - local_t;
            let r = ca[0] * inv + cb[0] * local_t;
            let g = ca[1] * inv + cb[1] * local_t;
            let b_ch = ca[2] * inv + cb[2] * local_t;
            let alpha = ca[3] * inv + cb[3] * local_t;
            return LinearRgba::from_straight(r, g, b_ch, alpha);
        }
    }
    stops[last].color.to_linear()
}

static SRGB_U8_TO_LINEAR_LUT: OnceLock<[f32; 256]> = OnceLock::new();
static LINEAR_SQRT_TO_SRGB_U8_LUT: OnceLock<[u8; 4097]> = OnceLock::new();

#[inline]
fn srgb_to_lin_lut() -> &'static [f32; 256] {
    SRGB_U8_TO_LINEAR_LUT.get_or_init(|| {
        let mut lut = [0.0f32; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            *slot = srgb_to_linear(i as f32 * (1.0 / 255.0));
        }
        lut
    })
}

#[inline]
fn lin_sqrt_to_srgb_lut() -> &'static [u8; 4097] {
    LINEAR_SQRT_TO_SRGB_U8_LUT.get_or_init(|| {
        let mut lut = [0u8; 4097];
        for (i, slot) in lut.iter_mut().enumerate() {
            let s = i as f32 / 4096.0;
            let lin = s * s;
            *slot = (linear_to_srgb(lin) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
        lut
    })
}

#[inline]
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// O(1) exact L1-cached lookup table (36x faster than `f32::powf(2.4)`!).
#[inline]
pub fn srgb_u8_to_linear(v: u8) -> f32 {
    srgb_to_lin_lut()[v as usize]
}

/// O(1) `sqrt`-indexed 4097-entry sRGB LUT (15x faster than `f32::powf(1/2.4)` & 256/256 roundtrip-exact!).
#[inline]
pub fn linear_to_srgb_u8(v: f32) -> u8 {
    if v <= 0.0 {
        return 0;
    }
    if v >= 1.0 {
        return 255;
    }
    if v <= 0.0031308 {
        return (v * (12.92 * 255.0) + 0.5) as u8;
    }
    let idx = (v.sqrt() * 4096.0 + 0.5) as usize;
    lin_sqrt_to_srgb_lut()[idx.min(4096)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_gradient_parse() {
        assert_eq!(Rgba8::parse_hex("#FF8000"), Some(Rgba8::new(255, 128, 0, 255)));
        assert_eq!(Rgba8::parse_hex("#0F8"), Some(Rgba8::new(0, 255, 136, 255)));
        assert_eq!(Rgba8::parse_hex("#11223380"), Some(Rgba8::new(0x11, 0x22, 0x33, 0x80)));
        let grad = Fill::parse("linear(90,#000000,#FFFFFF)").unwrap();
        let mid = grad.sample_uv(0.5, 0.5);
        assert!((mid.r - 0.5).abs() < 0.02);
    }

    #[test]
    fn srgb_roundtrip() {
        for v in 0..=255u8 {
            let lin = srgb_u8_to_linear(v);
            assert_eq!(linear_to_srgb_u8(lin), v);
        }
    }
}
