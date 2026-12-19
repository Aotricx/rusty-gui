use super::{Fill, FillRule, Path, Stroke, Transform2D, raster};
use crate::{
    Canvas, Color, CornerRadii, Pixmap, Point, Rect, Size,
    scene::{ImageData, ImagePrim},
};
use std::sync::Arc;

pub use crate::scene::TextRun as CanvasText;

/// A shared image mapped into a local rectangle.
#[derive(Clone, Debug)]
pub struct ImageInstance {
    /// Local destination rectangle.
    pub bounds: Rect,
    /// Source pixels.
    pub data: Arc<ImageData>,
}

#[derive(Debug)]
enum Draw {
    Fill(Path, Fill),
    Stroke(Path, Stroke),
    Text(CanvasText),
    Image(ImageInstance),
}

#[derive(Debug)]
struct Command {
    draw: Draw,
    transform: Transform2D,
    clips: Vec<[Point; 4]>,
}

fn corners(r: Rect) -> [Point; 4] {
    [
        Point::new(r.x, r.y),
        Point::new(r.right(), r.y),
        Point::new(r.right(), r.bottom()),
        Point::new(r.x, r.bottom()),
    ]
}

impl Command {
    fn render(&self, target: &mut Pixmap) {
        let map = self.transform;
        let clips = &self.clips;
        match &self.draw {
            Draw::Fill(p, f) => raster::render(target, p, *f, None, map, clips),
            Draw::Stroke(p, s) => {
                raster::render(target, p, Fill::new(s.color), Some(*s), map, clips)
            }
            Draw::Text(t) => {
                let [a, b, c, d, _, _] = map.0;
                if clips.is_empty() && a == 1. && d == 1. && b == 0. && c == 0. {
                    target.canvas().draw_text(
                        &t.text,
                        map.transform_point(t.origin),
                        t.font_size,
                        t.weight,
                        t.color,
                    );
                    return;
                }
                let rect = t.visual_bounds();
                if rect.is_empty() {
                    return;
                }
                let mut pixels = Pixmap::new(
                    rect.width.ceil() as u32,
                    rect.height.ceil() as u32,
                    target.scale_factor * map.stretch(),
                );
                let origin = Point::new(t.origin.x - rect.x, t.origin.y - rect.y);
                pixels
                    .canvas()
                    .draw_text(&t.text, origin, t.font_size, t.weight, t.color);
                self.blit(
                    target,
                    Rect::new(
                        rect.x,
                        rect.y,
                        pixels.width as f32 / pixels.scale_factor,
                        pixels.height as f32 / pixels.scale_factor,
                    ),
                    pixels.width,
                    pixels.height,
                    &pixels.data,
                );
            }
            Draw::Image(img) => self.blit(
                target,
                img.bounds,
                img.data.width(),
                img.data.height(),
                img.data.rgba(),
            ),
        }
    }

    fn blit(&self, target: &mut Pixmap, bounds: Rect, width: u32, height: u32, rgba: &[u8]) {
        if bounds.is_empty()
            || width == 0
            || height == 0
            || ImageData::byte_len(width, height) != Some(rgba.len())
        {
            return;
        }
        let Some(inv) = self.transform.inverse() else {
            return;
        };
        raster::scan(
            target,
            vec![corners(bounds).to_vec()],
            self.transform,
            &self.clips,
            FillRule::NonZero,
            |point| {
                let p = inv.transform_point(point);
                let x = (((p.x - bounds.x) / bounds.width * width as f32) as u32).min(width - 1);
                let y = (((p.y - bounds.y) / bounds.height * height as f32) as u32).min(height - 1);
                let i = (y as usize * width as usize + x as usize) * 4;
                Color::rgba(rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3])
            },
        );
    }
}

/// Records drawing commands in local logical coordinates.
#[derive(Debug)]
pub struct Frame {
    size: Size,
    scale_factor: f32,
    commands: Vec<Command>,
    transform: Transform2D,
    clips: Vec<[Point; 4]>,
}
impl Frame {
    /// Starts a transparent frame at the given display scale.
    pub fn new(size: Size, scale_factor: f32) -> Self {
        Self {
            size,
            scale_factor: scale_factor.clamp(1., 4.),
            commands: Vec::new(),
            transform: Transform2D::IDENTITY,
            clips: Vec::new(),
        }
    }
    /// Logical dimensions of the drawing surface.
    pub fn size(&self) -> Size {
        self.size
    }
    /// Physical pixels per logical pixel.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }
    fn push(&mut self, draw: Draw) {
        self.commands.push(Command {
            draw,
            transform: self.transform,
            clips: self.clips.clone(),
        });
    }
    /// Fills closed and implicitly closed contours.
    pub fn fill(&mut self, path: &Path, fill: Fill) {
        self.push(Draw::Fill(path.clone(), fill));
    }
    /// Strokes contours, preserving open ends.
    pub fn stroke(&mut self, path: &Path, stroke: Stroke) {
        self.push(Draw::Stroke(path.clone(), stroke));
    }
    /// Records a line of text at its top-left origin.
    pub fn text(&mut self, text: CanvasText) {
        self.push(Draw::Text(text));
    }
    /// Records a nearest-neighbor image.
    pub fn image(&mut self, image: ImageInstance) {
        self.push(Draw::Image(image));
    }
    /// Translates the local coordinate system.
    pub fn translate(&mut self, delta: Point) {
        self.transform = Transform2D::translate(delta.x, delta.y).then(self.transform);
    }
    /// Rotates the local coordinate system clockwise in radians.
    pub fn rotate(&mut self, radians: f32) {
        self.transform = Transform2D::rotate(radians).then(self.transform);
    }
    /// Uniformly scales local coordinates.
    pub fn scale(&mut self, factor: f32) {
        self.transform = Transform2D::scale(factor, factor).then(self.transform);
    }
    /// Applies an additional local transform for the duration of the closure.
    pub fn with_transform<R>(
        &mut self,
        transform: Transform2D,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let old = self.transform;
        self.transform = transform.then(old);
        let result = draw(self);
        self.transform = old;
        result
    }
    /// Intersects with a local rectangle, fixed in frame space at entry.
    pub fn with_clip<R>(&mut self, rect: Rect, draw: impl FnOnce(&mut Self) -> R) -> R {
        let mut points = corners(rect).map(|p| self.transform.transform_point(p));
        let [a, b, c, d, ..] = self.transform.0;
        if rect.is_empty() || self.transform.inverse().is_none() {
            points = [Point::ZERO; 4];
        } else if a * d < b * c {
            points.reverse();
        }
        self.clips.push(points);
        let result = self.with_transform(Transform2D::IDENTITY, draw);
        self.clips.pop();
        result
    }
    /// Freezes the recording and creates the reusable raster once.
    pub fn into_geometry(self) -> Geometry {
        let image = rasterize(&self.commands, self.size, self.scale_factor);
        Geometry {
            commands: self.commands,
            size: self.size,
            scale_factor: self.scale_factor,
            image,
        }
    }
}

fn rasterize(commands: &[Command], size: Size, scale_factor: f32) -> Arc<ImageData> {
    let width = (size.width * scale_factor).ceil() as u32;
    let height = (size.height * scale_factor).ceil() as u32;
    let Some(len) = ImageData::byte_len(width, height) else {
        return Arc::new(ImageData::from_solid(0, 0, Color::TRANSPARENT));
    };
    let mut data = Vec::new();
    if data.try_reserve_exact(len).is_err() {
        return Arc::new(ImageData::from_solid(0, 0, Color::TRANSPARENT));
    }
    data.resize(len, 0);
    let mut target = Pixmap {
        width,
        height,
        data,
        scale_factor,
    };
    if width > 0 && height > 0 {
        for cmd in commands {
            cmd.render(&mut target);
        }
    }
    Arc::new(
        ImageData::new(width, height, target.data)
            .unwrap_or_else(|| ImageData::from_solid(0, 0, Color::TRANSPARENT)),
    )
}

/// Immutable commands and their shared, transparent RGBA backing.
#[derive(Debug)]
pub struct Geometry {
    commands: Vec<Command>,
    size: Size,
    pub(super) scale_factor: f32,
    image: Arc<ImageData>,
}
impl Geometry {
    /// Shares the original backing without copying pixels.
    pub fn image(&self) -> Arc<ImageData> {
        self.image.clone()
    }
    /// Replays retained vectors at another display scale, reusing the original at the same scale.
    pub fn rasterize(&self, scale_factor: f32) -> Arc<ImageData> {
        let scale = scale_factor.clamp(1., 4.);
        if scale == self.scale_factor {
            self.image()
        } else {
            rasterize(&self.commands, self.size, scale)
        }
    }
    /// Creates a scene primitive at the requested logical origin.
    pub fn as_image(&self, origin: Point) -> ImagePrim {
        ImagePrim::new(
            Rect::from_origin_size(origin, self.size),
            CornerRadii::ZERO,
            1.,
            self.image(),
        )
    }
    /// Composites at the recording scale without clearing the destination.
    /// Adjacent identical pixels share a single pixel-aligned rectangle.
    pub fn paint(&self, canvas: &mut Canvas<'_>, origin: Point) {
        let w = self.image.width() as usize;
        if w == 0 {
            return;
        }
        let scale = self.scale_factor;
        let x0 = (origin.x * scale).round();
        let y0 = (origin.y * scale).round();
        canvas.push_clip(Rect::from_origin_size(origin, self.size));
        if canvas.is_recording() {
            // Scenes keep the cached raster as one shared texture on the same pixel grid.
            let h = self.image.height() as f32;
            let area = Rect::new(
                x0 / scale,
                y0 / scale,
                self.image.width() as f32 / scale,
                h / scale,
            );
            canvas.draw_shared_image(&self.image, area, area, CornerRadii::ZERO, 1.);
            canvas.pop_clip();
            return;
        }
        for (y, row) in self.image.rgba().chunks_exact(w * 4).enumerate() {
            let mut x = 0;
            while x < w {
                let start = x;
                let c = &row[x * 4..x * 4 + 4];
                x += 1;
                while x < w && &row[x * 4..x * 4 + 4] == c {
                    x += 1;
                }
                if c[3] != 0 {
                    canvas.fill_rect(
                        Rect::new(
                            (x0 + start as f32) / scale,
                            (y0 + y as f32) / scale,
                            (x - start) as f32 / scale,
                            1. / scale,
                        ),
                        Color::rgba(c[0], c[1], c[2], c[3]),
                    );
                }
            }
        }
        canvas.pop_clip();
    }
}
