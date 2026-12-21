//! Parsers for SVG attribute micro-syntaxes: numbers, path data, transforms and colors.

use crate::graphics::{Path, PathBuilder, Transform2D};
use crate::{Color, Point};
use std::f32::consts::{PI, TAU};

/// Scans numbers and flags out of SVG data strings.
struct Scanner<'a> {
    s: &'a [u8],
    at: usize,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            s: text.as_bytes(),
            at: 0,
        }
    }
    fn skip_sep(&mut self) {
        while self.at < self.s.len()
            && (self.s[self.at].is_ascii_whitespace() || self.s[self.at] == b',')
        {
            self.at += 1;
        }
    }
    fn skip_ws(&mut self) {
        while self.at < self.s.len() && self.s[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }
    fn eof(&mut self) -> bool {
        self.skip_sep();
        self.at >= self.s.len()
    }
    /// Reads a number such as `-1.5e3`, `.5`, or `1.` Returns `None` without consuming on failure.
    fn number(&mut self) -> Option<f32> {
        self.skip_sep();
        let start = self.at;
        let mut i = self.at;
        let s = self.s;
        if matches!(s.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let digits_start = i;
        while s.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        let mut digits = i - digits_start;
        if s.get(i) == Some(&b'.') {
            i += 1;
            let frac = i;
            while s.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            digits += i - frac;
        }
        if digits == 0 {
            return None;
        }
        if matches!(s.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(s.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if s.get(j).is_some_and(u8::is_ascii_digit) {
                while s.get(j).is_some_and(u8::is_ascii_digit) {
                    j += 1;
                }
                i = j;
            }
        }
        let text = std::str::from_utf8(&s[start..i]).ok()?;
        let v: f32 = text.parse().ok()?;
        self.at = i;
        v.is_finite().then_some(v)
    }
    /// Arc flags are single `0`/`1` characters that may touch the next number.
    fn flag(&mut self) -> Option<bool> {
        self.skip_sep();
        match self.peek() {
            Some(b'0') => {
                self.at += 1;
                Some(false)
            }
            Some(b'1') => {
                self.at += 1;
                Some(true)
            }
            _ => None,
        }
    }
}

/// Parses a plain number, ignoring surrounding whitespace.
#[must_use]
pub fn parse_number(text: &str) -> Option<f32> {
    let mut sc = Scanner::new(text);
    let v = sc.number()?;
    sc.eof().then_some(v)
}

/// Parses a whitespace/comma separated list of numbers, stopping at the first invalid token.
#[must_use]
pub fn parse_number_list(text: &str) -> Vec<f32> {
    let mut sc = Scanner::new(text);
    let mut out = Vec::new();
    while let Some(v) = sc.number() {
        out.push(v);
    }
    out
}

/// Parses a length, converting absolute units to pixels. Percentages resolve against `reference`.
/// `None` when the text is not a length or its pixel value is not finite.
#[must_use]
pub fn parse_length(text: &str, reference: f32) -> Option<f32> {
    let text = text.trim();
    let mut sc = Scanner::new(text);
    let v = sc.number()?;
    let unit = text.get(sc.at..)?.trim();
    let factor = match unit {
        "" | "px" => 1.,
        "pt" => 96. / 72.,
        "pc" => 16.,
        "mm" => 96. / 25.4,
        "cm" => 96. / 2.54,
        "in" => 96.,
        "em" => 16.,
        "ex" => 8.,
        "%" => return Some(v / 100. * reference).filter(|v| v.is_finite()),
        _ => return None,
    };
    Some(v * factor).filter(|v| v.is_finite())
}

fn ellipse_arc(
    b: &mut PathBuilder,
    from: Point,
    (rx, ry): (f32, f32),
    rotation_deg: f32,
    large: bool,
    sweep: bool,
    to: Point,
) {
    if from == to {
        return;
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0. || ry == 0. {
        b.line_to(to);
        return;
    }
    // Endpoint to center parameterization (SVG implementation notes F.6.5).
    let (sin, cos) = rotation_deg.to_radians().sin_cos();
    let dx = (from.x - to.x) * 0.5;
    let dy = (from.y - to.y) * 0.5;
    let x1 = cos * dx + sin * dy;
    let y1 = -sin * dx + cos * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1. {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let (rx2, ry2) = (rx * rx, ry * ry);
    let num = rx2 * ry2 - rx2 * y1 * y1 - ry2 * x1 * x1;
    let den = rx2 * y1 * y1 + ry2 * x1 * x1;
    let mut coef = if den == 0. {
        0.
    } else {
        (num / den).max(0.).sqrt()
    };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1 / ry;
    let cyp = -coef * ry * x1 / rx;
    let cx = cos * cxp - sin * cyp + (from.x + to.x) * 0.5;
    let cy = sin * cxp + cos * cyp + (from.y + to.y) * 0.5;
    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let a = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        if a.is_finite() { a } else { 0. }
    };
    let ux = (x1 - cxp) / rx;
    let uy = (y1 - cyp) / ry;
    let vx = (-x1 - cxp) / rx;
    let vy = (-y1 - cyp) / ry;
    let start = angle(1., 0., ux, uy);
    let mut delta = angle(ux, uy, vx, vy);
    if !sweep && delta > 0. {
        delta -= TAU;
    } else if sweep && delta < 0. {
        delta += TAU;
    }
    let n = (delta.abs() / (PI * 0.5) - 1e-4).ceil().max(1.) as usize;
    let step = delta / n as f32;
    let k = 4. / 3. * (step / 4.).tan();
    let point = |a: f32, t: f32| {
        let (s, c) = a.sin_cos();
        // Point on the unit circle, offset along the tangent by t, then mapped.
        let (ex, ey) = (rx * (c - t * s), ry * (s + t * c));
        Point::new(cos * ex - sin * ey + cx, sin * ex + cos * ey + cy)
    };
    for i in 0..n {
        let a = start + i as f32 * step;
        let e = a + step;
        let end = if i + 1 == n { to } else { point(e, 0.) };
        b.cubic_to(point(a, k), point(e, -k), end);
    }
}

/// Parses SVG path data (`d`) into absolute commands. Relative, smooth, quadratic and arc
/// commands are normalized. On a syntax error the commands parsed so far are kept.
#[must_use]
pub fn parse_path_data(d: &str) -> Path {
    let mut b = PathBuilder::new();
    let mut sc = Scanner::new(d);
    let mut cur = Point::ZERO;
    let mut start = Point::ZERO;
    let mut last_cubic: Option<Point> = None;
    let mut last_quad: Option<Point> = None;
    let mut cmd = 0u8;
    let mut first = true;
    let mut have_move = false;
    loop {
        sc.skip_ws();
        let Some(c) = sc.peek() else { break };
        if c.is_ascii_alphabetic() {
            cmd = c;
            sc.at += 1;
            if matches!(cmd, b'z' | b'Z') {
                if have_move {
                    b.close();
                    cur = start;
                }
                last_cubic = None;
                last_quad = None;
                first = false;
                continue;
            }
        } else if cmd == 0 || matches!(cmd, b'z' | b'Z') || sc.eof() {
            break;
        }
        if first && !matches!(cmd, b'M' | b'm') {
            break;
        }
        first = false;
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cur.x, cur.y) } else { (0., 0.) };
        let mut next_cubic = None;
        let mut next_quad = None;
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let (Some(x), Some(y)) = (sc.number(), sc.number()) else {
                    break;
                };
                cur = Point::new(x + ox, y + oy);
                start = cur;
                have_move = true;
                b.move_to(cur);
                // Further coordinate pairs are implicit line-tos.
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                let (Some(x), Some(y)) = (sc.number(), sc.number()) else {
                    break;
                };
                cur = Point::new(x + ox, y + oy);
                b.line_to(cur);
            }
            b'H' => {
                let Some(x) = sc.number() else { break };
                cur = Point::new(x + ox, cur.y);
                b.line_to(cur);
            }
            b'V' => {
                let Some(y) = sc.number() else { break };
                cur = Point::new(cur.x, y + oy);
                b.line_to(cur);
            }
            b'C' => {
                let mut v = [0f32; 6];
                if !fill(&mut sc, &mut v) {
                    break;
                }
                let p1 = Point::new(v[0] + ox, v[1] + oy);
                let p2 = Point::new(v[2] + ox, v[3] + oy);
                cur = Point::new(v[4] + ox, v[5] + oy);
                b.cubic_to(p1, p2, cur);
                next_cubic = Some(p2);
            }
            b'S' => {
                let mut v = [0f32; 4];
                if !fill(&mut sc, &mut v) {
                    break;
                }
                let p1 = last_cubic.map_or(cur, |p| Point::new(2. * cur.x - p.x, 2. * cur.y - p.y));
                let p2 = Point::new(v[0] + ox, v[1] + oy);
                cur = Point::new(v[2] + ox, v[3] + oy);
                b.cubic_to(p1, p2, cur);
                next_cubic = Some(p2);
            }
            b'Q' => {
                let mut v = [0f32; 4];
                if !fill(&mut sc, &mut v) {
                    break;
                }
                let p1 = Point::new(v[0] + ox, v[1] + oy);
                cur = Point::new(v[2] + ox, v[3] + oy);
                b.quad_to(p1, cur);
                next_quad = Some(p1);
            }
            b'T' => {
                let mut v = [0f32; 2];
                if !fill(&mut sc, &mut v) {
                    break;
                }
                let p1 = last_quad.map_or(cur, |p| Point::new(2. * cur.x - p.x, 2. * cur.y - p.y));
                cur = Point::new(v[0] + ox, v[1] + oy);
                b.quad_to(p1, cur);
                next_quad = Some(p1);
            }
            b'A' => {
                let (Some(rx), Some(ry), Some(rot)) = (sc.number(), sc.number(), sc.number())
                else {
                    break;
                };
                let (Some(large), Some(sweep)) = (sc.flag(), sc.flag()) else {
                    break;
                };
                let (Some(x), Some(y)) = (sc.number(), sc.number()) else {
                    break;
                };
                let to = Point::new(x + ox, y + oy);
                ellipse_arc(&mut b, cur, (rx, ry), rot, large, sweep, to);
                cur = to;
            }
            _ => break,
        }
        last_cubic = next_cubic;
        last_quad = next_quad;
    }
    b.build()
}

fn fill(sc: &mut Scanner<'_>, out: &mut [f32]) -> bool {
    for slot in out.iter_mut() {
        match sc.number() {
            Some(v) => *slot = v,
            None => return false,
        }
    }
    true
}

/// Parses a `transform` list (`matrix`, `translate`, `scale`, `rotate`, `skewX`, `skewY`).
/// Returns `None` for malformed lists. An empty list is the identity.
#[must_use]
pub fn parse_transform(text: &str) -> Option<Transform2D> {
    let mut total = Transform2D::IDENTITY;
    let mut rest = text.trim();
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let close = rest.find(')')?;
        if close < open {
            return None;
        }
        let name = rest[..open].trim();
        let args = parse_number_list(&rest[open + 1..close]);
        let t = match (name, args.as_slice()) {
            ("matrix", &[a, b, c, d, e, f]) => Transform2D([a, b, c, d, e, f]),
            ("translate", &[x]) => Transform2D::translate(x, 0.),
            ("translate", &[x, y]) => Transform2D::translate(x, y),
            ("scale", &[s]) => Transform2D::scale(s, s),
            ("scale", &[x, y]) => Transform2D::scale(x, y),
            ("rotate", &[a]) => Transform2D::rotate(a.to_radians()),
            ("rotate", &[a, cx, cy]) => Transform2D::translate(-cx, -cy)
                .then(Transform2D::rotate(a.to_radians()))
                .then(Transform2D::translate(cx, cy)),
            ("skewX", &[a]) => Transform2D([1., 0., a.to_radians().tan(), 1., 0., 0.]),
            ("skewY", &[a]) => Transform2D([1., a.to_radians().tan(), 0., 1., 0., 0.]),
            _ => return None,
        };
        if !t.0.iter().all(|v| v.is_finite()) {
            return None;
        }
        // Later transforms in the list apply to points first.
        total = t.then(total);
        rest = rest[close + 1..].trim_start_matches([' ', ',', '\t', '\n', '\r']);
    }
    Some(total)
}

/// A parsed `fill` / `stroke` value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaintValue {
    /// `none`.
    None,
    /// A literal sRGB color (alpha included).
    Color(Color),
    /// `currentColor`, resolved to a theme token at draw time.
    Current,
    /// A reference such as `url(#grad)` that this subset cannot paint.
    Unsupported,
}

const NAMED: &[(&str, [u8; 3])] = &[
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
    ("red", [255, 0, 0]),
    ("green", [0, 128, 0]),
    ("blue", [0, 0, 255]),
    ("yellow", [255, 255, 0]),
    ("cyan", [0, 255, 255]),
    ("aqua", [0, 255, 255]),
    ("magenta", [255, 0, 255]),
    ("fuchsia", [255, 0, 255]),
    ("gray", [128, 128, 128]),
    ("grey", [128, 128, 128]),
    ("silver", [192, 192, 192]),
    ("maroon", [128, 0, 0]),
    ("olive", [128, 128, 0]),
    ("lime", [0, 255, 0]),
    ("teal", [0, 128, 128]),
    ("navy", [0, 0, 128]),
    ("purple", [128, 0, 128]),
    ("orange", [255, 165, 0]),
    ("pink", [255, 192, 203]),
    ("brown", [165, 42, 42]),
    ("gold", [255, 215, 0]),
    ("indigo", [75, 0, 130]),
    ("violet", [238, 130, 238]),
    ("crimson", [220, 20, 60]),
    ("coral", [255, 127, 80]),
    ("salmon", [250, 128, 114]),
    ("tomato", [255, 99, 71]),
    ("turquoise", [64, 224, 208]),
    ("lightgray", [211, 211, 211]),
    ("lightgrey", [211, 211, 211]),
    ("darkgray", [169, 169, 169]),
    ("darkgrey", [169, 169, 169]),
    ("slategray", [112, 128, 144]),
    ("slategrey", [112, 128, 144]),
    ("dimgray", [105, 105, 105]),
    ("dimgrey", [105, 105, 105]),
];

fn channel(text: &str) -> Option<u8> {
    let text = text.trim();
    let v = match text.strip_suffix('%') {
        Some(p) => parse_number(p)? * 2.55,
        None => parse_number(text)?,
    };
    Some(v.clamp(0., 255.).round() as u8)
}

fn alpha(text: &str) -> Option<u8> {
    let text = text.trim();
    let v = match text.strip_suffix('%') {
        Some(p) => parse_number(p)? / 100.,
        None => parse_number(text)?,
    };
    Some((v.clamp(0., 1.) * 255.).round() as u8)
}

/// Parses a CSS color: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, a common named
/// color, or `transparent`. SVG colors are sRGB.
#[must_use]
pub fn parse_color(text: &str) -> Option<Color> {
    let t = text.trim();
    if let Some(hex) = t.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let d = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok().map(|v| v * 17);
        let p = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        return match hex.len() {
            3 => Some(Color::rgb(d(0)?, d(1)?, d(2)?)),
            4 => Some(Color::rgba(d(0)?, d(1)?, d(2)?, d(3)?)),
            6 => Some(Color::rgb(p(0)?, p(2)?, p(4)?)),
            8 => Some(Color::rgba(p(0)?, p(2)?, p(4)?, p(6)?)),
            _ => None,
        };
    }
    let lower = t.to_ascii_lowercase();
    if lower == "transparent" {
        return Some(Color::TRANSPARENT);
    }
    if let Some(body) = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
        .and_then(|b| b.strip_suffix(')'))
    {
        let parts: Vec<&str> = body
            .split([',', ' ', '/'])
            .filter(|s| !s.is_empty())
            .collect();
        return match parts.as_slice() {
            [r, g, b] => Some(Color::rgb(channel(r)?, channel(g)?, channel(b)?)),
            [r, g, b, a] => Some(Color::rgba(
                channel(r)?,
                channel(g)?,
                channel(b)?,
                alpha(a)?,
            )),
            _ => None,
        };
    }
    NAMED
        .iter()
        .find(|(n, _)| *n == lower)
        .map(|(_, [r, g, b])| Color::rgb(*r, *g, *b))
}

/// Parses a paint value. `inherit` is handled by the caller.
#[must_use]
pub fn parse_paint(text: &str) -> Option<PaintValue> {
    let t = text.trim();
    if t.eq_ignore_ascii_case("none") {
        return Some(PaintValue::None);
    }
    if t.eq_ignore_ascii_case("currentcolor") {
        return Some(PaintValue::Current);
    }
    if t.starts_with("url(") {
        return Some(PaintValue::Unsupported);
    }
    parse_color(t).map(PaintValue::Color)
}
