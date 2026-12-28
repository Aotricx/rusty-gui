//! Extra commands for a canvas that can draw curves and transform textures itself.
use crate::{Canvas, Color, CornerRadii, Point, Rect, Transform2D, scene::ImageData};
use std::{cell::Cell, sync::Arc};

thread_local!(pub(super) static ENABLED: Cell<bool> = const { Cell::new(false) });

#[derive(Debug)]
pub(crate) enum Drawing {
    Paths(Vec<u8>),
    Turn(Arc<ImageData>, Rect, Transform2D),
    Dots(Vec<u8>),
    Bands(u32, f32, Vec<u8>),
}

impl Canvas<'_> {
    pub(crate) fn browser_draws(&self) -> bool {
        ENABLED.get() && self.recorded_commands().is_some()
    }

    pub(crate) fn drawing(&mut self, drawing: Drawing, area: Rect, opacity: f32) {
        let data = ImageData::drawing(drawing);
        self.draw_image(&data, area, area, CornerRadii::ZERO, opacity);
    }

    /// A closed area shaded in rows, or an open stroke shaded in columns.
    pub(crate) fn bands(
        &mut self,
        bounds: Rect,
        points: &[Point],
        stroke: f32,
        bands: impl ExactSizeIterator<Item = (f32, f32, Color)>,
    ) {
        let mut bytes = Vec::with_capacity(points.len() * 8 + bands.len() * 12);
        for point in points {
            bytes.extend(point.x.to_le_bytes());
            bytes.extend(point.y.to_le_bytes());
        }
        for (from, to, color) in bands {
            bytes.extend(from.to_le_bytes());
            bytes.extend(to.to_le_bytes());
            bytes.extend([color.b, color.g, color.r, color.a]);
        }
        self.drawing(
            Drawing::Bands(points.len() as u32, stroke, bytes),
            bounds,
            1.,
        );
    }

    /// The source stays resident when only its position, angle or opacity changes.
    pub(crate) fn turn(
        &mut self,
        source: &Arc<ImageData>,
        rect: Rect,
        way: Transform2D,
        opacity: f32,
    ) {
        let mut corners = [
            crate::Point::new(rect.x, rect.y),
            crate::Point::new(rect.right(), rect.y),
            crate::Point::new(rect.right(), rect.bottom()),
            crate::Point::new(rect.x, rect.bottom()),
        ];
        for point in &mut corners {
            *point = way.transform_point(*point);
        }
        let bounds = crate::scene::primitive::corners_bounds(&corners);
        self.drawing(Drawing::Turn(source.clone(), rect, way), bounds, opacity);
    }
}

/// Keep the original pixels through a turn. The caller invalidates this on content changes.
#[derive(Default)]
pub(crate) struct TurnLayer(std::cell::RefCell<Option<Source>>);
struct Source {
    bounds: Rect,
    scale: f32,
    theme: crate::Theme,
    font: u64,
    area: Rect,
    image: Arc<ImageData>,
}
impl TurnLayer {
    pub(crate) fn clear(&mut self) {
        *self.0.get_mut() = None;
    }
    pub(crate) fn paint(
        &self,
        c: &mut Canvas<'_>,
        bounds: Rect,
        way: Transform2D,
        opacity: f32,
        theme: &crate::Theme,
        draw: impl FnOnce(&mut Canvas<'_>),
    ) {
        if !c.browser_draws() {
            c.draw_layer(bounds, way, opacity, draw);
            return;
        }
        let scale = c.scale_factor();
        let font = crate::font::generation();
        let mut cache = self.0.borrow_mut();
        if !cache.as_ref().is_some_and(|s| {
            s.bounds == bounds && s.scale == scale && s.font == font && &s.theme == theme
        }) {
            let Some((pixels, area)) = crate::paint::render_layer(bounds, scale, draw) else {
                return;
            };
            let Some(image) = ImageData::new(pixels.width, pixels.height, pixels.data) else {
                return;
            };
            *cache = Some(Source {
                bounds,
                scale,
                theme: theme.clone(),
                font,
                area,
                image: Arc::new(image),
            });
        }
        if let Some(source) = cache.as_ref() {
            c.turn(&source.image, source.area, way, opacity);
        }
    }
}
