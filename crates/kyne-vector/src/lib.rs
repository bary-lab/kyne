//! Vector path rasterizer, typography, SVG, and chart geometry for `kyne`.
//! Expanded progressively in v0.3.0 (Typography & Analytical Rasterizer),
//! v0.4.0 (Full SVG), and v0.10.0 (Dynamic Data Charts).

pub fn version_tag() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
