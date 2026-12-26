use crate::raster::{FillRule, Path};
use kyne_core::{Affine2D, Fill, Rgba8, Stroke};

#[derive(Debug, Clone)]
pub struct SvgShape {
    pub path: Path,
    pub fill: Option<Fill>,
    pub stroke: Option<Stroke>,
    pub fill_rule: FillRule,
    pub opacity: f32,
}

#[derive(Debug, Clone)]
pub struct SvgDocument {
    pub view_x: f32,
    pub view_y: f32,
    pub view_w: f32,
    pub view_h: f32,
    pub shapes: Vec<SvgShape>,
}

/// Parse either raw SVG path data (`M...`) or a full `<svg>...</svg>` document (or file path).
pub fn parse_svg_source(
    source: &str,
    is_path_only: bool,
    override_fill: Option<&Fill>,
    override_stroke: Option<Stroke>,
) -> SvgDocument {
    let trimmed = source.trim();
    let owned_file;
    let content = if !is_path_only
        && !trimmed.starts_with('<')
        && std::path::Path::new(trimmed).exists()
    {
        owned_file = std::fs::read_to_string(trimmed).unwrap_or_default();
        owned_file.trim()
    } else {
        trimmed
    };

    if is_path_only || !content.starts_with('<') {
        let path = parse_svg_path_data(content);
        let (vx, vy, vw, vh) = if let Some((x0, y0, x1, y1)) = path.bounds() {
            let bw = (x1 - x0).max(1.0);
            let bh = (y1 - y0).max(1.0);
            // If path clearly uses standard 24x24 icon coordinate space, preserve 0..24 viewBox.
            if x0 >= -1.0 && y0 >= -1.0 && x1 <= 25.0 && y1 <= 25.0 {
                (0.0, 0.0, 24.0, 24.0)
            } else {
                (x0, y0, bw, bh)
            }
        } else {
            (0.0, 0.0, 24.0, 24.0)
        };
        let fill = override_fill
            .cloned()
            .or_else(|| if override_stroke.is_none() { Some(Fill::solid(Rgba8::WHITE)) } else { None });
        return SvgDocument {
            view_x: vx,
            view_y: vy,
            view_w: vw,
            view_h: vh,
            shapes: vec![SvgShape {
                path,
                fill,
                stroke: override_stroke,
                fill_rule: FillRule::NonZero,
                opacity: 1.0,
            }],
        };
    }

    parse_svg_xml(content, override_fill, override_stroke)
}

#[derive(Debug, Clone)]
struct GroupState {
    transform: Affine2D,
    fill: Option<Fill>,
    stroke: Option<Stroke>,
    opacity: f32,
}

fn parse_svg_xml(
    xml: &str,
    override_fill: Option<&Fill>,
    override_stroke: Option<Stroke>,
) -> SvgDocument {
    let mut doc = SvgDocument {
        view_x: 0.0,
        view_y: 0.0,
        view_w: 100.0,
        view_h: 100.0,
        shapes: Vec::new(),
    };
    let mut stack = vec![GroupState {
        transform: Affine2D::IDENTITY,
        fill: override_fill.cloned(),
        stroke: override_stroke,
        opacity: 1.0,
    }];

    let bytes = xml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(lt_rel) = xml[i..].find('<') else {
            break;
        };
        i += lt_rel;
        let Some(gt_rel) = xml[i..].find('>') else {
            break;
        };
        let tag_body = xml[i + 1..i + gt_rel].trim();
        i += gt_rel + 1;

        if tag_body.is_empty() || tag_body.starts_with('!') || tag_body.starts_with('?') {
            continue;
        }
        if let Some(close_name) = tag_body.strip_prefix('/') {
            if close_name.trim() == "g" && stack.len() > 1 {
                stack.pop();
            }
            continue;
        }

        let self_closing = tag_body.ends_with('/');
        let clean = tag_body.trim_end_matches('/').trim();
        let (tag_name, attr_str) = match clean.find(char::is_whitespace) {
            Some(pos) => (&clean[..pos], &clean[pos..]),
            None => (clean, ""),
        };
        let attrs = parse_xml_attrs(attr_str);

        if tag_name == "svg" {
            if let Some(vb) = attrs.iter().find(|(k, _)| *k == "viewBox").map(|(_, v)| v) {
                let nums: Vec<f32> = vb
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .filter_map(|s| s.parse::<f32>().ok())
                    .collect();
                if nums.len() == 4 {
                    doc.view_x = nums[0];
                    doc.view_y = nums[1];
                    doc.view_w = nums[2].max(1.0);
                    doc.view_h = nums[3].max(1.0);
                }
            } else {
                if let Some(w) = attr_f32(&attrs, "width") {
                    doc.view_w = w.max(1.0);
                }
                if let Some(h) = attr_f32(&attrs, "height") {
                    doc.view_h = h.max(1.0);
                }
            }
            continue;
        }

        let cur = stack.last().unwrap().clone();
        let local_xform = attrs
            .iter()
            .find(|(k, _)| *k == "transform")
            .map(|(_, v)| parse_svg_transform(v))
            .unwrap_or(Affine2D::IDENTITY);
        let world_xform = cur.transform.concat(local_xform);

        let local_fill = resolve_svg_fill(&attrs, &cur.fill, override_fill);
        let local_stroke = resolve_svg_stroke(&attrs, cur.stroke, override_stroke);
        let local_opacity = cur.opacity * attr_f32(&attrs, "opacity").unwrap_or(1.0);

        if tag_name == "g" {
            if !self_closing {
                stack.push(GroupState {
                    transform: world_xform,
                    fill: local_fill,
                    stroke: local_stroke,
                    opacity: local_opacity,
                });
            }
            continue;
        }

        let path_opt = match tag_name {
            "path" => attrs
                .iter()
                .find(|(k, _)| *k == "d")
                .map(|(_, d)| parse_svg_path_data(d)),
            "rect" => {
                let x = attr_f32(&attrs, "x").unwrap_or(0.0);
                let y = attr_f32(&attrs, "y").unwrap_or(0.0);
                let w = attr_f32(&attrs, "width").unwrap_or(0.0);
                let h = attr_f32(&attrs, "height").unwrap_or(0.0);
                let rx = attr_f32(&attrs, "rx")
                    .or_else(|| attr_f32(&attrs, "ry"))
                    .unwrap_or(0.0)
                    .clamp(0.0, (w * 0.5).min(h * 0.5));
                Some(rounded_rect_path(x, y, w, h, rx))
            }
            "circle" => {
                let cx = attr_f32(&attrs, "cx").unwrap_or(0.0);
                let cy = attr_f32(&attrs, "cy").unwrap_or(0.0);
                let r = attr_f32(&attrs, "r").unwrap_or(0.0);
                Some(ellipse_path(cx, cy, r, r))
            }
            "ellipse" => {
                let cx = attr_f32(&attrs, "cx").unwrap_or(0.0);
                let cy = attr_f32(&attrs, "cy").unwrap_or(0.0);
                let rx = attr_f32(&attrs, "rx").unwrap_or(0.0);
                let ry = attr_f32(&attrs, "ry").unwrap_or(0.0);
                Some(ellipse_path(cx, cy, rx, ry))
            }
            "line" => {
                let x1 = attr_f32(&attrs, "x1").unwrap_or(0.0);
                let y1 = attr_f32(&attrs, "y1").unwrap_or(0.0);
                let x2 = attr_f32(&attrs, "x2").unwrap_or(0.0);
                let y2 = attr_f32(&attrs, "y2").unwrap_or(0.0);
                let mut p = Path::new();
                p.move_to(x1, y1);
                p.line_to(x2, y2);
                Some(p)
            }
            "polygon" | "polyline" => attrs
                .iter()
                .find(|(k, _)| *k == "points")
                .map(|(_, pts)| parse_points_path(pts, tag_name == "polygon")),
            _ => None,
        };

        if let Some(raw_path) = path_opt {
            let fill_rule = if attrs
                .iter()
                .any(|(k, v)| *k == "fill-rule" && v.eq_ignore_ascii_case("evenodd"))
            {
                FillRule::EvenOdd
            } else {
                FillRule::NonZero
            };
            let fill = if tag_name == "line" || tag_name == "polyline" {
                None
            } else {
                local_fill
            };
            doc.shapes.push(SvgShape {
                path: raw_path.transformed(world_xform),
                fill,
                stroke: local_stroke,
                fill_rule,
                opacity: local_opacity,
            });
        }
    }

    doc
}

fn parse_xml_attrs(s: &str) -> Vec<(&str, String)> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key = &s[k_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote == b'"' || quote == b'\'' {
            i += 1;
            let v_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let val = s[v_start..i].to_string();
            if i < bytes.len() {
                i += 1;
            }
            if !key.is_empty() {
                out.push((key, val));
            }
        }
    }
    out
}

fn attr_f32(attrs: &[(&str, String)], key: &str) -> Option<f32> {
    let v = attrs.iter().find(|(k, _)| *k == key)?.1.trim();
    v.trim_end_matches("px").parse::<f32>().ok()
}

fn resolve_svg_fill(
    attrs: &[(&str, String)],
    inherited: &Option<Fill>,
    override_fill: Option<&Fill>,
) -> Option<Fill> {
    if let Some((_, val)) = attrs.iter().find(|(k, _)| *k == "fill") {
        let v = val.trim();
        if v.eq_ignore_ascii_case("none") {
            return None;
        }
        if v.eq_ignore_ascii_case("currentColor") {
            return override_fill.cloned().or_else(|| Some(Fill::solid(Rgba8::WHITE)));
        }
        if let Some(c) = Rgba8::parse_hex(v) {
            return Some(Fill::solid(c));
        }
    }
    inherited.clone()
}

fn resolve_svg_stroke(
    attrs: &[(&str, String)],
    inherited: Option<Stroke>,
    override_stroke: Option<Stroke>,
) -> Option<Stroke> {
    let sw = attr_f32(attrs, "stroke-width");
    if let Some((_, val)) = attrs.iter().find(|(k, _)| *k == "stroke") {
        let v = val.trim();
        if v.eq_ignore_ascii_case("none") {
            return None;
        }
        if v.eq_ignore_ascii_case("currentColor") {
            let base = override_stroke.unwrap_or(Stroke {
                color: Rgba8::WHITE,
                width: 2.0,
            });
            return Some(Stroke {
                color: base.color,
                width: sw.unwrap_or(base.width),
            });
        }
        if let Some(c) = Rgba8::parse_hex(v) {
            return Some(Stroke {
                color: c,
                width: sw.unwrap_or(inherited.map_or(2.0, |s| s.width)),
            });
        }
    }
    inherited.map(|mut s| {
        if let Some(w) = sw {
            s.width = w;
        }
        s
    })
}

fn parse_svg_transform(raw: &str) -> Affine2D {
    let mut mat = Affine2D::IDENTITY;
    let mut rest = raw;
    while let Some(open) = rest.find('(') {
        let name = rest[..open].split_whitespace().last().unwrap_or("");
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let args: Vec<f32> = after[..close]
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        let next = match name {
            "translate" => Affine2D::translate(
                args.first().copied().unwrap_or(0.0),
                args.get(1).copied().unwrap_or(0.0),
            ),
            "scale" => {
                let sx = args.first().copied().unwrap_or(1.0);
                let sy = args.get(1).copied().unwrap_or(sx);
                Affine2D::scale(sx, sy)
            }
            "rotate" => {
                let deg = args.first().copied().unwrap_or(0.0);
                if args.len() >= 3 {
                    Affine2D::translate(args[1], args[2])
                        .concat(Affine2D::rotate_deg(deg))
                        .concat(Affine2D::translate(-args[1], -args[2]))
                } else {
                    Affine2D::rotate_deg(deg)
                }
            }
            "matrix" if args.len() == 6 => Affine2D {
                a: args[0],
                b: args[1],
                c: args[2],
                d: args[3],
                tx: args[4],
                ty: args[5],
            },
            _ => Affine2D::IDENTITY,
        };
        mat = mat.concat(next);
        rest = &after[close + 1..];
    }
    mat
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut p = Path::new();
    if w <= 0.0 || h <= 0.0 {
        return p;
    }
    let r = r.clamp(0.0, (w * 0.5).min(h * 0.5));
    if r <= 1e-4 {
        p.move_to(x, y);
        p.line_to(x + w, y);
        p.line_to(x + w, y + h);
        p.line_to(x, y + h);
        p.close();
        return p;
    }
    let k = r * 0.552_284_8;
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p
}

pub fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
    let mut p = Path::new();
    if rx <= 0.0 || ry <= 0.0 {
        return p;
    }
    let kx = rx * 0.552_284_8;
    let ky = ry * 0.552_284_8;
    p.move_to(cx + rx, cy);
    p.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    p.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    p.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    p.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    p.close();
    p
}

fn parse_points_path(pts: &str, close: bool) -> Path {
    let nums: Vec<f32> = pts
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter_map(|s| s.parse::<f32>().ok())
        .collect();
    let mut p = Path::new();
    for (idx, pair) in nums.as_chunks::<2>().0.iter().enumerate() {
        if idx == 0 {
            p.move_to(pair[0], pair[1]);
        } else {
            p.line_to(pair[0], pair[1]);
        }
    }
    if close && nums.len() >= 4 {
        p.close();
    }
    p
}

/// Complete SVG path `d="..."` parser supporting M/L/H/V/C/S/Q/T/A/Z (absolute & relative).
pub fn parse_svg_path_data(d: &str) -> Path {
    let mut path = Path::new();
    let bytes = d.as_bytes();
    let mut i = 0;
    let mut cmd = b' ';
    let mut cur = (0.0f32, 0.0f32);
    let mut start = (0.0f32, 0.0f32);
    let mut last_ctrl: Option<(f32, f32)> = None;
    let mut last_cmd = b' ';

    while i < bytes.len() {
        skip_sep(bytes, &mut i);
        if i >= bytes.len() {
            break;
        }
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i];
            i += 1;
        } else if cmd == b' ' {
            break;
        }

        match cmd {
            b'M' | b'm' => {
                let rel = cmd == b'm';
                if let (Some(x), Some(y)) = (next_num(d, &mut i), next_num(d, &mut i)) {
                    cur = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    start = cur;
                    path.move_to(cur.0, cur.1);
                    cmd = if rel { b'l' } else { b'L' };
                    last_ctrl = None;
                    last_cmd = b'M';
                } else {
                    break;
                }
            }
            b'L' | b'l' => {
                let rel = cmd == b'l';
                if let (Some(x), Some(y)) = (next_num(d, &mut i), next_num(d, &mut i)) {
                    cur = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    path.line_to(cur.0, cur.1);
                    last_ctrl = None;
                    last_cmd = b'L';
                } else {
                    break;
                }
            }
            b'H' | b'h' => {
                let rel = cmd == b'h';
                if let Some(x) = next_num(d, &mut i) {
                    cur.0 = if rel { cur.0 + x } else { x };
                    path.line_to(cur.0, cur.1);
                    last_ctrl = None;
                    last_cmd = b'H';
                } else {
                    break;
                }
            }
            b'V' | b'v' => {
                let rel = cmd == b'v';
                if let Some(y) = next_num(d, &mut i) {
                    cur.1 = if rel { cur.1 + y } else { y };
                    path.line_to(cur.0, cur.1);
                    last_ctrl = None;
                    last_cmd = b'V';
                } else {
                    break;
                }
            }
            b'C' | b'c' => {
                let rel = cmd == b'c';
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                ) else {
                    break;
                };
                let (c1, c2, end) = if rel {
                    ((cur.0 + x1, cur.1 + y1), (cur.0 + x2, cur.1 + y2), (cur.0 + x, cur.1 + y))
                } else {
                    ((x1, y1), (x2, y2), (x, y))
                };
                path.cubic_to(c1.0, c1.1, c2.0, c2.1, end.0, end.1);
                last_ctrl = Some(c2);
                cur = end;
                last_cmd = b'C';
            }
            b'S' | b's' => {
                let rel = cmd == b's';
                let (Some(x2), Some(y2), Some(x), Some(y)) = (
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                ) else {
                    break;
                };
                let c1 = if matches!(last_cmd, b'C' | b'S')
                    && let Some(prev) = last_ctrl
                {
                    (2.0 * cur.0 - prev.0, 2.0 * cur.1 - prev.1)
                } else {
                    cur
                };
                let (c2, end) = if rel {
                    ((cur.0 + x2, cur.1 + y2), (cur.0 + x, cur.1 + y))
                } else {
                    ((x2, y2), (x, y))
                };
                path.cubic_to(c1.0, c1.1, c2.0, c2.1, end.0, end.1);
                last_ctrl = Some(c2);
                cur = end;
                last_cmd = b'S';
            }
            b'Q' | b'q' => {
                let rel = cmd == b'q';
                let (Some(x1), Some(y1), Some(x), Some(y)) = (
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                ) else {
                    break;
                };
                let (c1, end) = if rel {
                    ((cur.0 + x1, cur.1 + y1), (cur.0 + x, cur.1 + y))
                } else {
                    ((x1, y1), (x, y))
                };
                path.quad_to(c1.0, c1.1, end.0, end.1);
                last_ctrl = Some(c1);
                cur = end;
                last_cmd = b'Q';
            }
            b'T' | b't' => {
                let rel = cmd == b't';
                let (Some(x), Some(y)) = (next_num(d, &mut i), next_num(d, &mut i)) else {
                    break;
                };
                let c1 = if matches!(last_cmd, b'Q' | b'T')
                    && let Some(prev) = last_ctrl
                {
                    (2.0 * cur.0 - prev.0, 2.0 * cur.1 - prev.1)
                } else {
                    cur
                };
                let end = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                path.quad_to(c1.0, c1.1, end.0, end.1);
                last_ctrl = Some(c1);
                cur = end;
                last_cmd = b'T';
            }
            b'A' | b'a' => {
                let rel = cmd == b'a';
                let (
                    Some(rx),
                    Some(ry),
                    Some(rot_deg),
                    Some(large_arc),
                    Some(sweep),
                    Some(x),
                    Some(y),
                ) = (
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                    next_flag(bytes, &mut i),
                    next_flag(bytes, &mut i),
                    next_num(d, &mut i),
                    next_num(d, &mut i),
                )
                else {
                    break;
                };
                let end = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                arc_to_cubics(&mut path, cur, end, rx, ry, rot_deg, large_arc, sweep);
                cur = end;
                last_ctrl = None;
                last_cmd = b'A';
            }
            b'Z' | b'z' => {
                path.close();
                cur = start;
                last_ctrl = None;
                last_cmd = b'Z';
                cmd = b' ';
            }
            _ => break,
        }
    }
    path
}

fn skip_sep(bytes: &[u8], i: &mut usize) {
    while *i < bytes.len() && (bytes[*i].is_ascii_whitespace() || bytes[*i] == b',') {
        *i += 1;
    }
}

fn next_flag(bytes: &[u8], i: &mut usize) -> Option<bool> {
    skip_sep(bytes, i);
    if *i >= bytes.len() {
        return None;
    }
    match bytes[*i] {
        b'0' => {
            *i += 1;
            Some(false)
        }
        b'1' => {
            *i += 1;
            Some(true)
        }
        _ => None,
    }
}

fn next_num(s: &str, i: &mut usize) -> Option<f32> {
    let bytes = s.as_bytes();
    skip_sep(bytes, i);
    if *i >= bytes.len() {
        return None;
    }
    let start = *i;
    if matches!(bytes[*i], b'+' | b'-') {
        *i += 1;
    }
    let mut has_digit = false;
    while *i < bytes.len() && bytes[*i].is_ascii_digit() {
        has_digit = true;
        *i += 1;
    }
    if *i < bytes.len() && bytes[*i] == b'.' {
        *i += 1;
        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
            has_digit = true;
            *i += 1;
        }
    }
    if !has_digit {
        *i = start;
        return None;
    }
    if *i < bytes.len() && matches!(bytes[*i], b'e' | b'E') {
        let exp_pos = *i;
        *i += 1;
        if *i < bytes.len() && matches!(bytes[*i], b'+' | b'-') {
            *i += 1;
        }
        let mut exp_digits = false;
        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
            exp_digits = true;
            *i += 1;
        }
        if !exp_digits {
            *i = exp_pos;
        }
    }
    s[start..*i].parse::<f32>().ok()
}

/// Exact W3C SVG F.6.5–F.6.6 elliptical arc to cubic Bézier conversion.
#[allow(clippy::too_many_arguments)]
fn arc_to_cubics(
    path: &mut Path,
    p0: (f32, f32),
    p1: (f32, f32),
    rx_in: f32,
    ry_in: f32,
    x_rot_deg: f32,
    large_arc: bool,
    sweep: bool,
) {
    if (p0.0 - p1.0).hypot(p0.1 - p1.1) < 1e-5 {
        return;
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-5 || ry < 1e-5 {
        path.line_to(p1.0, p1.1);
        return;
    }
    let phi = x_rot_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx2 = (p0.0 - p1.0) * 0.5;
    let dy2 = (p0.1 - p1.1) * 0.5;
    let x1p = cos_p * dx2 + sin_p * dy2;
    let y1p = -sin_p * dx2 + cos_p * dy2;

    let lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lam > 1.0 {
        let s = lam.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;
    let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
    let den = (rx2 * y1p2 + ry2 * x1p2).max(1e-9);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);

    let cx = cos_p * cxp - sin_p * cyp + (p0.0 + p1.0) * 0.5;
    let cy = sin_p * cxp + cos_p * cyp + (p0.1 + p1.1) * 0.5;

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;

    let theta1 = vec_angle(1.0, 0.0, ux, uy);
    let mut dtheta = vec_angle(ux, uy, vx, vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }

    let segs = (dtheta.abs() / (std::f32::consts::FRAC_PI_2)).ceil().max(1.0) as usize;
    let delta = dtheta / segs as f32;
    let alpha = (delta * 0.25).tan() * (4.0 / 3.0);

    for s in 0..segs {
        let t1 = theta1 + s as f32 * delta;
        let t2 = t1 + delta;
        let (s1, c1) = t1.sin_cos();
        let (s2, c2) = t2.sin_cos();
        let e1 = (c1, s1);
        let e2 = (c2, s2);
        let q1 = (e1.0 - alpha * e1.1, e1.1 + alpha * e1.0);
        let q2 = (e2.0 + alpha * e2.1, e2.1 - alpha * e2.0);

        let map = |pt: (f32, f32)| -> (f32, f32) {
            let ex = pt.0 * rx;
            let ey = pt.1 * ry;
            (cos_p * ex - sin_p * ey + cx, sin_p * ex + cos_p * ey + cy)
        };
        let cp1 = map(q1);
        let cp2 = map(q2);
        let ep = map(e2);
        path.cubic_to(cp1.0, cp1.1, cp2.0, cp2.1, ep.0, ep.1);
    }
}

fn vec_angle(ux: f32, uy: f32, vx: f32, vy: f32) -> f32 {
    let dot = ux * vx + uy * vy;
    let det = ux * vy - uy * vx;
    det.atan2(dot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::rasterize_path;

    #[test]
    fn parses_svg_path_with_arcs_and_curves() {
        let doc = parse_svg_source(
            r##"<svg viewBox="0 0 24 24"><path d="M12 2L22 20H2Z" fill="#60A5FA"/><circle cx="12" cy="14" r="3" fill="#FFFFFF"/></svg>"##,
            false,
            None,
            None,
        );
        assert_eq!(doc.shapes.len(), 2);
        let mask = rasterize_path(&doc.shapes[0].path, 64, 64, FillRule::NonZero).unwrap();
        assert!(mask.alpha.iter().sum::<f32>() > 100.0);
    }

    #[test]
    fn parses_compact_svg_arc_command() {
        let p = parse_svg_path_data("M10 10 A 10 10 0 1 1 30 10 Z");
        let mask = rasterize_path(&p, 64, 64, FillRule::NonZero).unwrap();
        assert!(mask.alpha.iter().sum::<f32>() > 100.0);
    }
}
