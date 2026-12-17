//! Image sizing and QR showcase. Run with `--snapshot <path.png> [--light]`.
use rusty_gui::{
    Canvas, Color, Constraints, Event, EventResponse, FontWeight, LayoutNode, Oklch, Point, Rect,
    Size, Theme, UiContext, Widget, WidgetId, WidgetRole, WindowConfig, font,
    image::{self, ImageData},
    platform::headless::HeadlessHost,
    png, run_window,
    widgets::{
        image::{ContentFit, Image},
        qr_code::QrCode,
    },
};
use std::sync::Arc;

// Original landscape artwork. The same composition makes cropping and stretch visible.
fn landscape(width: u32, height: u32, hue: f32) -> Vec<u8> {
    let mut out = Vec::new();
    let pigment = |l, c, h| Color::from_oklch(Oklch::new(l, c, h));
    let ridges = [
        (0.54, 0.12, 8., pigment(0.64, 0.09, hue + 10.)),
        (0.66, 0.08, 13., pigment(0.49, 0.09, hue)),
        (0.77, 0.12, 5., pigment(0.36, 0.08, hue - 10.)),
        (0.92, 0.09, 9., pigment(0.24, 0.06, hue - 20.)),
    ];
    let sky = pigment(0.61, 0.13, hue + 15.);
    let horizon = pigment(0.92, 0.10, 78.);
    let sun = pigment(0.99, 0.04, 90.);
    let aspect = width as f32 / height as f32;
    for j in 0..height {
        let y = (j as f32 + 0.5) / height as f32;
        let gradient = sky.mix(horizon, (y * 1.7).min(1.));
        for i in 0..width {
            let x = (i as f32 + 0.5) / width as f32;
            let distance = ((x - 0.61) * aspect).hypot(y - 0.36);
            let mut color = gradient.mix(sun, (0.48 - distance).max(0.) * 0.6);
            if distance < 0.156 {
                color = sun;
            }
            for (base, amplitude, frequency, ink) in ridges {
                let t = x * frequency + base * 25.;
                let line =
                    base + amplitude * (t.sin() + 0.25 * (2.7 * t).cos() + 0.09 * (6.1 * t).sin());
                color = color.mix(ink, ((y - line) * height as f32 + 0.5).clamp(0., 1.));
            }
            out.extend_from_slice(&[color.r, color.g, color.b, 255]);
        }
    }
    out
}
fn artwork(format: &str, w: u32, h: u32, hue: f32) -> Result<Arc<ImageData>, String> {
    let pixels = landscape(w, h, hue);
    let bytes = match format {
        "PPM" => {
            let mut data = format!("P6\n{w} {h}\n255\n").into_bytes();
            for p in pixels.chunks_exact(4) {
                data.extend_from_slice(&p[..3]);
            }
            data
        }
        "BMP" => {
            let mut data = vec![0; 54];
            data[..2].copy_from_slice(b"BM");
            for (offset, v) in [
                (2, 54 + w * h * 4),
                (10, 54),
                (14, 40),
                (18, w),
                (22, (-(h as i32)) as u32),
                (26, 1 | (32 << 16)),
            ] {
                data[offset..offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            for p in pixels.chunks_exact(4) {
                data.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
            }
            data
        }
        _ => png::encode_rgba(w, h, &pixels),
    };
    image::decode(&bytes)
        .map(Arc::new)
        .map_err(|e| e.to_string())
}
pub(crate) struct Gallery {
    id: WidgetId,
    bounds: Rect,
    images: Vec<Image>,
    qr: QrCode,
}
impl Gallery {
    pub(crate) fn new() -> Result<Self, String> {
        use ContentFit::*;
        let mut images = Vec::new();
        for (format, fit, w, h, hue) in [
            ("PNG", Contain, 600, 300, 246.),
            ("PPM", Cover, 600, 300, 320.),
            ("BMP", Fill, 600, 300, 190.),
            ("PNG", ScaleDown, 212, 106, 285.),
            ("BMP", None, 416, 208, 36.),
        ] {
            images.push(
                Image::new(artwork(format, w, h, hue)?)
                    .with_fit(fit)
                    .with_alt("Sunrise above mountain ridges"),
            );
        }
        Ok(Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            images,
            qr: QrCode::new("https://example.com").map_err(|e| e.to_string())?,
        })
    }
    fn slot(&self, i: usize, t: &Theme) -> Rect {
        let s = t.spacing;
        let top = self.bounds.y + t.control_heights.touch + s.s3;
        let width = (self.bounds.width - s.s5 * 2.).max(0.) / 3.;
        let row = (self.bounds.bottom() - top + s.s4).max(0.) / 2.;
        Rect::new(
            self.bounds.x + (i % 3) as f32 * (width + s.s5),
            top + (i / 3) as f32 * row,
            width,
            (row - s.s4 - t.control_heights.lg).max(0.),
        )
    }
}
impl Widget for Gallery {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let mut node = LayoutNode::new(self.id, "Image gallery", WidgetRole::Container, r);
        for i in 0..self.images.len() {
            let slot = self.slot(i, ctx.theme);
            node.children.push(self.images[i].layout(slot, ctx));
        }
        node.children
            .push(self.qr.layout(self.slot(5, ctx.theme), ctx));
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = t.palette;
        c.push_clip(self.bounds);
        c.draw_text(
            "Image gallery",
            Point::new(self.bounds.x, self.bounds.y),
            t.type_scale.display,
            FontWeight::SemiBold,
            p.text,
        );
        for image in &self.images {
            image.paint(c, ctx);
        }
        self.qr.paint(c, ctx);
        for (i, (name, format)) in [
            ("Contain", "PNG"),
            ("Cover", "PPM"),
            ("Fill", "BMP"),
            ("Scale down", "PNG"),
            ("None", "BMP"),
            ("QR code", "example.com"),
        ]
        .iter()
        .enumerate()
        {
            let slot = self.slot(i, t);
            let caption = Rect::new(slot.x, slot.bottom(), slot.width, t.control_heights.lg);
            c.push_clip(caption);
            let size = t.type_scale.copy_lg;
            let a = font::measure_text(name, size, FontWeight::SemiBold);
            let b = font::measure_text(format, t.type_scale.copy, FontWeight::Regular);
            c.draw_text(
                name,
                Point::new(slot.x, caption.center().y - a.height * 0.5),
                size,
                FontWeight::SemiBold,
                p.text,
            );
            if a.width + b.width + t.spacing.s2 <= slot.width {
                c.draw_text(
                    format,
                    Point::new(slot.right() - b.width, caption.center().y - b.height * 0.5),
                    t.type_scale.copy,
                    FontWeight::Regular,
                    p.muted,
                );
            }
            c.pop_clip();
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let t = if args.iter().any(|s| s == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (w, h) = (984, 600);
    let gallery = Gallery::new()?;
    if let Some(i) = args.iter().position(|s| s == "--snapshot") {
        let path = args.get(i + 1).ok_or("Missing snapshot path")?;
        let mut host = HeadlessHost::new(gallery, t, w, h, 2., false);
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("{findings:?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        Ok(())
    } else {
        run_window(WindowConfig::desktop("Image gallery", w, h, t), gallery)
    }
}
