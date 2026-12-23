//! Packed, pointer-free draw stream. See mobile/ABI.md.
use crate::{
    Color, CornerRadii, Point, Rect, font,
    scene::{Primitive, Scene},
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

/// Packs `scene` into `out`. Images go into `textures` and are named, or whole into the stream
/// without it.
pub(super) fn encode(
    out: &mut Vec<u8>,
    scene: &Scene,
    view: Rect,
    mut textures: Option<&mut super::Textures>,
) {
    if let Some(textures) = &mut textures {
        textures.clear();
    }
    out.clear();
    out.extend_from_slice(&argb(scene.background).to_le_bytes());
    for cmd in &scene.commands {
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
        let p = scene.transform_offset(cmd.transform);
        let mut h = [0u32; 24];
        h[2..6].copy_from_slice(&rect(clip, Point::ZERO).map(f32::to_bits));
        let mut payload: &[u8] = &[];
        let (layer, corners);
        let (kind, bounds, radius, color) = match &cmd.primitive {
            Primitive::Quad(q) => {
                h[15] = argb(q.border);
                h[16] = q.border_width.to_bits();
                (1, rect(q.bounds, p), radii(q.radii), q.fill)
            }
            Primitive::Shadow(s) => {
                h[16..20].copy_from_slice(
                    &[s.offset.x, s.offset.y, s.blur_radius, s.spread].map(f32::to_bits),
                );
                (2, rect(s.bounds, p), radii(s.radii), s.color)
            }
            Primitive::TextRun(t) => {
                h[16] = t.font_size.to_bits();
                h[17] = (super::face(t.weight, t.role, t.slant) as f32).to_bits();
                payload = t.text.as_bytes();
                h[22] = payload.len() as u32;
                (
                    3,
                    [
                        t.origin.x + p.x,
                        t.origin.y + p.y,
                        cmd.bounds.width,
                        font::line_height(t.font_size),
                    ],
                    [0.; 4],
                    t.color,
                )
            }
            Primitive::Line(l) => {
                h[16] = l.width.to_bits();
                (
                    4,
                    [l.a.x + p.x, l.a.y + p.y, l.b.x + p.x, l.b.y + p.y],
                    [0.; 4],
                    l.color,
                )
            }
            Primitive::Circle(c) => (
                5,
                [c.center.x + p.x, c.center.y + p.y, c.radius, 0.],
                [0.; 4],
                c.color,
            ),
            Primitive::Polygon(area) => {
                corners = area.points.iter().fold(Vec::new(), |mut bytes, at| {
                    bytes.extend_from_slice(&(at.x + p.x).to_le_bytes());
                    bytes.extend_from_slice(&(at.y + p.y).to_le_bytes());
                    bytes
                });
                payload = &corners;
                h[22] = area.points.len() as u32;
                (
                    7,
                    rect(crate::scene::primitive::corners_bounds(&area.points), p),
                    [0.; 4],
                    area.color,
                )
            }
            Primitive::Image(i) => {
                h[16..20].copy_from_slice(&rect(i.mapped_rect(), p).map(f32::to_bits));
                h[20] = i.opacity.to_bits();
                let id = i.data.texture_id().0;
                // Integer texture tokens stay exact through a float32 scene slot.
                // After the exact range is exhausted, fall back to inline data.
                if i.data.painting().is_some() {
                    // The host has the pixels.
                } else if let Some(textures) = textures.as_mut().filter(|_| id <= 0xff_ffff) {
                    h[21] = (id as f32).to_bits();
                    textures.entry(id as u32).or_insert_with(|| i.data.clone());
                } else {
                    payload = i.data.rgba();
                }
                let kind = if let Some(painting) = i.data.painting() {
                    h[22] = painting;
                    8
                } else {
                    (h[22], h[23]) = (i.data.width(), i.data.height());
                    6
                };
                (kind, rect(i.bounds, p), radii(i.radii), Color::TRANSPARENT)
            }
            // The draw stream has no groups. Only a scene built by hand can hold one, because this
            // host's canvases record a layer as its pixels.
            Primitive::Composite(g) => {
                let paint = |c: &mut crate::Canvas<'_>| {
                    crate::renderer::cpu::replay_group(g, c);
                };
                let Some(pixels) = crate::paint::render_layer(g.source(), 2.0, paint) else {
                    continue;
                };
                layer = pixels;
                let (group, area) = &layer;
                h[16..20].copy_from_slice(&rect(g.map(*area), p).map(f32::to_bits));
                h[20] = g.opacity().to_bits();
                h[22] = group.width;
                h[23] = group.height;
                payload = &group.data;
                (6, rect(g.map(*area), p), [0.; 4], Color::TRANSPARENT)
            }
        };
        h[0] = kind;
        h[1] = (96 + payload.len().next_multiple_of(4)) as u32;
        h[6..10].copy_from_slice(&bounds.map(f32::to_bits));
        h[10..14].copy_from_slice(&radius.map(f32::to_bits));
        h[14] = argb(color);
        for n in h {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out.extend_from_slice(payload);
        out.resize(out.len().next_multiple_of(4), 0);
    }
}
