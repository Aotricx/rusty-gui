//! Interactive HSB `ColorPicker` with shade area, hue slider, swatches, and hex input.

use super::{
    TextBox,
    icon::{IconName, square, symbol},
    tabs::{FOCUS, focus, target},
};
use crate::{
    AccessAction, AccessRole, AccessValue, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, Insets, Key, LayoutNode, MouseButton, Pixmap, Point, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole, scene::ImageData, widget::keyboard_action,
};
use std::{cell::RefCell, sync::Arc};

/// Converts sRGB to degrees of hue and unit saturation and brightness. Ignores alpha.
#[must_use]
pub fn rgb_to_hsb(color: Color) -> (f32, f32, f32) {
    let [r, g, b] = [color.r, color.g, color.b].map(|channel| f32::from(channel) / 255.);
    let value = r.max(g).max(b);
    let delta = value - r.min(g).min(b);
    if delta == 0. {
        return (0., 0., value);
    }
    let sector = if value == r {
        (g - b) / delta
    } else if value == g {
        2. + (b - r) / delta
    } else {
        4. + (r - g) / delta
    };
    (sector.rem_euclid(6.) * 60., delta / value, value)
}

/// Converts hue in degrees and unit saturation and brightness to opaque sRGB.
#[must_use]
pub fn hsb_to_rgb(hue: f32, saturation: f32, brightness: f32) -> Color {
    let h = hue.rem_euclid(360.) / 60.;
    let v = brightness.clamp(0., 1.);
    let chroma = saturation.clamp(0., 1.) * v;
    let x = chroma * (1. - (h % 2. - 1.).abs());
    let [r, g, b] = match h as u8 {
        0 => [chroma, x, 0.],
        1 => [x, chroma, 0.],
        2 => [0., chroma, x],
        3 => [0., x, chroma],
        4 => [x, 0., chroma],
        _ => [chroma, 0., x],
    }
    .map(|n| ((n + v - chroma) * 255.).round() as u8);
    Color::rgb(r, g, b)
}

/// Checks for exactly six ASCII hex digits, optionally preceded by a hash.
#[must_use]
pub fn is_valid_hex(text: &str) -> bool {
    let digits = text.strip_prefix('#').unwrap_or(text);
    digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Steps the hue slider one degree (ten with Shift), clamped to its endpoints.
#[must_use]
pub fn step_hue(hue: f32, key: Key, shift: bool) -> f32 {
    let step = if shift { 10. } else { 1. };
    match key {
        Key::Home => 0.,
        Key::End => 360.,
        Key::ArrowLeft | Key::ArrowDown => hue - step,
        Key::ArrowRight | Key::ArrowUp => hue + step,
        _ => hue,
    }
    .clamp(0., 360.)
}

/// Steps saturation horizontally or brightness vertically by 1% (10% with Shift).
/// Home and End move to the left and right edges at the current brightness.
#[must_use]
pub fn step_shade(s: f32, v: f32, key: Key, shift: bool) -> (f32, f32) {
    let step = if shift { 0.1 } else { 0.01 };
    let (s, v) = match key {
        Key::ArrowLeft => (s - step, v),
        Key::ArrowRight => (s + step, v),
        Key::ArrowUp => (s, v + step),
        Key::ArrowDown => (s, v - step),
        Key::Home => (0., v),
        Key::End => (1., v),
        _ => (s, v),
    };
    (s.clamp(0., 1.), v.clamp(0., 1.))
}

const COUNT: usize = 10;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Shade,
    Hue,
    Preset(usize),
    Hex,
}

/// Opaque sRGB color editor. Tab moves between shade, hue, presets and hex.
/// Invalid hex edits remain drafts until corrected or discarded on blur or Escape.
#[derive(Debug)]
pub struct ColorPicker {
    id: WidgetId,
    preview_id: WidgetId,
    report_id: WidgetId,
    background: Option<Color>,
    report: Rect,
    shade_id: WidgetId,
    hue_id: WidgetId,
    preset_ids: [WidgetId; COUNT],
    hue: f32,
    saturation: f32,
    brightness: f32,
    changed: bool,
    presets: [Color; COUNT],
    field: TextBox,
    label: Option<String>,
    shade: Rect,
    slider: Rect,
    dots: [Rect; COUNT],
    preview: Rect,
    part: Part,
    drag: Option<Part>,
    hover: Option<Part>,
    // Rasterized shade [0] and hue [1] gradients, reused until their key changes.
    gradients: RefCell<[Option<CachedGradient>; 2]>,
}
impl ColorPicker {
    /// Creates a picker with ten evenly spaced hues and an initial RGB value.
    #[must_use]
    pub fn new(value: Color) -> Self {
        let (hue, saturation, brightness) = rgb_to_hsb(value);
        Self {
            id: WidgetId::next(),
            preview_id: WidgetId::next(),
            report_id: WidgetId::next(),
            background: None,
            report: Rect::ZERO,
            shade_id: WidgetId::next(),
            hue_id: WidgetId::next(),
            preset_ids: std::array::from_fn(|_| WidgetId::next()),
            hue,
            saturation,
            brightness,
            changed: false,
            presets: std::array::from_fn(|i| hsb_to_rgb(360. * i as f32 / COUNT as f32, 0.75, 0.9)),
            field: TextBox::new()
                .with_label("Hex color")
                .with_value(value.to_hex()),
            label: None,
            shade: Rect::ZERO,
            slider: Rect::ZERO,
            dots: [Rect::ZERO; COUNT],
            preview: Rect::ZERO,
            part: Part::Shade,
            drag: None,
            hover: None,
            gradients: RefCell::new([None, None]),
        }
    }
    /// Sets the accessible name of the picker, normally its visible heading (`"Accent color"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Preview the selected text color against this opaque background and show the
    /// normal and large text contrast result. Alpha is ignored on both colors.
    #[must_use]
    pub fn with_contrast_against(mut self, background: Color) -> Self {
        self.set_contrast_against(Some(background));
        self
    }
    /// Replace the background or pass None to hide the preview.
    pub fn set_contrast_against(&mut self, background: Option<Color>) {
        self.background = background.map(|c| Color::rgb(c.r, c.g, c.b));
    }
    /// Unrounded contrast of the current valid color against the optional background.
    #[must_use]
    pub fn contrast_ratio(&self) -> Option<f32> {
        self.background.map(|c| self.value().contrast_ratio(c))
    }
    fn report_height(&self, ctx: &UiContext<'_>) -> f32 {
        if self.background.is_some() {
            ctx.theme
                .control_heights
                .touch
                .max(crate::font::line_height(ctx.theme.type_scale.copy) * 3.)
                + ctx.theme.spacing.s4
        } else {
            0.
        }
    }
    fn result(&self) -> String {
        let Some(ratio) = self.contrast_ratio() else {
            return String::new();
        };
        let message = if ratio >= 4.5 {
            "Passes for text"
        } else if ratio >= 3. {
            "Large text only"
        } else {
            "Low contrast"
        };
        // Do not round a near miss up to the threshold.
        let rounded = (ratio * 100.).round() / 100.;
        let display = if [3., 4.5].iter().any(|&cut| rounded >= cut && ratio < cut) {
            rounded - 0.01
        } else {
            rounded
        };
        format!("{display:.2}:1  ·  {message}")
    }
    /// Current opaque color.
    #[must_use]
    pub fn value(&self) -> Color {
        hsb_to_rgb(self.hue, self.saturation, self.brightness)
    }
    /// Current value as lowercase six-digit RGB with a leading hash.
    #[must_use]
    pub fn hex(&self) -> String {
        self.value().to_hex()
    }
    /// Returns and resets the changed flag. Only RGB changes are reported.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Replaces the selected RGB value and discards any unfinished edit.
    pub fn set_value(&mut self, value: Color) {
        self.assign(value);
        self.sync();
    }
    /// Applies a valid RGB string. Invalid strings leave the selection unchanged.
    pub fn set_hex(&mut self, text: &str) -> bool {
        if !is_valid_hex(text) {
            return false;
        }
        let Some(value) = Color::from_hex(text) else {
            return false;
        };
        self.set_value(value);
        true
    }
    /// Colors available in the preset grid.
    #[must_use]
    pub fn presets(&self) -> &[Color; COUNT] {
        &self.presets
    }
    /// Saturation and brightness area.
    #[must_use]
    pub fn shade_bounds(&self) -> Rect {
        self.shade
    }
    /// Full hue slider pointer target.
    #[must_use]
    pub fn hue_bounds(&self) -> Rect {
        self.slider
    }
    /// Preset hit target, or an empty rectangle for an invalid index.
    #[must_use]
    pub fn preset_bounds(&self, i: usize) -> Rect {
        self.dots.get(i).copied().unwrap_or(Rect::ZERO)
    }
    /// Editable hex field target.
    #[must_use]
    pub fn hex_bounds(&self) -> Rect {
        self.field.bounds()
    }
    fn assign(&mut self, value: Color) {
        let (h, s, v) = rgb_to_hsb(value);
        self.update(if s == 0. { self.hue } else { h }, s, v);
    }
    fn update(&mut self, h: f32, s: f32, v: f32) {
        let old = self.value();
        (self.hue, self.saturation, self.brightness) = (h, s, v);
        self.changed |= self.value() != old;
    }
    fn sync(&mut self) {
        self.field.set_error(false);
        let hex = self.hex();
        if self.field.value() != hex {
            self.field.set_value(hex);
        }
    }
    fn edit(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.field.handle_event(e, &self.child(ctx));
        if response.handled
            && matches!(
                e,
                Event::TextInput(_)
                    | Event::Ime(crate::ImeEvent::Commit { .. })
                    | Event::KeyDown { .. }
            )
        {
            let valid = is_valid_hex(self.field.value());
            self.field.set_error(!valid);
            if valid {
                if let Some(value) = Color::from_hex(self.field.value()) {
                    self.assign(value);
                }
            }
        }
        response
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: (ctx.is_focused(self.id) && self.part == Part::Hex).then_some(self.field.id()),
            ..*ctx
        }
    }
    fn hit(&self, p: Point) -> Option<Part> {
        if self.shade.contains(p) {
            Some(Part::Shade)
        } else if self.slider.contains(p) {
            Some(Part::Hue)
        } else if self.field.bounds().contains(p) {
            Some(Part::Hex)
        } else {
            self.dots
                .iter()
                .position(|r| r.contains(p))
                .map(Part::Preset)
        }
    }
    fn slide(&mut self, p: Point) {
        let fraction =
            |v: f32, start: f32, len: f32| ((v - start) / len.max(f32::EPSILON)).clamp(0., 1.);
        match self.drag {
            Some(Part::Shade) => {
                let r = self.shade;
                self.update(
                    self.hue,
                    fraction(p.x, r.x, r.width),
                    1. - fraction(p.y, r.y, r.height),
                );
            }
            Some(Part::Hue) => self.update(
                360. * fraction(p.x, self.slider.x, self.slider.width),
                self.saturation,
                self.brightness,
            ),
            _ => return,
        }
        self.sync();
    }
    fn tab(&mut self, reverse: bool) -> EventResponse {
        self.drag = None;
        self.sync();
        let preset = Part::Preset(
            self.presets
                .iter()
                .position(|p| *p == self.value())
                .unwrap_or(0),
        );
        self.part = match (self.part, reverse) {
            (Part::Shade, false) | (Part::Preset(_), true) => Part::Hue,
            (Part::Hue, false) | (Part::Hex, true) => preset,
            (Part::Hue, true) => Part::Shade,
            (Part::Preset(_), false) => {
                self.field.select_all();
                Part::Hex
            }
            _ => return EventResponse::IGNORED,
        };
        EventResponse::HANDLED_REPAINT
    }
    fn key(&mut self, key: Key, shift: bool) -> EventResponse {
        if key == Key::Tab {
            return self.tab(shift);
        }
        if key == Key::Escape {
            self.drag = None;
            self.sync();
            self.part = Part::Shade;
            return EventResponse::HANDLED_REPAINT;
        }
        if let Part::Preset(i) = self.part {
            let last = COUNT - 1;
            match key {
                Key::ArrowLeft | Key::ArrowUp => self.part = Part::Preset((i + last) % COUNT),
                Key::ArrowRight | Key::ArrowDown => self.part = Part::Preset((i + 1) % COUNT),
                Key::Home => self.part = Part::Preset(0),
                Key::End => self.part = Part::Preset(last),
                Key::Enter | Key::Character(' ') => self.set_value(self.presets[i]),
                _ => return EventResponse::IGNORED,
            }
        } else if matches!(
            key,
            Key::Home | Key::End | Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
        ) {
            if self.part == Part::Hue {
                self.update(
                    step_hue(self.hue, key, shift),
                    self.saturation,
                    self.brightness,
                );
            } else {
                let (s, v) = step_shade(self.saturation, self.brightness, key, shift);
                self.update(self.hue, s, v);
            }
            self.sync();
        } else {
            return EventResponse::IGNORED;
        }
        EventResponse::HANDLED_REPAINT
    }
    fn grid(width: f32, ctx: &UiContext<'_>) -> (usize, f32, f32) {
        let gap = if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s1
        };
        let side = target(ctx);
        let columns = (((width + gap) / (side + gap)).floor() as usize).clamp(1, COUNT);
        let rows = COUNT.div_ceil(columns);
        let columns = COUNT.div_ceil(rows);
        (columns, gap, (side + gap) * rows as f32 - gap)
    }
}

/// A rasterized gradient and the key it was built for.
type CachedGradient = (GradientKey, Arc<ImageData>);

/// Inputs that fully determine a rasterized gradient image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GradientKey {
    hue: Option<u32>,
    width: u32,
    height: u32,
    scale: u32,
    radius: u32,
}

impl ColorPicker {
    // Rasterize each gradient once onto its physical pixel grid and draw it as one image, so a
    // recorded scene holds a single textured quad instead of one quad per pixel column/row.
    fn draw_gradient(
        &self,
        c: &mut Canvas<'_>,
        slot: usize,
        r: Rect,
        hue: Option<f32>,
        ctx: &UiContext<'_>,
    ) {
        let scale = ctx.scale_factor.max(1.);
        let width = (r.width * scale).round().max(0.) as u32;
        let height = (r.height * scale).round().max(0.) as u32;
        let Some(len) = ImageData::byte_len(width, height).filter(|&n| n > 0) else {
            return;
        };
        let key = GradientKey {
            hue: hue.map(f32::to_bits),
            width,
            height,
            scale: scale.to_bits(),
            radius: ctx.theme.radii.md.to_bits(),
        };
        let cached = self
            .gradients
            .borrow()
            .get(slot)
            .and_then(|entry| entry.as_ref())
            .filter(|(k, _)| *k == key)
            .map(|(_, image)| Arc::clone(image));
        let image = match cached {
            Some(image) => image,
            None => {
                let mut layer = Pixmap {
                    width,
                    height,
                    scale_factor: scale,
                    data: vec![0; len],
                };
                let local = Rect::new(0., 0., width as f32 / scale, height as f32 / scale);
                gradient(&mut layer, local, hue, ctx);
                let Some(image) = ImageData::new(width, height, layer.data).map(Arc::new) else {
                    return;
                };
                if let Some(entry) = self.gradients.borrow_mut().get_mut(slot) {
                    *entry = Some((key, Arc::clone(&image)));
                }
                image
            }
        };
        let area = Rect::new(
            (r.x * scale).round() / scale,
            (r.y * scale).round() / scale,
            width as f32 / scale,
            height as f32 / scale,
        );
        c.draw_shared_image(&image, area, area, CornerRadii::ZERO, 1.);
    }
}

// Snap adjacent samples to physical pixel boundaries to avoid alpha seams.
// HSB at a fixed hue is linear in brightness and in saturation in sRGB.
fn gradient(layer: &mut Pixmap, r: Rect, hue: Option<f32>, ctx: &UiContext<'_>) {
    let scale = ctx.scale_factor.max(1.);
    let radii = CornerRadii::all(ctx.theme.radii.md);
    let radius = (ctx.theme.radii.md * scale).ceil() as usize;
    let width = layer.width as usize;
    let height = layer.height as usize;
    let x0 = (r.x * scale).round();
    let y0 = (r.y * scale).round();
    let step = scale.floor() as usize;
    // Use the canvas SDF for the endcaps. Interior samples need only a solid fill.
    let mut x = 0;
    while x < width {
        let edge = x < radius || x + step + radius >= width;
        let dx = if edge { 1 } else { step };
        let u = x as f32 / width.saturating_sub(1).max(1) as f32;
        let mut y = 0;
        while y < height {
            let dy = if hue.is_none() {
                height
            } else if edge {
                1
            } else {
                step.min(height - y)
            };
            let color = if let Some(h) = hue {
                let v = 1. - y as f32 / height.saturating_sub(step).max(1) as f32;
                hsb_to_rgb(h, u, v)
            } else {
                hsb_to_rgb(360. * u, 1., 1.)
            };
            let sample = Rect::new(
                (x0 + x as f32) / scale,
                (y0 + y as f32) / scale,
                dx as f32 / scale,
                dy as f32 / scale,
            );
            if edge {
                let mut c = layer.canvas();
                c.push_clip(sample);
                c.fill_rounded_rect(r, radii, color);
                c.pop_clip();
            } else {
                // Interior samples are opaque and land on exact pixels. Going through
                // the general shape painter for every sample stalls a hue drag.
                for row in y..y + dy {
                    let start = (row * width + x) * 4;
                    for pixel in layer.data[start..start + dx * 4].chunks_exact_mut(4) {
                        pixel.copy_from_slice(&[color.r, color.g, color.b, color.a]);
                    }
                }
            }
            y += dy;
        }
        x += dx;
    }
}

fn marker(c: &mut Canvas<'_>, center: Point, value: Color, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    let d = t.spacing.s4;
    let r = Rect::new(center.x - d * 0.5, center.y - d * 0.5, d, d);
    let radii = CornerRadii::all(t.radii.pill);
    let w = t.focus_width;
    let p = &t.palette;
    c.fill_rounded_rect(r, radii, p.bg);
    c.fill_rounded_rect(r.inset(Insets::all(w)), radii.inner(w), p.text);
    c.fill_rounded_rect(r.inset(Insets::all(2. * w)), radii.inner(2. * w), value);
}

impl Widget for ColorPicker {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let width = (s.s8 * 10.).clamp(c.min_width, c.max_width);
        let (_, _, grid) = Self::grid(width, ctx);
        c.constrain(Size::new(
            width,
            s.s8 * 4.
                + target(ctx)
                + grid
                + ctx.control_height()
                + 3. * s.touch_gap
                + self.report_height(ctx),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let gap = ctx.theme.spacing.touch_gap;
        let side = target(ctx);
        let (cols, between, grid) = Self::grid(r.width, ctx);
        let h = ctx.control_height();
        let extra = self.report_height(ctx);
        self.preview = Rect::new(r.x, r.bottom() - h - extra, h, h);
        self.report = Rect::new(
            r.x,
            self.preview.bottom() + ctx.theme.spacing.s4,
            r.width,
            (extra - ctx.theme.spacing.s4).max(0.),
        );
        let hex = Rect::new(
            self.preview.right() + gap,
            self.preview.y,
            r.width - h - gap,
            h,
        );
        let y = self.preview.y - grid - gap;
        self.slider = Rect::new(r.x, y - gap - side, r.width, side);
        self.shade = Rect::new(r.x, r.y, r.width, self.slider.y - gap - r.y);
        let mut children = vec![
            LayoutNode::new(
                self.shade_id,
                "Saturation and brightness",
                WidgetRole::Control,
                self.shade,
            )
            .with_semantics(
                Semantics::new(AccessRole::Slider)
                    .named("Saturation and brightness")
                    .with_value(AccessValue::Number {
                        now: f64::from(self.saturation * 100.),
                        min: 0.,
                        max: 100.,
                        step: 1.,
                        text: Some(format!(
                            "Saturation {:.0}%, brightness {:.0}%",
                            self.saturation * 100.,
                            self.brightness * 100.
                        )),
                    }),
            )
            .with_interactive(true),
            LayoutNode::new(self.hue_id, "Hue", WidgetRole::Control, self.slider)
                .with_semantics(Semantics::new(AccessRole::Slider).named("Hue").with_range(
                    // Said aloud, so no fractions.
                    f64::from(self.hue.round()),
                    0.,
                    360.,
                    1.,
                ))
                .with_interactive(true),
        ];
        for (i, dot) in self.dots.iter_mut().enumerate() {
            let pitch = if cols > 1 {
                (r.width - side) / (cols - 1) as f32
            } else {
                0.
            };
            *dot = Rect::new(
                r.x + (i % cols) as f32 * pitch,
                y + (i / cols) as f32 * (side + between),
                side,
                side,
            );
            children.push(
                LayoutNode::new(
                    self.preset_ids[i],
                    self.presets[i].to_hex(),
                    WidgetRole::Control,
                    *dot,
                )
                .with_semantics(
                    Semantics::new(AccessRole::Button)
                        .named(format!("Preset {}", self.presets[i].to_hex())),
                )
                .with_interactive(true),
            );
        }
        children.push(LayoutNode::new(
            self.preview_id,
            self.hex(),
            WidgetRole::Surface,
            self.preview,
        ));
        children.push(self.field.layout(hex, &self.child(ctx)));
        if let Some(bg) = self.background {
            let message = format!("Contrast on {}, {}", bg.to_hex(), self.result());
            children.push(
                LayoutNode::new(self.report_id, "Contrast", WidgetRole::Surface, self.report)
                    .with_semantics(
                        Semantics::new(AccessRole::Status)
                            .named(message)
                            .live(crate::LivePoliteness::Polite),
                    ),
            );
        }
        let name = self.label.as_deref().unwrap_or("Choose color");
        LayoutNode::new(self.id, "Color picker", WidgetRole::Control, r)
            .with_semantics(Semantics::new(AccessRole::Button).named(name))
            .with_interactive(true)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let radius = CornerRadii::all(t.radii.md);
        let focused = ctx.is_focus_visible(self.id);
        let value = self.value();
        let handle = |r: Rect, u: f32, v: f32| {
            let inner = r.inset(Insets::all(s.s4 * 0.5));
            Point::new(
                (r.x + u * r.width).clamp(inner.x, inner.right()),
                (r.y + v * r.height).clamp(inner.y, inner.bottom()),
            )
        };
        self.draw_gradient(c, 0, self.shade, Some(self.hue), ctx);
        let rail = s.s4.min(self.slider.height);
        let bar = Rect::new(
            self.slider.x,
            self.slider.center().y - rail * 0.5,
            self.slider.width,
            rail,
        );
        self.draw_gradient(c, 1, bar, None, ctx);
        for (part, r) in [(Part::Shade, self.shade), (Part::Hue, bar)] {
            if self.hover == Some(part) || self.drag == Some(part) {
                c.stroke_rounded_rect(r, radius, t.focus_width * 0.5, p.text);
            }
            if focused && self.part == part {
                focus(c, r, radius, ctx);
            }
        }
        marker(
            c,
            handle(self.shade, self.saturation, 1. - self.brightness),
            value,
            ctx,
        );
        marker(
            c,
            handle(self.slider, self.hue / 360., 0.5),
            hsb_to_rgb(self.hue, 1., 1.),
            ctx,
        );
        for (i, &r) in self.dots.iter().enumerate() {
            let part = Part::Preset(i);
            let dot = square(r, t.control_heights.xs);
            let radii = CornerRadii::all(t.radii.pill);
            let pad = s.s0_5;
            let color = self.presets[i];
            if self.hover == Some(part) || self.drag == Some(part) {
                c.stroke_rounded_rect(
                    dot,
                    radii,
                    if self.drag == Some(part) {
                        t.focus_width
                    } else {
                        t.focus_width * 0.5
                    },
                    p.text,
                );
            }
            c.fill_rounded_rect(dot.inset(Insets::all(pad)), radii.inner(pad), color);
            if color == value {
                let ink = if p.text.contrast_ratio(color) > p.bg.contrast_ratio(color) {
                    p.text
                } else {
                    p.bg
                };
                symbol(c, square(dot, s.s4), IconName::Check, ink, ctx);
            }
            if focused && self.part == part {
                focus(c, dot, radii, ctx);
            }
        }
        c.fill_rounded_rect(self.preview, radius, p.border);
        let pad = t.focus_width * 0.5;
        c.fill_rounded_rect(
            self.preview.inset(Insets::all(pad)),
            radius.inner(pad),
            value,
        );
        self.field.paint(c, &self.child(ctx));
        if let Some(bg) = self.background {
            let r = self.report;
            let side = t.control_heights.touch;
            let sample = Rect::new(r.x, r.center().y - side * 0.5, side + s.s4, side);
            c.fill_rounded_rect(sample, radius, bg);
            c.stroke_rounded_rect(sample, radius, t.focus_width * 0.5, p.border);
            super::label(c, sample, "Aa", t.type_scale.display, value, true);
            let left = sample.right() + s.s3;
            let line = |i: f32| {
                Rect::new(
                    left,
                    r.y + i * r.height / 3.,
                    (r.right() - left).max(0.),
                    r.height / 3.,
                )
            };
            let result = self.result();
            if let Some((number, meaning)) = result.split_once("  ·  ") {
                super::label(c, line(0.), number, t.type_scale.copy, p.text, false);
                super::label(c, line(1.), meaning, t.type_scale.label, p.text, false);
            }
            super::label(
                c,
                line(2.),
                &format!("On {}", bg.to_hex()),
                t.type_scale.label,
                p.muted,
                false,
            );
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.field.ime_cursor_rect(&self.child(ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let (part, forward, back) = if target == self.shade_id {
            (Part::Shade, Key::ArrowRight, Key::ArrowLeft)
        } else if target == self.hue_id {
            (Part::Hue, Key::ArrowUp, Key::ArrowDown)
        } else if let Some(i) = self.preset_ids.iter().position(|&id| id == target) {
            if !matches!(action, AccessAction::Focus) {
                // Press reaches the swatch through the host's click.
                return EventResponse::IGNORED;
            }
            self.sync();
            self.part = Part::Preset(i);
            return FOCUS;
        } else if target == self.field.id() {
            self.part = Part::Hex;
            if let AccessAction::SetValueText(text) = action {
                if self.set_hex(text) {
                    return FOCUS;
                }
                return EventResponse::IGNORED;
            }
            return match action {
                AccessAction::Press | AccessAction::Focus => FOCUS,
                AccessAction::SetSelectedText(_) | AccessAction::SetTextSelection(_) => {
                    let focused = UiContext {
                        focused: Some(target),
                        ..*ctx
                    };
                    self.field
                        .handle_accessibility_action(target, action, &focused)
                }
                _ => EventResponse::IGNORED,
            };
        } else {
            let response = keyboard_action(self, target, action, ctx);
            // Unhandled, the host would click the middle of the picker and change the color.
            if target == self.id && matches!(action, AccessAction::Press) && !response.handled {
                return FOCUS;
            }
            return response;
        };
        self.sync();
        self.part = part;
        match *action {
            AccessAction::Focus => return FOCUS,
            AccessAction::Increment => return self.key(forward, false),
            AccessAction::Decrement => return self.key(back, false),
            AccessAction::SetValueNumber(v) if v.is_finite() => {
                let v = v as f32;
                if part == Part::Hue {
                    self.update(v.clamp(0., 360.), self.saturation, self.brightness);
                } else {
                    self.update(self.hue, (v / 100.).clamp(0., 1.), self.brightness);
                }
                self.sync();
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::FocusLost => {
                self.drag = None;
                self.hover = None;
                self.sync();
                self.part = Part::Shade;
                self.field.handle_event(e, &self.child(ctx))
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.drag = None;
                self.hover = self.hit(pos);
                let Some(part) = self.hover else {
                    self.sync();
                    return EventResponse {
                        release_focus: ctx.is_focused(self.id),
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                };
                if self.part == Part::Hex && part != Part::Hex {
                    self.sync();
                }
                self.part = part;
                if part == Part::Hex {
                    return self.edit(e, ctx);
                }
                self.drag = Some(part);
                self.slide(pos);
                FOCUS
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(pos);
                if self.drag.is_some() {
                    self.slide(pos);
                    return EventResponse::HANDLED_REPAINT;
                }
                self.edit(e, ctx).merge(EventResponse {
                    needs_repaint: old != self.hover,
                    ..EventResponse::IGNORED
                })
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.drag.is_some() => {
                self.slide(pos);
                self.hover = self.hit(pos);
                if let Some(Part::Preset(i)) = self.drag.take() {
                    if self.hover == Some(Part::Preset(i)) {
                        self.set_value(self.presets[i]);
                    }
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                if self.part == Part::Hex && !matches!(key, Key::Escape | Key::Tab) {
                    if key == Key::Enter {
                        if !self.field.is_error() {
                            self.sync();
                            self.field.select_all();
                        }
                        return EventResponse::HANDLED_REPAINT;
                    }
                    return self.edit(e, ctx);
                }
                self.key(key, modifiers.shift)
            }
            _ if self.part == Part::Hex => self.edit(e, ctx),
            _ => EventResponse::IGNORED,
        }
    }
}
