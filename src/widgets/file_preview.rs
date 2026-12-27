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

/// How an image preview responds to frame and display scale changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ImageMode {
    /// Show the whole image at the largest size that fits.
    #[default]
    Fit,
    /// Fit without enlarging the original beyond one physical pixel per source pixel.
    ScaleDown,
    /// One display pixel per source pixel, even for a tiny image.
    ActualPixels,
    /// A positive, finite multiple of the size that fits the frame.
    Factor(f32),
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

    /// Change the image sizing policy. Returns false for non-images or invalid factors.
    pub fn set_image_mode(&mut self, mode: ImageMode) -> bool {
        let View::Image(photo) = &mut self.view else {
            return false;
        };
        photo.set_mode(mode)
    }
    /// Current sizing policy, if this preview shows an image.
    #[must_use]
    pub fn image_mode(&self) -> Option<ImageMode> {
        match &self.view {
            View::Image(photo) => Some(photo.mode),
            _ => None,
        }
    }
    /// Full destination in logical window coordinates, before clipping.
    #[must_use]
    pub fn image_rect(&self) -> Option<Rect> {
        match &self.view {
            View::Image(photo) if !photo.frame.is_empty() => Some(photo.mapping()),
            _ => None,
        }
    }
    /// Fit-relative button and keyboard stops. Fit is always included.
    /// Invalid stops are ignored. With no valid stops the default steps remain.
    #[must_use]
    pub fn with_image_steps(mut self, steps: impl IntoIterator<Item = f32>) -> Self {
        if let View::Image(photo) = &mut self.view {
            let mut steps: Vec<_> = steps.into_iter().filter(|s| Photo::valid(*s)).collect();
            if !steps.is_empty() {
                steps.push(1.);
                steps.sort_by(f32::total_cmp);
                steps.dedup();
            }
            photo.steps = steps;
        }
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
                v.device = ctx.scale_factor.max(f32::EPSILON);
                v.refresh();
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
const ACTUAL: u64 = 4;
const MAX_ZOOM: f32 = 8.;
struct Photo {
    shell: Shell,
    data: Arc<ImageData>,
    frame: Rect,
    zoom: f32,
    mode: ImageMode,
    device: f32,
    steps: Vec<f32>,
    pan: Point,
    drag: Option<Point>,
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
            mode: ImageMode::Fit,
            device: 1.,
            steps: Vec::new(),
            pan: Point::ZERO,
            drag: None,
        }
    }
    fn readout(&self) -> String {
        if self.zoom < 0.01 {
            "<0.01×".into()
        } else if self.zoom < 1. {
            format!("{:.2}×", self.zoom)
        } else {
            format!("{:.1}×", self.zoom)
        }
    }
    fn valid(factor: f32) -> bool {
        // Allow room for multiplication by a frame width and pinch ratios.
        (f32::EPSILON..=1. / f32::EPSILON).contains(&factor)
    }
    fn set_mode(&mut self, mode: ImageMode) -> bool {
        if matches!(mode, ImageMode::Factor(f) if !Self::valid(f)) {
            return false;
        }
        self.mode = mode;
        self.drag = None;
        self.pan = Point::ZERO;
        self.refresh();
        true
    }
    fn refresh(&mut self) {
        self.zoom = self.factor(self.mode);
        self.constrain();
    }
    fn factor(&self, mode: ImageMode) -> f32 {
        match mode {
            ImageMode::Fit => 1.,
            ImageMode::Factor(f) => f,
            ImageMode::ScaleDown => self.factor(ImageMode::ActualPixels).min(1.),
            ImageMode::ActualPixels if !self.frame.is_empty() && !self.data.is_empty() => {
                self.data.width() as f32 / self.device / self.base().width
            }
            ImageMode::ActualPixels => 1.,
        }
    }
    fn step(&self, up: bool) -> Option<f32> {
        if self.steps.is_empty() {
            let next = if up {
                if self.zoom < 1. {
                    (self.zoom * 1.5).min(1.)
                } else if self.zoom >= MAX_ZOOM {
                    return None;
                } else {
                    (self.zoom * 1.5).min(MAX_ZOOM)
                }
            } else if self.zoom <= 1. {
                return None;
            } else {
                (self.zoom / 1.5).max(1.)
            };
            Some(next)
        } else if up {
            self.steps
                .get(self.steps.partition_point(|s| *s <= self.zoom))
                .copied()
        } else {
            let n = self.steps.partition_point(|s| *s < self.zoom);
            n.checked_sub(1).map(|i| self.steps[i])
        }
    }
    fn base(&self) -> Rect {
        ContentFit::Contain.bounds(
            Size::new(self.data.width() as f32, self.data.height() as f32),
            self.frame,
        )
    }
    fn mapping(&self) -> Rect {
        if self.mode == ImageMode::ActualPixels
            || (self.mode == ImageMode::ScaleDown && self.zoom < 1.)
        {
            let w = self.data.width() as f32;
            let h = self.data.height() as f32;
            let center = self.frame.center();
            return Rect::new(
                ((center.x - self.pan.x) * self.device - w * 0.5).round() / self.device,
                ((center.y - self.pan.y) * self.device - h * 0.5).round() / self.device,
                w / self.device,
                h / self.device,
            );
        }
        let base = self.base();
        let w = base.width * self.zoom;
        let h = base.height * self.zoom;
        Rect::new(
            self.frame.center().x - w * 0.5 - self.pan.x,
            self.frame.center().y - h * 0.5 - self.pan.y,
            w,
            h,
        )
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
        let low = self.steps.first().copied().unwrap_or(1.).min(self.zoom);
        let high = self
            .steps
            .last()
            .copied()
            .unwrap_or(MAX_ZOOM)
            .max(self.zoom);
        let zoom = zoom.clamp(low, high);
        if zoom == self.zoom {
            return EventResponse::HANDLED_REPAINT;
        }
        self.zoom_at(
            if zoom == 1. {
                ImageMode::Fit
            } else {
                ImageMode::Factor(zoom)
            },
            at,
        )
    }
    fn zoom_at(&mut self, mode: ImageMode, at: Point) -> EventResponse {
        self.mode = mode;
        let zoom = self.factor(mode);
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
        let gap = s.touch_gap;
        let actual_width = h.max(text_width("1:1", ctx.theme.type_scale.copy) + s.s4);
        let fit = (ctx.theme.control_heights.lg * 2.)
            .min(width - 2. * h - actual_width - 3. * gap)
            .max(h);
        let x = o.x + (width - 2. * h - actual_width - fit - 3. * gap) * 0.5;
        let mut minus = Stop::new(OUT, Rect::new(x, o.y, h, h), "Zoom out")
            .chrome(Chrome::Icon(IconName::Minus))
            .arrow()
            .shortcut("-");
        minus.disabled = self.step(false).is_none();
        d.stop(minus);
        let mut readout = Stop::new(FIT, Rect::new(x + h + gap, o.y, fit, h), "Fit image")
            .chrome(Chrome::Button(ButtonVariant::Secondary))
            .arrow()
            .shortcut("0");
        readout.text = if self.zoom == 1. {
            "Fit".into()
        } else {
            self.readout()
        };
        d.stop(readout);
        let mut plus = Stop::new(IN, Rect::new(x + h + fit + 2. * gap, o.y, h, h), "Zoom in")
            .chrome(Chrome::Icon(IconName::Plus))
            .arrow()
            .shortcut("+");
        plus.disabled = self.step(true).is_none();
        d.stop(plus);
        let actual = Rect::new(x + 2. * h + fit + 3. * gap, o.y, actual_width, h);
        d.stop(
            Stop::new(ACTUAL, actual, "Actual pixels")
                .semantics(
                    Semantics::new(AccessRole::Button)
                        .pressed(self.mode == ImageMode::ActualPixels),
                )
                .labelled("1:1")
                .chrome(Chrome::Choice(self.mode == ImageMode::ActualPixels))
                .shortcut("1"),
        );
        d.height = h;
        d
    }
    fn node_name(&self) -> &'static str {
        "Image zoom"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Toolbar)
            .named("Image zoom")
            .with_text_value(self.readout())
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        match key {
            OUT | IN => self.step(key == IN).map_or(EventResponse::IGNORED, |zoom| {
                self.scale(zoom, self.frame.center())
            }),
            FIT | ACTUAL => {
                self.set_mode(if key == FIT {
                    ImageMode::Fit
                } else {
                    ImageMode::ActualPixels
                });
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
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
                Some(self.scale(if self.zoom != 1. { 1. } else { 2. }, pos))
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
                Key::Character('1') => Some(self.activate(ACTUAL, ctx)),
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
        photo.set_mode(ImageMode::ScaleDown);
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
    /// Current sizing policy, shared with file previews.
    pub fn mode(&self) -> ImageMode {
        self.photo.mode
    }
    /// Center on a new policy. Invalid factors leave the current mode unchanged.
    pub fn set_mode(&mut self, mode: ImageMode) -> bool {
        if !self.photo.set_mode(mode) {
            return false;
        }
        self.tap = None;
        true
    }
    /// Fit without enlarging small pictures.
    pub fn fit(&mut self) {
        self.set_mode(ImageMode::ScaleDown);
    }
    /// One source pixel per physical pixel. Layout tracks later display changes.
    pub fn actual_pixels(&mut self, scale: f32) {
        self.photo.device = valid_scale(scale);
        self.set_mode(ImageMode::ActualPixels);
    }
    /// Switch between fit and original pixels, anchoring the clicked pixel where possible.
    pub fn toggle_at(&mut self, point: Point) {
        if matches!(self.mode(), ImageMode::Fit | ImageMode::ScaleDown) {
            self.photo.zoom_at(ImageMode::ActualPixels, point);
        } else {
            self.fit();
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
        self.photo.device = valid_scale(ctx.scale_factor);
        self.photo.refresh();
        let state = match self.mode() {
            ImageMode::ActualPixels => "Actual pixels".to_string(),
            ImageMode::Fit | ImageMode::ScaleDown => "Fit".to_string(),
            ImageMode::Factor(_) => self.photo.readout(),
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
                key: Key::Character('0'),
                ..
            } if ctx.is_focused(self.id()) => {
                self.fit();
                return EventResponse::HANDLED_REPAINT;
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
