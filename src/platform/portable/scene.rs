//! Packed, pointer-free draw stream. See mobile/ABI.md.
use super::drawing::Drawing;
use crate::platform::touch::Over;
use crate::{
    Color, CornerRadii, Point, Rect, Transform2D, font,
    layout::SCROLL_HANG,
    scene::{Primitive, Scene, reduce::Allowance},
    text::bidi::{Direction, direction},
};

fn argb(c: Color) -> u32 {
    u32::from_be_bytes([c.a, c.r, c.g, c.b])
}
fn rect(r: Rect, off: Point) -> [f32; 4] {
    [r.x + off.x, r.y + off.y, r.width, r.height]
}
fn radii(r: CornerRadii) -> [f32; 4] {
    [r.top_left, r.top_right, r.bottom_right, r.bottom_left]
}

/// Where the commands of a group land: a scale and an offset, and what fades and cuts them.
struct Place<'a> {
    scale: (f32, f32),
    /// What letters, lines and corners grow by.
    size: f32,
    offset: Point,
    opacity: f32,
    clip: Rect,
    /// Pixels of the screen for a point.
    density: f32,
    allowance: &'a Allowance,
}
impl Place<'_> {
    fn point(&self, x: f32, y: f32) -> [f32; 2] {
        let (a, d) = self.scale;
        [x * a + self.offset.x, y * d + self.offset.y]
    }
    fn rect(&self, [x, y, width, height]: [f32; 4]) -> [f32; 4] {
        let [x, y] = self.point(x, y);
        [x, y, width * self.scale.0, height * self.scale.1]
    }
    /// A length without a direction, such as a font size or a line width.
    fn length(&self, length: f32) -> f32 {
        length * self.size
    }
    fn color(&self, color: Color) -> Color {
        let a = (f32::from(color.a) * self.opacity).round() as u8;
        Color { a, ..color }
    }
}

/// Packs `scene` into `out`. Images go into `textures` and are named, or whole into the stream
/// without it. Returns whether a picture wants another frame, as `pixels` were not enough for it.
pub(super) fn encode(
    out: &mut Vec<u8>,
    scene: &Scene,
    view: Rect,
    mut textures: Option<&mut super::Textures>,
    over: Option<&Over>,
    above: Option<&Scene>,
    (density, pixels): (f32, usize),
) -> bool {
    let allowance = Allowance::new(pixels);
    if let Some(textures) = &mut textures {
        textures.clear();
    }
    out.clear();
    out.extend_from_slice(&argb(scene.background).to_le_bytes());
    let place = Place {
        scale: (1., 1.),
        size: 1.,
        offset: Point::ZERO,
        opacity: 1.,
        clip: view,
        density,
        allowance: &allowance,
    };
    write(out, scene, view, &place, &mut textures, over);
    if let Some(above) = above {
        write(out, above, view, &place, &mut textures, None);
    }
    allowance.waits()
}

/// Where the content of an area goes that is pulled past its end, and the clips of that content.
fn pulled<'a>(scene: &Scene, over: &Over, still: &Place<'a>) -> (Place<'a>, Vec<bool>) {
    let mut inside = vec![false; scene.clips.len()];
    let mut shown = over.view;
    for (i, clip) in scene.clips.iter().enumerate() {
        let parent = clip.parent.map(|p| p.0 as usize);
        let around = parent.and_then(|p| scene.clips.get(p)?.bounds);
        let own = around.map_or(Some(over.view), |a| a.intersection(&over.view));
        // A side where nothing is scrolled away lets the content hang over the edge.
        let wide = over.view.inflate(SCROLL_HANG);
        let wide = around.map_or(Some(wide), |a| a.intersection(&wide));
        let same = |a: Rect, b: Rect, wide: Rect| {
            let side = |f: fn(&Rect) -> f32| {
                let at = f(&a);
                (at - f(&b)).abs() < 0.1 || (at - f(&wide)).abs() < 0.1
            };
            side(|r| r.x) && side(|r| r.y) && side(Rect::right) && side(Rect::bottom)
        };
        let within = parent.is_some_and(|p| inside.get(p) == Some(&true));
        let is = !within
            && matches!((clip.bounds, own, wide), (Some(a), Some(b), Some(w)) if same(a, b, w));
        if is {
            shown = clip.bounds.unwrap_or(shown);
        }
        inside[i] = is || within;
    }
    let (scale, offset) = over.map();
    let place = Place {
        scale,
        size: 1.,
        offset,
        opacity: 1.,
        clip: shown,
        ..*still
    };
    (place, inside)
}

/// Writes the commands of `scene` that show in `view`, both in the coordinates of the scene.
fn write(
    out: &mut Vec<u8>,
    scene: &Scene,
    view: Rect,
    place: &Place,
    textures: &mut Option<&mut super::Textures>,
    over: Option<&Over>,
) {
    let over = over.map(|over| (pulled(scene, over, place), over.view));
    let still = place;
    for cmd in &scene.commands {
        let covers = |v: &Rect| {
            let Primitive::Quad(q) = &cmd.primitive else {
                return false;
            };
            let (b, p) = (q.bounds, scene.transform_offset(cmd.transform));
            (b.x + p.x - v.x).abs() < 1.
                && (b.y + p.y - v.y).abs() < 1.
                && (b.width - v.width).abs() < 1.
                && (b.height - v.height).abs() < 1.
        };
        // What fills the whole area lies behind the content and stays.
        let place = match &over {
            Some(((moved, inside), view))
                if inside.get(cmd.clip.0 as usize) == Some(&true) && !covers(view) =>
            {
                moved
            }
            _ => still,
        };
        let Some(clip) = scene
            .clip_rect(cmd.clip)
            .unwrap_or(view)
            .intersection(&view)
        else {
            continue;
        };
        if cmd.bounds.intersection(&clip).is_none() {
            continue;
        }
        let [x, y, width, height] = place.rect(rect(clip, Point::ZERO));
        let Some(clip) = Rect::new(x, y, width, height).intersection(&place.clip) else {
            continue;
        };
        let p = scene.transform_offset(cmd.transform);
        let mut h = [0u32; 24];
        h[2..6].copy_from_slice(&rect(clip, Point::ZERO).map(f32::to_bits));
        let mut payload: &[u8] = &[];
        let (layer, corners, image);
        let (kind, bounds, radius, color) = match &cmd.primitive {
            Primitive::Quad(q) => {
                h[15] = argb(place.color(q.border));
                h[16] = place.length(q.border_width).to_bits();
                (1, place.rect(rect(q.bounds, p)), radii(q.radii), q.fill)
            }
            Primitive::Shadow(s) => {
                let (a, d) = place.scale;
                let [blur, spread] = [s.blur_radius, s.spread].map(|n| place.length(n));
                h[16..20].copy_from_slice(
                    &[s.offset.x * a, s.offset.y * d, blur, spread].map(f32::to_bits),
                );
                (2, place.rect(rect(s.bounds, p)), radii(s.radii), s.color)
            }
            Primitive::TextRun(t) => {
                h[16] = place.length(t.font_size).to_bits();
                h[17] = (super::face(t.weight, t.role, t.slant) as f32).to_bits();
                payload = t.text.as_bytes();
                h[22] = payload.len() as u32;
                // The browser would otherwise order the text by the direction of the page.
                h[23] = u32::from(direction(&t.text) == Direction::RightToLeft);
                (
                    3,
                    place.rect([
                        t.origin.x + p.x,
                        t.origin.y + p.y,
                        cmd.bounds.width,
                        font::line_height(t.font_size),
                    ]),
                    [0.; 4],
                    t.color,
                )
            }
            Primitive::Line(l) => {
                h[16] = place.length(l.width).to_bits();
                let [ax, ay] = place.point(l.a.x + p.x, l.a.y + p.y);
                let [bx, by] = place.point(l.b.x + p.x, l.b.y + p.y);
                (4, [ax, ay, bx, by], [0.; 4], l.color)
            }
            Primitive::Circle(c) => {
                let [x, y] = place.point(c.center.x + p.x, c.center.y + p.y);
                (5, [x, y, place.length(c.radius), 0.], [0.; 4], c.color)
            }
            Primitive::Polygon(area) => {
                corners = area.points.iter().fold(
                    Vec::with_capacity(area.points.len() * 8),
                    |mut bytes, at| {
                        for v in place.point(at.x + p.x, at.y + p.y) {
                            bytes.extend_from_slice(&v.to_le_bytes());
                        }
                        bytes
                    },
                );
                payload = &corners;
                h[22] = area.points.len() as u32;
                let bounds = crate::scene::primitive::corners_bounds(&area.points);
                (7, place.rect(rect(bounds, p)), [0.; 4], area.color)
            }
            Primitive::Image(i) if i.data.browser_drawing().is_some() => {
                let Some(drawing) = i.data.browser_drawing() else {
                    continue;
                };
                let bounds = place.rect(rect(i.bounds, p));
                h[20] = (i.opacity * place.opacity).to_bits();
                let [x, y] = place.point(p.x, p.y);
                let (sx, sy) = place.scale;
                let way = Transform2D([sx, 0., 0., sy, x, y]);
                let (kind, matrix) = match drawing {
                    Drawing::Paths(bytes) => {
                        payload = bytes;
                        (9, Transform2D::translate(i.bounds.x, i.bounds.y).then(way))
                    }
                    Drawing::Turn(source, area, transform) => {
                        h[16..20].copy_from_slice(&rect(*area, Point::ZERO).map(f32::to_bits));
                        let id = source.texture_id().0;
                        if let Some(textures) = textures.as_mut().filter(|_| id <= 0xff_ffff) {
                            h[21] = (id as f32).to_bits();
                            textures
                                .entry(id as u32)
                                .or_insert_with(|| source.as_ref().clone());
                        } else {
                            payload = source.rgba();
                        }
                        (h[22], h[23]) = (source.width(), source.height());
                        (10, transform.then(way))
                    }
                    Drawing::Bands(points, stroke, bytes) => {
                        h[16] = stroke.to_bits();
                        h[22] = *points;
                        payload = bytes;
                        (12, way)
                    }
                    Drawing::Dots(bytes) => {
                        payload = bytes;
                        (11, way)
                    }
                };
                h[10..16].copy_from_slice(&matrix.0.map(f32::to_bits));
                (kind, bounds, [0.; 4], Color::TRANSPARENT)
            }
            Primitive::Image(i) => {
                let whole = place.rect(rect(i.mapped_rect(), p));
                h[16..20].copy_from_slice(&whole.map(f32::to_bits));
                let (w, tall) = (whole[2] * place.density, whole[3] * place.density);
                image = i.data.sized_within(w, tall, place.allowance);
                h[20] = (i.opacity * place.opacity).to_bits();
                let id = image.texture_id().0;
                // Integer texture tokens stay exact through a float32 scene slot.
                // After the exact range is exhausted, fall back to inline data.
                if i.data.painting().is_some() {
                    // The host has the pixels.
                } else if let Some(textures) = textures.as_mut().filter(|_| id <= 0xff_ffff) {
                    h[21] = (id as f32).to_bits();
                    textures.entry(id as u32).or_insert_with(|| image.clone());
                } else {
                    payload = image.rgba();
                }
                let kind = if let Some(painting) = i.data.painting() {
                    h[22] = painting;
                    8
                } else {
                    (h[22], h[23]) = (image.width(), image.height());
                    6
                };
                (
                    kind,
                    place.rect(rect(i.bounds, p)),
                    radii(i.radii),
                    Color::TRANSPARENT,
                )
            }
            // The draw stream has no groups, and only the host has a font. So a group with words is
            // sent as the commands it is made of, each fading by itself.
            Primitive::Composite(g) if g.has_text() && g.blur() <= 0. => {
                let Transform2D([a, _, _, d, e, f]) = g.transform();
                let [x, y] = place.point(e + p.x, f + p.y);
                let inner = Place {
                    scale: (a * place.scale.0, d * place.scale.1),
                    size: (a * d).sqrt() * place.size,
                    offset: Point::new(x, y),
                    opacity: g.opacity() * place.opacity,
                    clip,
                    ..*place
                };
                write(out, g.scene(), g.source(), &inner, textures, None);
                continue;
            }
            // One without words becomes its pixels, whose parts do not show through each other.
            Primitive::Composite(g) => {
                let paint = |c: &mut crate::Canvas<'_>| {
                    crate::renderer::cpu::replay_group(g, c);
                };
                let Some(pixels) = crate::paint::render_layer(g.source(), 2.0, paint) else {
                    continue;
                };
                layer = pixels;
                let (group, area) = &layer;
                let area = place.rect(rect(g.map(*area), p));
                h[16..20].copy_from_slice(&area.map(f32::to_bits));
                h[20] = (g.opacity() * place.opacity).to_bits();
                h[22] = group.width;
                h[23] = group.height;
                payload = &group.data;
                (6, area, [0.; 4], Color::TRANSPARENT)
            }
        };
        h[0] = kind;
        h[1] = (96 + payload.len().next_multiple_of(4)) as u32;
        h[6..10].copy_from_slice(&bounds.map(f32::to_bits));
        if kind < 9 {
            h[10..14].copy_from_slice(&radius.map(|r| place.length(r).to_bits()));
            h[14] = argb(place.color(color));
        }
        // Append the fixed header in one copy, even for a frame of thousands of shapes.
        out.extend_from_slice(h.map(u32::to_le_bytes).as_flattened());
        out.extend_from_slice(payload);
        out.resize(out.len().next_multiple_of(4), 0);
    }
}
