//! Host-supplied pictures painted between shapes and labels.
use super::{
    AspectRatio, Transform2D, XmlNode,
    labels::{length, root, transform},
};
use crate::{Canvas, CornerRadii, Point, Rect, image::ImageData};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone)]
struct Tile {
    key: String,
    rect: Rect,
    aspect: AspectRatio,
}

/// A layer of local SVG image references. No resource loading or decoding occurs here.
/// Map approved payloads to fragment keys in the host before parsing.
#[derive(Debug, Clone)]
pub struct SvgRasterLayer {
    tiles: Vec<Tile>,
    pixels: BTreeMap<String, Option<Arc<ImageData>>>,
    available: u64,
    warnings: Vec<&'static str>,
}
impl SvgRasterLayer {
    /// Accept only local fragment IDs and positive explicit dimensions, within a source byte
    /// budget and a shared decoded pixel budget. Shared references count only once.
    pub fn parse(source: &str, max_bytes: usize, max_pixels: u64) -> Result<Self, &'static str> {
        let n = root(source, max_bytes, false)?;
        let mut layer = Self {
            tiles: vec![],
            pixels: BTreeMap::new(),
            available: max_pixels,
            warnings: vec![],
        };
        layer.walk(&n, Transform2D::IDENTITY);
        Ok(layer)
    }
    /// Unique keys without the leading hash.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.pixels.keys().map(String::as_str)
    }
    /// Supply a decoded picture for a known key. Failed replacements preserve the old image.
    pub fn resolve(&mut self, key: &str, data: Arc<ImageData>) -> bool {
        let Some(slot) = self.pixels.get_mut(key) else {
            return false;
        };
        let area = |p: &ImageData| u64::from(p.width()) * u64::from(p.height());
        let room = self.available + slot.as_deref().map_or(0, area);
        if data.is_empty() || area(&data) > room {
            return false;
        }
        self.available = room - area(&data);
        *slot = Some(data);
        true
    }
    /// Skipped elements and missing pixel data.
    pub fn warnings(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.warnings.iter().copied().chain(
            self.pixels
                .values()
                .filter(|p| p.is_none())
                .map(|_| "unresolved image"),
        )
    }
    fn walk(&mut self, n: &XmlNode, parent: Transform2D) {
        if n.attr("display") == Some("none") || n.attr("visibility") == Some("hidden") {
            return;
        }
        let Some(t) = transform(n, parent) else {
            self.warnings.push("Unsupported image transform");
            return;
        };
        match n.name.as_str() {
            "svg" | "g" => {
                for child in &n.children {
                    self.walk(child, t);
                }
            }
            "image" => match tile(n, t) {
                Some(tile) => {
                    self.pixels.entry(tile.key.clone()).or_default();
                    self.tiles.push(tile);
                }
                None => self
                    .warnings
                    .push("Image needs a local fragment key and explicit bounds"),
            },
            _ => {}
        }
    }
    /// Draw resolved pictures using the shape layer's view transform. Each picture is clipped to
    /// its declared box. The caller supplies the outer document clip.
    pub fn draw(&self, c: &mut Canvas<'_>, view: Transform2D) {
        for tile in &self.tiles {
            let Some(Some(pixels)) = self.pixels.get(&tile.key) else {
                continue;
            };
            let Some(frame) = mapped(tile.rect, view) else {
                continue;
            };
            let source = Rect::new(0., 0., pixels.width() as f32, pixels.height() as f32);
            let Some(mapping) = mapped(source, tile.aspect.mapping(source, frame)) else {
                continue;
            };
            c.draw_shared_image(pixels, mapping, frame, CornerRadii::all(0.), 1.);
        }
    }
}
fn mapped(r: Rect, t: Transform2D) -> Option<Rect> {
    let a = t.transform_point(Point::new(r.x, r.y));
    let b = t.transform_point(Point::new(r.right(), r.bottom()));
    let dest = Rect::new(a.x, a.y, b.x - a.x, b.y - a.y);
    (!dest.is_empty()
        && [a.x, a.y, dest.width, dest.height]
            .iter()
            .all(|v| v.is_finite()))
    .then_some(dest)
}
fn tile(n: &XmlNode, t: Transform2D) -> Option<Tile> {
    let key = n
        .attr("href")
        .or_else(|| n.attr("xlink:href"))?
        .strip_prefix('#')?;
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return None;
    }
    let rect = Rect::new(
        length(n.attr("x").unwrap_or("0"))?,
        length(n.attr("y").unwrap_or("0"))?,
        length(n.attr("width")?)?,
        length(n.attr("height")?)?,
    );
    Some(Tile {
        key: key.into(),
        rect: mapped(rect, t)?,
        aspect: n
            .attr("preserveAspectRatio")
            .map(AspectRatio::parse)
            .unwrap_or_default(),
    })
}
