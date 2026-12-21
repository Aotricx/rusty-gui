//! Container-relative, non-intercepting pointers and a frame viewer for computer-use sessions.
//! Only local UI events are produced. Frame delivery and session control belong to the host.
use super::{ContentFit, label};
use crate::{
    AccessActionKind, AccessRole, Animated, Canvas, Color, Constraints, CornerRadii, Easing, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Pace, Point, Rect, Semantics,
    Size, Theme, UiContext, Widget, WidgetId, WidgetRole, font,
    graphics::{Fill, GeometryCache, PathBuilder, Stroke},
    scene::ImageData,
};
use std::sync::Arc;

/// Pointer silhouettes. Each uses the same logical hotspot.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PointerStyle {
    /// A rounded scout with two eyes.
    #[default]
    Bot,
    /// A classic collaboration cursor.
    Arrow,
    /// A presentation dot with a soft halo.
    Laser,
}

fn normalized(p: Point) -> Point {
    let unit = |n: f32| if n.is_finite() { n.clamp(0., 1.) } else { 0.5 };
    Point::new(unit(p.x), unit(p.y))
}

fn project(r: Rect, p: Point) -> Point {
    Point::new(r.x + r.width * p.x, r.y + r.height * p.y)
}

/// Passive pointer overlay. Lay it out over a surface and paint it last. Positions
/// are fractions of that surface, so movement survives resizes and scale changes.
/// Merge the responses from [move_to](Self::move_to) and [click](Self::click)
/// into the host's event response and forward ticks until the pointer settles.
#[derive(Debug)]
pub struct AgentPointer {
    id: WidgetId,
    name: String,
    style: PointerStyle,
    bounds: Rect,
    position: Animated<Point>,
    pulse: Animated<f32>,
    contact: Point,
    shape: GeometryCache,
}

impl AgentPointer {
    /// Starts at the center. Pass an empty name to omit the badge.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            name: name.into(),
            bounds: Rect::ZERO,
            style: PointerStyle::Bot,
            shape: GeometryCache::new(),
            position: Animated::new(Point::new(0.5, 0.5), Pace::Normal, Easing::EaseOutCubic),
            pulse: Animated::new(1., Pace::Slow, Easing::EaseOutCubic),
            contact: Point::ZERO,
        }
    }
    /// Changes the visible and accessible pointer name.
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }
    /// Changes the marker without interrupting its movement.
    pub fn set_style(&mut self, style: PointerStyle) {
        self.style = style;
    }
    /// Current marker style.
    pub fn style(&self) -> PointerStyle {
        self.style
    }
    /// Current displayed fractions, measured from the top left.
    pub fn position(&self) -> Point {
        self.position.value()
    }
    /// Immediately places the pointer, for direct manipulation or keyboard input.
    pub fn set_position(&mut self, p: Point) {
        self.position.snap_to(normalized(p));
    }
    /// Glides from the displayed position to an incoming sample.
    #[must_use]
    pub fn move_to(&mut self, p: Point, theme: &Theme) -> EventResponse {
        let old = self.position();
        self.position.set_target(normalized(p), &theme.motion);
        self.response(old != self.position())
    }
    /// Marks a click at the current sample. The ring stays there during subsequent motion.
    #[must_use]
    pub fn click(&mut self, theme: &Theme) -> EventResponse {
        self.contact = self.position();
        self.pulse.snap_to(0.);
        self.pulse.set_target(1., &theme.motion);
        self.response(true)
    }
    fn response(&self, needs_repaint: bool) -> EventResponse {
        EventResponse {
            needs_repaint,
            request_tick: self.position.active() || self.pulse.active(),
            ..EventResponse::IGNORED
        }
    }
    fn marker(&self, t: &Theme) -> Rect {
        let b = self.bounds;
        let pt = project(b, self.position());
        let side = match self.style {
            PointerStyle::Bot => t.spacing.s8,
            PointerStyle::Arrow => t.spacing.s6,
            PointerStyle::Laser => t.spacing.s4,
        }
        .min(b.width)
        .min(b.height)
        .max(0.);
        let offset = if self.style == PointerStyle::Laser {
            side * 0.5
        } else {
            t.spacing.s0_5
        };
        Rect::new(
            (pt.x - offset).max(b.x).min(b.right() - side),
            (pt.y - offset).max(b.y).min(b.bottom() - side),
            side,
            side,
        )
    }
    /// Current name tag rectangle. The tag flips before reaching an edge and
    /// disappears when the remaining space cannot fit an ellipsis.
    pub fn label_bounds(&self, t: &Theme) -> Rect {
        if self.name.is_empty() || self.bounds.is_empty() {
            return Rect::ZERO;
        }
        let s = t.spacing;
        let b = self.bounds.inflate(-s.s1);
        let m = self.marker(t);
        let size = t.type_scale.label;
        let natural = font::measure_text(&self.name, size, FontWeight::Medium).width + 2. * s.s2;
        let h = t.control_heights.xs;
        let left = m.x - s.s1 - b.x;
        let right = b.right() - m.right() - s.s1;
        let w = natural.min(left.max(right));
        if w < 2. * s.s2 + font::measure_text("…", size, FontWeight::Medium).width || b.height < h
        {
            return Rect::ZERO;
        }
        let x = if right >= w {
            m.right() + s.s1
        } else {
            m.x - s.s1 - w
        };
        let y = if m.y - h - s.s1 >= b.y {
            m.y - h - s.s1
        } else {
            m.bottom() + s.s1
        };
        Rect::new(x, y.clamp(b.y, b.bottom() - h), w, h)
    }

    fn paint_marker(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.marker(t);
        if r.is_empty() {
            return;
        }
        if self.style == PointerStyle::Laser {
            c.fill_circle(r.center(), r.width, p.accent.with_alpha(0.2));
            c.fill_circle(r.center(), r.width * 0.5, p.accent_text);
            c.fill_circle(r.center(), r.width * 0.5 - t.border_width(), p.accent);
            return;
        }
        // The raster cache depends on shape, scale and ink, never position.
        let pack = |v: Color| u64::from(u32::from_be_bytes([v.r, v.g, v.b, v.a]));
        let ink = pack(p.accent) << 32 | pack(p.accent_text);
        let key = (
            r.size(),
            (ctx.scale_factor * 10.).round() as u32,
            ink,
            self.style as u64,
        );
        let geometry = self.shape.draw(key, |frame| {
            let at = |x: f32, y: f32| Point::new(x * r.width / 32., y * r.height / 32.);
            let mut path = PathBuilder::new();
            path.move_to(at(3., 5.));
            if self.style == PointerStyle::Bot {
                path.quad_to(at(2., 1.), at(6., 3.))
                    .line_to(at(23., 9.))
                    .cubic_to(at(35., 14.), at(30., 30.), at(18., 30.))
                    .quad_to(at(10., 30.), at(8., 22.));
            } else {
                path.line_to(at(28., 16.))
                    .line_to(at(17., 18.))
                    .line_to(at(11., 29.));
            }
            let outline = path.close().build();
            frame.stroke(&outline, Stroke::new(r.width / 8., p.accent_text));
            frame.fill(&outline, Fill::new(p.accent));
            if self.style == PointerStyle::Bot {
                for x in [15., 22.] {
                    let eye = PathBuilder::new()
                        .move_to(at(x, 16.))
                        .line_to(at(x, 21.))
                        .build();
                    frame.stroke(&eye, Stroke::new(r.width / 10., p.accent_text));
                }
            }
        });
        geometry.paint(c, Point::new(r.x, r.y));
    }
}

impl Widget for AgentPointer {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let side = ctx.theme.spacing.s8;
        c.constrain(Size::new(side, side))
    }
    fn layout(&mut self, b: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = b;
        if ctx.theme.motion.reduced {
            self.position.advance(0., &ctx.theme.motion);
            self.pulse.snap_to(1.);
        }
        let p = &ctx.theme.palette;
        LayoutNode::new(self.id, "AgentPointer", WidgetRole::Overlay, b)
            .with_passive()
            .with_semantics(
                Semantics::new(AccessRole::Image).named(format!("{} pointer", self.name)),
            )
            .with_contrast(p.accent_text, p.accent, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.bounds.is_empty() {
            return;
        }
        let t = ctx.theme;
        let p = &t.palette;
        c.push_clip(self.bounds);
        if self.pulse.active() && !t.motion.reduced {
            let phase = self.pulse.value();
            let pt = project(self.bounds, self.contact);
            let radius = t.spacing.s2 + phase * t.spacing.s6;
            c.stroke_rounded_rect(
                Rect::new(pt.x - radius, pt.y - radius, 2. * radius, 2. * radius),
                CornerRadii::all(radius),
                t.focus_width,
                p.accent.with_alpha(1. - phase),
            );
        }
        self.paint_marker(c, ctx);
        let tag = self.label_bounds(t);
        if !tag.is_empty() {
            let curve = CornerRadii::all(tag.height * 0.5);
            c.fill_rounded_rect(tag, curve, p.accent);
            label(
                c,
                tag.inset(Insets::symmetric(t.spacing.s2, 0.)),
                &self.name,
                t.type_scale.label,
                p.accent_text,
                true,
            );
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let dt = if let Event::Tick { dt_ms } = e {
            *dt_ms
        } else {
            0.
        };
        let running = self.position.active() || self.pulse.active();
        self.position.advance(dt, &ctx.theme.motion);
        self.pulse.advance(dt, &ctx.theme.motion);
        self.response(running && (dt > 0. || ctx.theme.motion.reduced))
    }
}

/// A shared screenshot with an overlaid agent pointer. Defaults to view-only.
/// In interactive mode arrow keys move by one source pixel (Shift accelerates)
/// and Enter or Space activates. Blank letterbox margins never emit clicks.
#[derive(Debug)]
pub struct DesktopView {
    id: WidgetId,
    name: String,
    frame: Option<Arc<ImageData>>,
    bounds: Rect,
    screen: Rect,
    pointer: AgentPointer,
    interactive: bool,
    pressed: Option<Point>,
    click: Option<Point>,
}

impl DesktopView {
    /// Creates an empty screen with a passive pointer.
    pub fn new(name: impl Into<String>, pointer: AgentPointer) -> Self {
        Self {
            id: WidgetId::next(),
            name: name.into(),
            frame: None,
            bounds: Rect::ZERO,
            screen: Rect::ZERO,
            pointer,
            interactive: false,
            pressed: None,
            click: None,
        }
    }
    /// Replaces the retained frame without copying pixels. Relayout after a size change.
    pub fn set_frame(&mut self, frame: Option<Arc<ImageData>>) {
        self.frame = frame.filter(|f| !f.is_empty());
    }
    /// Switches local targeting on or off. Disabling cancels any pending press and click.
    pub fn set_interactive(&mut self, enabled: bool) {
        self.interactive = enabled;
        if !enabled {
            self.pressed = None;
            self.click = None;
        }
    }
    /// Bounds of the contained image in widget host coordinates.
    pub fn screen_bounds(&self) -> Rect {
        self.screen
    }
    /// Current agent marker.
    pub fn pointer(&self) -> &AgentPointer {
        &self.pointer
    }
    /// Mutable marker for incoming positions or a new display style.
    pub fn pointer_mut(&mut self) -> &mut AgentPointer {
        &mut self.pointer
    }
    /// Consumes the last completed activation in normalized image coordinates.
    pub fn take_click(&mut self) -> Option<Point> {
        self.click.take()
    }
    /// Composites host-rendered annotations over the frame and below the pointer.
    /// Use this for text so native and web hosts can shape it with their own fonts.
    pub fn paint_annotated(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        annotate: impl FnOnce(&mut Canvas<'_>, Rect),
    ) {
        let t = ctx.theme;
        let radius = CornerRadii::all(t.radii.lg);
        let border = t.border_width();
        c.fill_rounded_rect(self.bounds, radius, t.palette.surface_sunken);
        if let Some(frame) = &self.frame {
            c.draw_shared_image(
                frame,
                self.screen,
                self.bounds.inflate(-border),
                radius.inner(border),
                1.,
            );
        }
        c.push_clip(self.screen);
        annotate(c, self.screen);
        c.pop_clip();
        self.pointer.paint(c, ctx);
        c.stroke_rounded_rect(
            self.bounds,
            radius,
            if self.pressed.is_some() {
                t.focus_width
            } else {
                border
            },
            if self.pressed.is_some() {
                t.palette.focus
            } else {
                t.palette.border
            },
        );
        if self.interactive && ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(
                self.bounds,
                radius,
                t.focus_width,
                t.focus_offset,
                t.palette.focus,
            );
        }
    }
    fn source_size(&self, fallback: Size) -> Size {
        self.frame
            .as_ref()
            .map_or(fallback, |f| Size::new(f.width() as f32, f.height() as f32))
    }
    fn local(&self, p: Point) -> Option<Point> {
        let r = self.screen;
        r.contains_half_open(p)
            .then(|| Point::new((p.x - r.x) / r.width, (p.y - r.y) / r.height))
    }
    fn activate(&mut self, pt: Point, ctx: &UiContext<'_>) -> EventResponse {
        self.pointer.set_position(pt);
        self.click = Some(self.pointer.position());
        EventResponse::HANDLED_REPAINT.merge(self.pointer.click(ctx.theme))
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::PointerDown {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                self.pressed = self.local(pos);
                if let Some(pt) = self.pressed {
                    self.pointer.set_position(pt);
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
            Event::PointerMove(pos) if self.pressed.is_some() => {
                if let Some(pt) = self.local(pos) {
                    self.pointer.set_position(pt);
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Event::PointerUp {
                button: MouseButton::Left,
                pos,
                ..
            } if self.pressed.take().is_some() => {
                if let Some(pt) = self.local(pos) {
                    return self.activate(pt, ctx);
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost
            | Event::KeyDown {
                key: Key::Escape, ..
            } if self.pressed.take().is_some() => return EventResponse::HANDLED_REPAINT,
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                let size = self.source_size(self.screen.size());
                let mut pt = self.pointer.position();
                let step = if modifiers.shift {
                    ctx.theme.spacing.s4
                } else {
                    1.
                };
                match key {
                    Key::ArrowLeft => pt.x -= step / size.width.max(1.),
                    Key::ArrowRight => pt.x += step / size.width.max(1.),
                    Key::ArrowUp => pt.y -= step / size.height.max(1.),
                    Key::ArrowDown => pt.y += step / size.height.max(1.),
                    Key::Enter | Key::Character(' ') => return self.activate(pt, ctx),
                    _ => return EventResponse::IGNORED,
                }
                self.pointer.set_position(pt);
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        EventResponse::IGNORED
    }
}
impl Widget for DesktopView {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let unit = ctx.theme.spacing.s8;
        let s = self.source_size(Size::new(unit * 16., unit * 9.));
        let width = c.max_width.min(s.width);
        c.constrain(Size::new(width, width * s.height / s.width))
    }
    fn layout(&mut self, b: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = b;
        let inner = b.inflate(-ctx.theme.border_width());
        self.screen = ContentFit::Contain.bounds(self.source_size(inner.size()), inner);
        let semantics = if self.interactive {
            Semantics::new(AccessRole::Button)
                .with_actions(&[AccessActionKind::Focus, AccessActionKind::Press])
        } else {
            Semantics::new(AccessRole::Image)
        };
        LayoutNode::new(self.id, "DesktopView", WidgetRole::Surface, b)
            .with_interactive(self.interactive)
            .with_semantics(semantics.named(&self.name))
            .with_children(vec![self.pointer.layout(self.screen, ctx)])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.paint_annotated(c, ctx, |_, _| {});
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let input = if self.interactive {
            self.input(e, ctx)
        } else {
            EventResponse::IGNORED
        };
        input.merge(self.pointer.handle_event(e, ctx))
    }
}
