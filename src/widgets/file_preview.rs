//! In-memory previews for a file browser, attachment panel or standalone viewer.
use super::{
    agent::common::{Chrome, Doc, Model, Shell, Stop, model_widget, text_width},
    icon::symbol,
    label, line_label,
};
use crate::{
    AccessAction, AccessRole, Badge, ButtonVariant, Canvas, CodeBlock, Constraints, Container,
    ContentFit, CornerRadii, Event, EventResponse, FontWeight, IconName, Insets, Key, LayoutNode,
    MarkdownView, MouseButton, Point, Rect, Scrollable, Semantics, Size, Text, UiContext, Widget,
    WidgetId, WidgetRole, font, image::ImageData, input::CursorIcon, markdown::Language,
};
use std::sync::Arc;

/// Decoded content supplied by the host. Creating a preview never reads a path.
#[derive(Clone, Debug)]
pub enum FileContent {
    /// Shared pixels. Multiple previews can reuse the same texture.
    Image(Arc<ImageData>),
    /// Selectable, wrapping plain text.
    Text(String),
    /// Formatted Markdown, with links and embedded code blocks.
    Markdown(String),
    /// Syntax-highlighted source with line numbers and a copy action.
    Code(Language, String),
    /// A file without a supported preview.
    Unknown,
}

enum View {
    Image(Box<Photo>),
    Text(Box<Scrollable<Container<Text>>>),
    Markdown(Box<MarkdownView>),
    Code(Box<CodeBlock>),
    Unavailable(&'static str),
}

impl View {
    fn child(&self) -> Option<&dyn Widget> {
        match self {
            Self::Image(w) => Some(w.as_ref()),
            Self::Text(w) => Some(w.as_ref()),
            Self::Markdown(w) => Some(w.as_ref()),
            Self::Code(w) => Some(w.as_ref()),
            Self::Unavailable(_) => None,
        }
    }
    fn child_mut(&mut self) -> Option<&mut dyn Widget> {
        match self {
            Self::Image(w) => Some(w.as_mut()),
            Self::Text(w) => Some(w.as_mut()),
            Self::Markdown(w) => Some(w.as_mut()),
            Self::Code(w) => Some(w.as_mut()),
            Self::Unavailable(_) => None,
        }
    }
}

/// A retained preview with a fixed filename and metadata header.
///
/// Use +, − and 0 to zoom or restore the fitted image. Drag, scroll or use the
/// arrows to pan. Links are emitted to the owner and never opened automatically.
pub struct FilePreview {
    id: WidgetId,
    name: String,
    detail: String,
    kind: Badge,
    show_kind: bool,
    view: View,
    title: Rect,
    metadata: Rect,
    body: Rect,
    tab_entry: bool,
}

impl FilePreview {
    /// Creates a viewer for one item. The detail is a human-readable string,
    /// for example a formatted size and modification date.
    #[must_use]
    pub fn new(name: impl Into<String>, detail: impl Into<String>, content: FileContent) -> Self {
        let detail = detail.into();
        let (kind, view) = match content {
            FileContent::Image(data) if !data.is_empty() => (
                format!("{} × {}", data.width(), data.height()),
                View::Image(Box::new(Photo::new(data))),
            ),
            FileContent::Text(s) if !s.is_empty() => (
                "Plain text".into(),
                View::Text(Box::new(Scrollable::new(Container::new(Text::new(s))))),
            ),
            FileContent::Markdown(s) if !s.is_empty() => (
                "Markdown".into(),
                View::Markdown(Box::new(MarkdownView::new(s))),
            ),
            FileContent::Code(lang, s) if !s.is_empty() => (
                "Source".into(),
                View::Code(Box::new(CodeBlock::new(lang, s).line_numbers(true))),
            ),
            FileContent::Unknown => ("File".into(), View::Unavailable("Preview unavailable")),
            _ => ("Empty".into(), View::Unavailable("Empty file")),
        };
        Self {
            id: WidgetId::next(),
            name: name.into(),
            detail,
            kind: Badge::new(kind),
            show_kind: false,
            view,
            title: Rect::ZERO,
            metadata: Rect::ZERO,
            body: Rect::ZERO,
            tab_entry: false,
        }
    }

    /// Lets a standalone viewer accept initial Tab focus. Leave off inside a focus manager.
    #[must_use]
    pub fn with_tab_entry(mut self, enabled: bool) -> Self {
        self.tab_entry = enabled;
        self
    }

    /// Current image magnification relative to fitting the entire image.
    #[must_use]
    pub fn image_zoom(&self) -> Option<f32> {
        match &self.view {
            View::Image(photo) => Some(photo.zoom),
            _ => None,
        }
    }

    /// Logical pixels from the document origin or, for images, the centered crop.
    #[must_use]
    pub fn scroll_offset(&self) -> Point {
        match &self.view {
            View::Image(v) => v.pan,
            View::Code(v) => v.scroll_offset(),
            View::Text(v) => Point::new(0., v.state().offset_y),
            View::Markdown(v) => Point::new(0., v.scroll_offset()),
            View::Unavailable(_) => Point::ZERO,
        }
    }

    /// Consumes the most recent Markdown link activation.
    pub fn take_activated_link(&mut self) -> Option<String> {
        if let View::Markdown(v) = &mut self.view {
            v.take_activated_link()
        } else {
            None
        }
    }

    /// Consumes the latest Markdown task index and its local checked state.
    pub fn take_toggled_task(&mut self) -> Option<(usize, bool)> {
        if let View::Markdown(v) = &mut self.view {
            v.take_toggled_task()
        } else {
            None
        }
    }

    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let focused = if ctx.is_focused(self.id) {
            self.view.child().map(Widget::id)
        } else {
            None
        };
        UiContext { focused, ..*ctx }
    }
}

impl Widget for FilePreview {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let side = ctx.theme.control_heights.md;
        c.constrain(Size::new(
            if c.max_width.is_finite() {
                c.max_width
            } else {
                side * 16.
            },
            side * 12.,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let content = r.inset(Insets::all(s.s2));
        let title_h = font::line_height(t.type_scale.copy_lg).ceil();
        let meta_h = font::line_height(t.type_scale.meta).ceil();
        let header_h = title_h + s.s1 + meta_h;
        let badge = self.kind.measure(Constraints::loose(content.size()), ctx);
        let full_name =
            font::measure_text(&self.name, t.type_scale.copy_lg, FontWeight::SemiBold).width;
        self.show_kind = content.width
            >= badge.width + s.s3 + full_name.max(text_width(&self.detail, t.type_scale.meta));
        let width = if self.show_kind {
            content.width - badge.width - s.s3
        } else {
            content.width
        };
        self.title = Rect::new(content.x, content.y, width, title_h);
        self.metadata = Rect::new(content.x, self.title.bottom() + s.s1, width, meta_h);
        if self.detail.is_empty() {
            self.title.y += (header_h - title_h) * 0.5;
        }
        let mut children = vec![
            LayoutNode::new(self.id.derived(1), &self.name, WidgetRole::Text, self.title)
                .with_contrast(p.text, p.surface, false),
        ];
        if !self.detail.is_empty() {
            children.push(
                LayoutNode::new(
                    self.id.derived(2),
                    &self.detail,
                    WidgetRole::Text,
                    self.metadata,
                )
                .with_contrast(p.muted, p.surface, false),
            );
        }
        if self.show_kind {
            children.push(self.kind.layout(
                Rect::new(
                    content.right() - badge.width,
                    content.y + (header_h - badge.height) * 0.5,
                    badge.width,
                    badge.height,
                ),
                ctx,
            ));
        }
        let top = self.metadata.bottom() + s.s3;
        self.body = Rect::new(content.x, top, content.width, content.bottom() - top);
        let mut area = self.body;
        let child = self.context(ctx);
        match &mut self.view {
            View::Text(w) => {
                // Scrollable draws its thumb over the content and reserves a wider hit strip.
                // Keep selectable text clear of both.
                w.child.spec.padding.right = if ctx.compact {
                    t.control_heights.touch
                } else {
                    t.control_heights.xs
                };
            }
            View::Image(v) => {
                let h = ctx.control_height();
                area = Rect::new(self.body.x, self.body.bottom() - h, self.body.width, h);
                v.frame = Rect::new(
                    self.body.x,
                    self.body.y,
                    self.body.width,
                    area.y - self.body.y - s.touch_gap,
                );
                v.constrain();
                children.push(
                    LayoutNode::new(self.id.derived(3), &self.name, WidgetRole::Surface, v.frame)
                        .with_semantics(
                            Semantics::new(AccessRole::Image)
                                .named(&self.name)
                                .described(format!(
                                    "{} by {} pixels",
                                    v.data.width(),
                                    v.data.height()
                                )),
                        ),
                );
            }
            View::Unavailable(reason) => children.push(
                LayoutNode::new(self.id.derived(3), *reason, WidgetRole::Text, self.body)
                    .with_contrast(p.text, p.surface_sunken, false),
            ),
            _ => {}
        }
        if let Some(w) = self.view.child_mut() {
            children.push(w.layout(area, &child));
        }
        LayoutNode::new(self.id, "File preview", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Document)
                    .named(&self.name)
                    .described(&self.detail),
            )
            .with_interactive(self.view.child().is_some())
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        line_label(
            c,
            self.title,
            &self.name,
            t.type_scale.copy_lg,
            FontWeight::SemiBold,
            p.text,
            false,
        );
        line_label(
            c,
            self.metadata,
            &self.detail,
            t.type_scale.meta,
            FontWeight::Regular,
            p.muted,
            false,
        );
        if self.show_kind {
            self.kind.paint(c, ctx);
        }
        let radii = CornerRadii::all(t.radii.lg);
        match &self.view {
            View::Image(v) => {
                c.fill_rounded_rect(v.frame, radii, p.surface_sunken);
                c.draw_shared_image(&v.data, v.mapping(), v.frame, radii, 1.);
            }
            View::Unavailable(reason) => {
                let b = self.body;
                c.fill_rounded_rect(b, radii, p.surface_sunken);
                let h = t.control_heights.xs;
                let y = b.center().y - (s.s8 + s.s2 + h) * 0.5;
                symbol(
                    c,
                    Rect::new(b.center().x - s.s8 * 0.5, y, s.s8, s.s8),
                    IconName::File,
                    p.muted,
                    ctx,
                );
                label(
                    c,
                    Rect::new(b.x, y + s.s8 + s.s2, b.width, h),
                    reason,
                    t.type_scale.copy,
                    p.text,
                    true,
                );
            }
            _ => {}
        }
        if let Some(w) = self.view.child() {
            w.paint(c, &self.context(ctx));
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let child = self.context(ctx);
        if let Event::KeyDown { key, modifiers, .. } = *e {
            if !ctx.is_focused(self.id) {
                return if self.tab_entry
                    && ctx.focused.is_none()
                    && key == Key::Tab
                    && self.view.child().is_some()
                {
                    EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    }
                } else {
                    EventResponse::IGNORED
                };
            }
            if let View::Text(w) = &mut self.view {
                if !modifiers.shift {
                    let state = w.state();
                    let step = ctx.control_height();
                    let delta = match key {
                        Key::PageUp => Some(-self.body.height),
                        Key::PageDown => Some(self.body.height),
                        Key::Home => Some(-state.offset_y),
                        Key::End => Some(state.max_offset_y()),
                        Key::ArrowUp => Some(-step),
                        Key::ArrowDown => Some(step),
                        _ => None,
                    };
                    if let Some(y) = delta {
                        return if w.scroll_by(0., y, &child).consumed_any() {
                            EventResponse::HANDLED_REPAINT
                        } else {
                            EventResponse::IGNORED
                        };
                    }
                }
                w.focus_content();
            }
        }
        self.view
            .child_mut()
            .map_or(EventResponse::IGNORED, |w| w.handle_event(e, &child))
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if id == self.id {
            return crate::widget::keyboard_action(self, id, a, ctx);
        }
        let child = self.context(ctx);
        self.view.child_mut().map_or(EventResponse::IGNORED, |w| {
            w.handle_accessibility_action(id, a, &child)
        })
    }
}

const OUT: u64 = 1;
const FIT: u64 = 2;
const IN: u64 = 3;
const MAX_ZOOM: f32 = 8.;
struct Photo {
    shell: Shell,
    data: Arc<ImageData>,
    frame: Rect,
    zoom: f32,
    pan: Point,
    drag: Option<Point>,
    // The standalone viewer caps fit at physical size.
    display: Option<f32>,
    actual: bool,
}
impl Photo {
    fn new(data: Arc<ImageData>) -> Self {
        let mut shell = Shell::new();
        shell.nav.focus_on(IN);
        Self {
            shell,
            data,
            frame: Rect::ZERO,
            zoom: 1.,
            pan: Point::ZERO,
            drag: None,
            display: None,
            actual: false,
        }
    }
    fn mapping(&self) -> Rect {
        let display = self.display.unwrap_or(1.);
        let fit = if self.display.is_some() {
            ContentFit::ScaleDown
        } else {
            ContentFit::Contain
        };
        let base = fit.bounds(
            Size::new(
                self.data.width() as f32 / display,
                self.data.height() as f32 / display,
            ),
            self.frame,
        );
        let w = base.width * self.zoom;
        let h = base.height * self.zoom;
        Rect::new(
            self.frame.center().x - w * 0.5 - self.pan.x,
            self.frame.center().y - h * 0.5 - self.pan.y,
            w,
            h,
        )
    }
    fn original_zoom(&self) -> f32 {
        let d = self.display.unwrap_or(1.);
        if self.frame.is_empty() {
            return 1.;
        }
        (self.data.width() as f32 / self.frame.width / d)
            .max(self.data.height() as f32 / self.frame.height / d)
            .max(1.)
    }
    fn constrain(&mut self) {
        let map = self.mapping();
        let x = (map.width - self.frame.width).max(0.) * 0.5;
        let y = (map.height - self.frame.height).max(0.) * 0.5;
        self.pan.x = self.pan.x.clamp(-x, x);
        self.pan.y = self.pan.y.clamp(-y, y);
    }
    fn move_by(&mut self, x: f32, y: f32) -> EventResponse {
        let old = self.pan;
        self.pan.x += x;
        self.pan.y += y;
        self.constrain();
        if self.pan == old {
            EventResponse::IGNORED
        } else {
            EventResponse::HANDLED_REPAINT
        }
    }
    // Hold the source pixel under a pinch or a double-click fixed, until an edge is reached.
    fn scale(&mut self, zoom: f32, at: Point) -> EventResponse {
        if !zoom.is_finite() {
            return EventResponse::IGNORED;
        }
        self.actual = false;
        let zoom = zoom.clamp(
            1.,
            if self.display.is_some() {
                MAX_ZOOM.max(self.original_zoom())
            } else {
                MAX_ZOOM
            },
        );
        let delta = zoom / self.zoom - 1.;
        self.zoom = zoom;
        self.pan.x += (self.pan.x + at.x - self.frame.center().x) * delta;
        self.pan.y += (self.pan.y + at.y - self.frame.center().y) * delta;
        self.constrain();
        EventResponse::HANDLED_REPAINT
    }
}
impl Model for Photo {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn build(&self, o: Point, width: f32, ctx: &UiContext<'_>) -> Doc {
        let mut d = Doc::new();
        let h = ctx.control_height();
        let s = ctx.theme.spacing;
        let fit = ctx.theme.control_heights.lg * 2.;
        let gap = s.touch_gap;
        let x = o.x + (width - 2. * h - fit - 2. * gap) * 0.5;
        let mut minus = Stop::new(OUT, Rect::new(x, o.y, h, h), "Zoom out")
            .chrome(Chrome::Icon(IconName::Minus))
            .arrow()
            .shortcut("-");
        minus.disabled = self.zoom <= 1.;
        d.stop(minus);
        let mut readout = Stop::new(FIT, Rect::new(x + h + gap, o.y, fit, h), "Fit image")
            .chrome(Chrome::Button(ButtonVariant::Secondary))
            .arrow()
            .shortcut("0");
        readout.text = if self.zoom == 1. {
            "Fit".into()
        } else {
            format!("{:.1}×", self.zoom)
        };
        d.stop(readout);
        let mut plus = Stop::new(IN, Rect::new(x + h + fit + 2. * gap, o.y, h, h), "Zoom in")
            .chrome(Chrome::Icon(IconName::Plus))
            .arrow()
            .shortcut("+");
        plus.disabled = self.zoom >= MAX_ZOOM;
        d.stop(plus);
        d.height = h;
        d
    }
    fn node_name(&self) -> &'static str {
        "Image zoom"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Toolbar)
            .named("Image zoom")
            .with_text_value(format!("{:.1}×", self.zoom))
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        let zoom = match key {
            OUT => self.zoom / 1.5,
            IN => self.zoom * 1.5,
            FIT => 1.,
            _ => return EventResponse::IGNORED,
        };
        self.scale(zoom, self.frame.center())
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let step = ctx.theme.spacing.s8;
        match *e {
            Event::Magnify { pos, delta } if self.frame.contains_half_open(pos) => {
                Some(self.scale(self.zoom * (1. + delta), pos))
            }
            Event::SmartMagnify { pos }
            | Event::MultiClick {
                pos,
                count: 2,
                button: MouseButton::Left,
                ..
            } if self.frame.contains_half_open(pos) => {
                self.drag = None;
                Some(self.scale(if self.zoom > 1. { 1. } else { 2. }, pos))
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.frame.contains_half_open(pos) => {
                self.drag = Some(pos);
                self.shell.nav.pressed = None;
                Some(EventResponse {
                    request_focus: true,
                    cursor: Some(CursorIcon::Grabbing),
                    ..EventResponse::HANDLED_REPAINT
                })
            }
            Event::PointerMove(pos) => {
                if let Some(old) = self.drag {
                    self.drag = Some(pos);
                    let mut r = self.move_by(old.x - pos.x, old.y - pos.y);
                    r.handled = true;
                    r.cursor = Some(CursorIcon::Grabbing);
                    return Some(r);
                }
                let mut r = self.shell.nav.handle(e, ctx, self.shell.id).0;
                if self.shell.nav.hover.is_some() {
                    r.cursor = Some(CursorIcon::Pointer);
                } else if self.zoom > 1. && self.frame.contains_half_open(pos) {
                    r.cursor = Some(CursorIcon::Grab);
                }
                Some(r)
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.drag.take().is_some() => Some(EventResponse::HANDLED_REPAINT),
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self.frame.contains_half_open(pos) => Some(self.move_by(delta_x, delta_y)),
            Event::KeyDown { key, .. } if ctx.is_focused(self.shell.id) => match key {
                Key::Character('+' | '=') => Some(self.activate(IN, ctx)),
                Key::Character('-') => Some(self.activate(OUT, ctx)),
                Key::Character('0') => Some(self.activate(FIT, ctx)),
                Key::ArrowLeft => Some(self.move_by(-step, 0.)),
                Key::ArrowRight => Some(self.move_by(step, 0.)),
                Key::ArrowUp => Some(self.move_by(0., -step)),
                Key::ArrowDown => Some(self.move_by(0., step)),
                Key::Escape => {
                    self.drag = None;
                    self.shell.nav.pressed = None;
                    None
                }
                _ => None,
            },
            Event::FocusLost => {
                self.drag = None;
                None
            }
            _ => None,
        }
    }
}
model_widget!(Photo);

/// Header-free image viewer. Click or press Enter to switch between fit and physical pixels.
pub struct ImageViewport {
    photo: Photo,
    alt: String,
    tap: Option<Point>,
}
impl ImageViewport {
    /// Shows decoded pixels at most at their original resolution until zoomed.
    pub fn new(pixels: Arc<ImageData>) -> Self {
        let mut photo = Photo::new(pixels);
        photo.display = Some(1.);
        Self {
            photo,
            alt: "Image".into(),
            tap: None,
        }
    }
    /// Sets the accessible name.
    #[must_use]
    pub fn with_alt(mut self, name: impl Into<String>) -> Self {
        self.alt = name.into();
        self
    }
    /// Returns to the complete centered picture.
    pub fn fit(&mut self) {
        self.photo.scale(1., self.photo.frame.center());
    }
    /// Switches to one source pixel per physical pixel. Further layouts track display scale.
    pub fn actual_pixels(&mut self, scale: f32) {
        self.photo.display = Some(valid_scale(scale));
        self.photo.zoom = self.photo.original_zoom();
        self.photo.actual = true;
        self.photo.constrain();
    }
    /// Switches zoom while preserving the clicked pixel wherever pan limits permit.
    pub fn toggle_at(&mut self, point: Point) {
        if self.zoom() > 1. {
            self.fit()
        } else {
            self.photo.scale(self.photo.original_zoom(), point);
            self.photo.actual = true;
        }
    }
    /// Magnification relative to fit.
    pub fn zoom(&self) -> f32 {
        self.photo.zoom
    }
    /// Pan from center in logical pixels.
    pub fn offset(&self) -> Point {
        self.photo.pan
    }
    /// Destination before clipping, in logical pixels.
    pub fn image_bounds(&self) -> Rect {
        self.photo.mapping()
    }
}
fn valid_scale(d: f32) -> f32 {
    if d.is_finite() && d > 0. { d } else { 1. }
}
impl Widget for ImageViewport {
    fn id(&self) -> WidgetId {
        self.photo.shell.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let d = valid_scale(ctx.scale_factor);
        c.constrain(Size::new(
            self.photo.data.width() as f32 / d,
            self.photo.data.height() as f32 / d,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.photo.frame = r;
        self.photo.display = Some(valid_scale(ctx.scale_factor));
        if self.photo.actual {
            self.actual_pixels(ctx.scale_factor);
        }
        self.photo.constrain();
        let state = if self.photo.actual {
            "Actual pixels".to_string()
        } else if self.zoom() == 1. {
            "Fit".to_string()
        } else {
            format!("{:.1}×", self.zoom())
        };
        LayoutNode::new(self.id(), &self.alt, WidgetRole::Control, r)
            .with_interactive(true)
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(&self.alt)
                    .with_text_value(state),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let radii = CornerRadii::all(t.radii.lg);
        c.draw_shared_image(
            &self.photo.data,
            self.image_bounds(),
            self.photo.frame,
            radii,
            1.,
        );
        if ctx.is_focus_visible(self.id()) {
            c.draw_focus_ring(
                self.photo.frame,
                radii,
                t.focus_width,
                t.focus_offset,
                t.palette.focus,
            );
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let near = |p: Point, q: Point| (p.x - q.x).hypot(p.y - q.y) < ctx.theme.spacing.s1;
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => self.tap = self.image_bounds().contains_half_open(pos).then_some(pos),
            Event::PointerMove(pos) if self.tap.is_some() => {
                if self.tap.is_some_and(|p| near(p, pos)) {
                    return EventResponse::HANDLED_REPAINT;
                }
                self.tap = None;
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.tap.take().is_some_and(|p| near(p, pos))
                    && self.photo.drag.take().is_some()
                    && self.photo.frame.contains_half_open(pos)
                {
                    self.toggle_at(pos);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } if ctx.is_focused(self.id()) => {
                self.toggle_at(self.photo.frame.center());
                return EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost
            | Event::Magnify { .. }
            | Event::SmartMagnify { .. }
            | Event::MultiClick { .. }
            | Event::KeyDown { .. } => self.tap = None,
            _ => {}
        }
        self.photo
            .pre_event(e, ctx)
            .unwrap_or(EventResponse::IGNORED)
    }
}
