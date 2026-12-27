use crate::raster::{FillRule, Path, PathCmd};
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

#[derive(Debug, Clone, Copy)]
struct CubicSeg {
    c1: (f32, f32),
    c2: (f32, f32),
    end: (f32, f32),
}

#[derive(Debug, Clone)]
struct CubicSubpath {
    start: (f32, f32),
    segs: Vec<CubicSeg>,
    closed: bool,
}

#[inline]
fn lerp_pt(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

#[inline]
fn pt_dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn line_as_cubic(p0: (f32, f32), p1: (f32, f32)) -> CubicSeg {
    CubicSeg {
        c1: lerp_pt(p0, p1, 1.0 / 3.0),
        c2: lerp_pt(p0, p1, 2.0 / 3.0),
        end: p1,
    }
}

fn quad_as_cubic(p0: (f32, f32), q: (f32, f32), p1: (f32, f32)) -> CubicSeg {
    CubicSeg {
        c1: (
            p0.0 + (2.0 / 3.0) * (q.0 - p0.0),
            p0.1 + (2.0 / 3.0) * (q.1 - p0.1),
        ),
        c2: (
            p1.0 + (2.0 / 3.0) * (q.0 - p1.0),
            p1.1 + (2.0 / 3.0) * (q.1 - p1.1),
        ),
        end: p1,
    }
}

fn path_to_cubic_subpaths(path: &Path) -> Vec<CubicSubpath> {
    let mut out = Vec::new();
    let mut cur: Option<CubicSubpath> = None;
    let mut pen = (0.0f32, 0.0f32);

    for &cmd in &path.cmds {
        match cmd {
            PathCmd::MoveTo(x, y) => {
                if let Some(sub) = cur.take()
                    && !sub.segs.is_empty()
                {
                    out.push(sub);
                }
                pen = (x, y);
                cur = Some(CubicSubpath {
                    start: pen,
                    segs: Vec::new(),
                    closed: false,
                });
            }
            PathCmd::LineTo(x, y) => {
                let sub = cur.get_or_insert(CubicSubpath {
                    start: pen,
                    segs: Vec::new(),
                    closed: false,
                });
                let p1 = (x, y);
                sub.segs.push(line_as_cubic(pen, p1));
                pen = p1;
            }
            PathCmd::QuadTo(qx, qy, x, y) => {
                let sub = cur.get_or_insert(CubicSubpath {
                    start: pen,
                    segs: Vec::new(),
                    closed: false,
                });
                let p1 = (x, y);
                sub.segs.push(quad_as_cubic(pen, (qx, qy), p1));
                pen = p1;
            }
            PathCmd::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                let sub = cur.get_or_insert(CubicSubpath {
                    start: pen,
                    segs: Vec::new(),
                    closed: false,
                });
                let p1 = (x, y);
                sub.segs.push(CubicSeg {
                    c1: (c1x, c1y),
                    c2: (c2x, c2y),
                    end: p1,
                });
                pen = p1;
            }
            PathCmd::Close => {
                if let Some(mut sub) = cur.take() {
                    if pt_dist(pen, sub.start) > 1e-4 {
                        sub.segs.push(line_as_cubic(pen, sub.start));
                    }
                    sub.closed = true;
                    pen = sub.start;
                    if !sub.segs.is_empty() {
                        out.push(sub);
                    }
                }
            }
        }
    }
    if let Some(sub) = cur
        && !sub.segs.is_empty()
    {
        out.push(sub);
    }
    out
}

fn subpath_centroid(sub: &CubicSubpath) -> (f32, f32) {
    let mut sx = sub.start.0;
    let mut sy = sub.start.1;
    let mut n = 1.0f32;
    for s in &sub.segs {
        sx += s.end.0;
        sy += s.end.1;
        n += 1.0;
    }
    (sx / n, sy / n)
}

fn degenerate_subpath(pt: (f32, f32), segs: usize, closed: bool) -> CubicSubpath {
    CubicSubpath {
        start: pt,
        segs: vec![
            CubicSeg {
                c1: pt,
                c2: pt,
                end: pt,
            };
            segs.max(1)
        ],
        closed,
    }
}

/// Subdivide a cubic Bézier subpath using exact De Casteljau midpoint splits on its longest segments
/// until it has `target_segs` segments.
fn subdivide_subpath_to(sub: &mut CubicSubpath, target_segs: usize) {
    if sub.segs.is_empty() {
        sub.segs.push(CubicSeg {
            c1: sub.start,
            c2: sub.start,
            end: sub.start,
        });
    }
    while sub.segs.len() < target_segs {
        let mut best_idx = 0usize;
        let mut best_len = -1.0f32;
        let mut p0 = sub.start;
        for (i, seg) in sub.segs.iter().enumerate() {
            let len = pt_dist(p0, seg.c1) + pt_dist(seg.c1, seg.c2) + pt_dist(seg.c2, seg.end);
            if len > best_len {
                best_len = len;
                best_idx = i;
            }
            p0 = seg.end;
        }
        let seg_start = if best_idx == 0 {
            sub.start
        } else {
            sub.segs[best_idx - 1].end
        };
        let s = sub.segs[best_idx];
        // Exact De Casteljau midpoint (u = 0.5)
        let p01 = lerp_pt(seg_start, s.c1, 0.5);
        let p12 = lerp_pt(s.c1, s.c2, 0.5);
        let p23 = lerp_pt(s.c2, s.end, 0.5);
        let p012 = lerp_pt(p01, p12, 0.5);
        let p123 = lerp_pt(p12, p23, 0.5);
        let mid = lerp_pt(p012, p123, 0.5);

        sub.segs[best_idx] = CubicSeg {
            c1: p01,
            c2: p012,
            end: mid,
        };
        sub.segs.insert(
            best_idx + 1,
            CubicSeg {
                c1: p123,
                c2: p23,
                end: s.end,
            },
        );
    }
}

fn reverse_subpath(sub: &CubicSubpath) -> CubicSubpath {
    if sub.segs.is_empty() {
        return sub.clone();
    }
    let mut starts = Vec::with_capacity(sub.segs.len());
    let mut p = sub.start;
    for s in &sub.segs {
        starts.push(p);
        p = s.end;
    }
    let new_start = p;
    let mut rev_segs = Vec::with_capacity(sub.segs.len());
    for i in (0..sub.segs.len()).rev() {
        let s = sub.segs[i];
        rev_segs.push(CubicSeg {
            c1: s.c2,
            c2: s.c1,
            end: starts[i],
        });
    }
    CubicSubpath {
        start: new_start,
        segs: rev_segs,
        closed: sub.closed,
    }
}

fn rotate_closed_subpath(sub: &CubicSubpath, shift: usize) -> CubicSubpath {
    let n = sub.segs.len();
    if n == 0 || shift.is_multiple_of(n) {
        return sub.clone();
    }
    let k = shift % n;
    let new_start = sub.segs[k - 1].end;
    let mut segs = Vec::with_capacity(n);
    segs.extend_from_slice(&sub.segs[k..]);
    segs.extend_from_slice(&sub.segs[..k]);
    CubicSubpath {
        start: new_start,
        segs,
        closed: true,
    }
}

fn subpath_alignment_cost(a: &CubicSubpath, b: &CubicSubpath) -> f32 {
    let mut cost = (a.start.0 - b.start.0).powi(2) + (a.start.1 - b.start.1).powi(2);
    for (sa, sb) in a.segs.iter().zip(b.segs.iter()) {
        cost += (sa.end.0 - sb.end.0).powi(2) + (sa.end.1 - sb.end.1).powi(2);
    }
    cost
}

fn best_aligned_subpath(target_ref: &CubicSubpath, candidate: &CubicSubpath) -> CubicSubpath {
    if !target_ref.closed || !candidate.closed || candidate.segs.len() <= 1 {
        return candidate.clone();
    }
    let n = candidate.segs.len();
    let rev = reverse_subpath(candidate);
    let mut best = candidate.clone();
    let mut best_cost = f32::INFINITY;
    for base in [candidate, &rev] {
        for shift in 0..n {
            let rotated = rotate_closed_subpath(base, shift);
            let c = subpath_alignment_cost(target_ref, &rotated);
            if c < best_cost {
                best_cost = c;
                best = rotated;
            }
        }
    }
    best
}

/// Morph smoothly between any two vector `Path`s at interpolation factor `t` in `[0, 1]`
/// using exact cubic Bézier degree elevation, uniform De Casteljau subdivision, and optimal
/// closed-loop winding/rotation alignment.
pub fn morph_paths(from: &Path, to: &Path, t: f32) -> Path {
    let u = t.clamp(0.0, 1.0);
    if u <= 1e-5 {
        return from.clone();
    }
    if u >= 1.0 - 1e-5 {
        return to.clone();
    }

    let mut subs_a = path_to_cubic_subpaths(from);
    let mut subs_b = path_to_cubic_subpaths(to);
    if subs_a.is_empty() {
        return to.clone();
    }
    if subs_b.is_empty() {
        return from.clone();
    }

    // Align subpath counts by spawning collapsed degenerate subpaths at paired centroids
    while subs_a.len() < subs_b.len() {
        let idx = subs_a.len();
        let center = subs_a
            .last()
            .map(subpath_centroid)
            .unwrap_or_else(|| subpath_centroid(&subs_b[idx]));
        let segs = subs_b[idx].segs.len().max(1);
        subs_a.push(degenerate_subpath(center, segs, subs_b[idx].closed));
    }
    while subs_b.len() < subs_a.len() {
        let idx = subs_b.len();
        let center = subs_b
            .last()
            .map(subpath_centroid)
            .unwrap_or_else(|| subpath_centroid(&subs_a[idx]));
        let segs = subs_a[idx].segs.len().max(1);
        subs_b.push(degenerate_subpath(center, segs, subs_a[idx].closed));
    }

    let mut out = Path::new();
    for (sa, sb) in subs_a.iter_mut().zip(subs_b.iter_mut()) {
        let target_n = sa.segs.len().max(sb.segs.len()).max(1);
        subdivide_subpath_to(sa, target_n);
        subdivide_subpath_to(sb, target_n);
        let aligned_b = best_aligned_subpath(sa, sb);

        let st = lerp_pt(sa.start, aligned_b.start, u);
        out.move_to(st.0, st.1);
        for (ca, cb) in sa.segs.iter().zip(aligned_b.segs.iter()) {
            let c1 = lerp_pt(ca.c1, cb.c1, u);
            let c2 = lerp_pt(ca.c2, cb.c2, u);
            let end = lerp_pt(ca.end, cb.end, u);
            out.cubic_to(c1.0, c1.1, c2.0, c2.1, end.0, end.1);
        }
        if sa.closed || aligned_b.closed {
            out.close();
        }
    }
    out
}

/// Morph two `SvgDocument`s smoothly into `from`'s viewBox at interpolation factor `t` in `[0, 1]`.
pub fn morph_svg_documents(from: &SvgDocument, to: &SvgDocument, t: f32) -> SvgDocument {
    let u = t.clamp(0.0, 1.0);
    if from.shapes.is_empty() {
        return to.clone();
    }
    if to.shapes.is_empty() || u <= 1e-5 {
        return from.clone();
    }

    // Map `to` coordinates smoothly into `from`'s viewBox (aspect-preserving centered fit).
    let sx = from.view_w.max(1e-3) / to.view_w.max(1e-3);
    let sy = from.view_h.max(1e-3) / to.view_h.max(1e-3);
    let fit_scale = sx.min(sy);
    let mapped_w = to.view_w * fit_scale;
    let mapped_h = to.view_h * fit_scale;
    let dx = from.view_x + (from.view_w - mapped_w) * 0.5;
    let dy = from.view_y + (from.view_h - mapped_h) * 0.5;
    let to_into_from = Affine2D::translate(dx, dy)
        .concat(Affine2D::scale(fit_scale, fit_scale))
        .concat(Affine2D::translate(-to.view_x, -to.view_y));

    let count = from.shapes.len().max(to.shapes.len());
    let mut shapes = Vec::with_capacity(count);
    for i in 0..count {
        let a = &from.shapes[i.min(from.shapes.len() - 1)];
        let b = &to.shapes[i.min(to.shapes.len() - 1)];
        let b_path = b.path.transformed(to_into_from);
        let morphed = morph_paths(&a.path, &b_path, u);
        shapes.push(SvgShape {
            path: morphed,
            fill: a.fill.clone().or_else(|| b.fill.clone()),
            stroke: a.stroke.or(b.stroke),
            fill_rule: a.fill_rule,
            opacity: a.opacity + (b.opacity - a.opacity) * u,
        });
    }

    SvgDocument {
        view_x: from.view_x,
        view_y: from.view_y,
        view_w: from.view_w,
        view_h: from.view_h,
        shapes,
    }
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

    #[test]
    fn morphs_triangle_to_square_and_star_with_de_casteljau_alignment() {
        // 3-segment triangle -> 8-segment 4-point star (different segment counts & concave vertices!)
        let tri = parse_svg_path_data("M 32 6 L 58 54 L 6 54 Z");
        let star = parse_svg_path_data(
            "M 32 4 L 39 25 L 60 32 L 39 39 L 32 60 L 25 39 L 4 32 L 25 25 Z",
        );

        let m0 = morph_paths(&tri, &star, 0.0);
        let m5 = morph_paths(&tri, &star, 0.5);
        let m1 = morph_paths(&tri, &star, 1.0);

        let a0: f32 = rasterize_path(&m0, 64, 64, FillRule::NonZero)
            .unwrap()
            .alpha
            .iter()
            .sum();
        let a5: f32 = rasterize_path(&m5, 64, 64, FillRule::NonZero)
            .unwrap()
            .alpha
            .iter()
            .sum();
        let a1: f32 = rasterize_path(&m1, 64, 64, FillRule::NonZero)
            .unwrap()
            .alpha
            .iter()
            .sum();

        assert!(a0 > 900.0, "triangle area too small: {a0}");
        assert!(a5 > 600.0, "morphed midpoint area collapsed (twist?): {a5}");
        assert!(a1 > 600.0, "star area too small: {a1}");

        // Midpoint bounding box should interpolate smoothly between triangle and star!
        let (_, y0_tri, _, y1_tri) = m0.bounds().unwrap();
        let (_, y0_mid, _, y1_mid) = m5.bounds().unwrap();
        let (_, y0_star, _, y1_star) = m1.bounds().unwrap();
        assert!(y1_mid > y1_tri + 1.0 && y1_mid < y1_star - 0.5, "y1={y0_tri}/{y1_tri} -> {y0_mid}/{y1_mid} -> {y0_star}/{y1_star}");
    }
}
