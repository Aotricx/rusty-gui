//! Modal `Dialog`, side/bottom `Sheet`, `PromptCard`, and host-radius-inheriting `Overlay`.
use super::{copy_size, label};
use crate::{
    AccessRole, Button, ButtonVariant, Canvas, Constraints, CornerRadii, Easing, Event,
    EventResponse, Insets, Key, LayerEntry, LayerKind, LayerStack, LayoutNode, Pace, Point, Rect,
    Semantics, Size, SpringlessTransition, UiContext, Widget, WidgetId, WidgetRole, font,
    overlay::{AnchorPlacement, PlacementRequest, compute_placement},
};
use std::{cell::RefCell, rc::Rc};

/// A settled entrance also represents a static, initially open snapshot.
#[derive(Debug)]
pub(super) struct Entrance(SpringlessTransition);
impl Entrance {
    pub(super) fn settled() -> Self {
        Self(SpringlessTransition::new(
            1.,
            Pace::Fast,
            Easing::EaseOutCubic,
        ))
    }
    pub(super) fn start(pace: Pace) -> Self {
        Self(SpringlessTransition::new(0., pace, Easing::EaseOutCubic))
    }
    pub(super) fn progress(&self, c: &UiContext<'_>) -> f32 {
        if c.theme.motion.reduced {
            1.
        } else {
            self.0.value()
        }
    }
    /// Still on its way in, so the host must keep sending ticks.
    pub(super) fn pending(&self) -> bool {
        self.0.value() < 1.
    }
    pub(super) fn prepare(&mut self, ctx: &UiContext<'_>) {
        self.0.set_target(1., &ctx.theme.motion);
    }
    pub(super) fn advance(&mut self, event: &Event, c: &UiContext<'_>) -> EventResponse {
        let before = self.0.value();
        let dt = match *event {
            Event::Tick { dt_ms } => dt_ms,
            _ => 0.,
        };
        self.prepare(c);
        EventResponse {
            request_tick: self.0.advance(dt, &c.theme.motion),
            needs_repaint: self.0.value() != before,
            ..EventResponse::IGNORED
        }
    }
    /// Reveal from the resolved anchor edge, including after a placement flip.
    /// The clip applies only to painting, never to nested layout or hit testing.
    pub(super) fn paint_popup(
        &self,
        canvas: &mut Canvas<'_>,
        anchor: Rect,
        popup: Rect,
        ctx: &UiContext<'_>,
        paint: impl FnOnce(&mut Canvas<'_>, Point),
    ) {
        let progress = self.progress(ctx);
        if progress >= 1. {
            paint(canvas, Point::ZERO);
            return;
        }
        if progress <= 0. {
            return;
        }
        let s = ctx.theme.spacing;
        let distance = (1. - progress) * s.s1;
        let mut clip = popup.inflate(s.s8 * progress);
        let delta = if popup.right() <= anchor.x || popup.x >= anchor.right() {
            let left = popup.right() <= anchor.x;
            if left {
                clip.x += clip.width * (1. - progress);
            }
            clip.width *= progress;
            Point::new(if left { distance } else { -distance }, 0.)
        } else {
            let above = popup.bottom() <= anchor.y;
            if above {
                clip.y += clip.height * (1. - progress);
            }
            clip.height *= progress;
            Point::new(0., if above { distance } else { -distance })
        };
        canvas.push_clip(shifted(clip, delta));
        paint(canvas, delta);
        canvas.pop_clip();
    }
}
pub(super) fn shifted(r: Rect, delta: Point) -> Rect {
    Rect::new(r.x + delta.x, r.y + delta.y, r.width, r.height)
}

/// Shared layer registration. Re-layout must never promote a covered popup.
#[derive(Debug)]
pub(super) struct Layer {
    pub id: WidgetId,
    stack: Rc<RefCell<LayerStack>>,
    registered: bool,
}
impl Layer {
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            stack: Rc::default(),
            registered: false,
        }
    }
    pub fn bind(&mut self, stack: Rc<RefCell<LayerStack>>) {
        self.remove();
        self.stack = stack;
    }
    pub fn top_id(&self) -> Option<WidgetId> {
        self.stack.borrow().top_interactive()
    }
    pub fn top(&self) -> bool {
        self.top_id() == Some(self.id)
    }
    pub fn register(&mut self, kind: LayerKind, inside_rects: Vec<Rect>, outside: bool) {
        if self.registered && kind != LayerKind::Passive && !self.top() {
            return;
        }
        self.stack.borrow_mut().push(LayerEntry {
            id: self.id,
            kind,
            inside_rects,
            dismiss_on_escape: kind != LayerKind::Passive,
            dismiss_on_outside: outside,
        });
        self.registered = true;
    }
    pub fn remove(&mut self) {
        if self.registered {
            self.stack.borrow_mut().remove(self.id);
            self.registered = false;
        }
    }
    pub fn dismissal(&self, event: &Event) -> Option<EventResponse> {
        let stack = self.stack.borrow();
        match event {
            Event::KeyDown {
                key: Key::Escape, ..
            } if stack.handle_escape() == Some(self.id) => Some(EventResponse::HANDLED_REPAINT),
            Event::PointerDown { pos, .. } => {
                let (id, consume) = stack.handle_pointer_down(*pos);
                (id == Some(self.id)).then_some(EventResponse {
                    handled: consume,
                    release_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                })
            }
            _ => None,
        }
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        self.remove()
    }
}

pub(super) fn place(
    anchor: Rect,
    size: Size,
    viewport: Option<Rect>,
    preferred: AnchorPlacement,
    ctx: &UiContext<'_>,
) -> Rect {
    let gap = ctx.theme.spacing.s2;
    let viewport = viewport.unwrap_or_else(|| {
        Rect::new(
            0.,
            0.,
            anchor.right() + size.width + gap * 2.,
            anchor.bottom() + size.height + gap * 2.,
        )
    });
    compute_placement(PlacementRequest {
        anchor,
        overlay_size: size,
        viewport,
        preferred,
        offset: gap,
        // Prefer usable content over the outer gutter on narrow windows.
        margin: gap.min(((viewport.width - size.width) * 0.5).max(0.)),
    })
    .bounds
}
pub(super) fn surface(
    c: &mut Canvas<'_>,
    r: Rect,
    radii: CornerRadii,
    elevation: u8,
    ctx: &UiContext<'_>,
) {
    let t = ctx.theme;
    c.draw_elevation_shadow(r, radii, elevation, t.mode);
    c.fill_rounded_rect(r, radii, t.palette.surface_overlay);
    c.stroke_rounded_rect(r, radii, t.border_width(), t.palette.border);
}

/// Maximum dialog width on a desktop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DialogSize {
    /// 400 logical pixels.
    Sm,
    /// 560 logical pixels.
    #[default]
    Md,
    /// 720 logical pixels.
    Lg,
    /// 960 logical pixels.
    Wide,
}
impl DialogSize {
    /// Preferred width before applying the viewport cap.
    #[must_use]
    pub fn width(self) -> f32 {
        match self {
            Self::Sm => 400.,
            Self::Md => 560.,
            Self::Lg => 720.,
            Self::Wide => 960.,
        }
    }
}
/// Drawer attachment edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetSide {
    /// Full-height drawer on the trailing edge.
    Right,
    /// Full-width drawer on the lower edge.
    Bottom,
}
/// The user's final choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogResult {
    /// Accepted the primary action.
    Confirmed,
    /// Cancelled or dismissed a clean dialog.
    Cancelled,
    /// Explicitly discarded unsaved changes.
    Discarded,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Dialog,
    Sheet(SheetSide),
    Prompt,
}

/// Modal panel. Lay out using the full viewport and share a stack with child popovers.
pub struct Dialog {
    layer: Layer,
    slide: Entrance,
    scrim: Entrance,
    action_bounds: [Rect; 3],
    kind: Panel,
    size: DialogSize,
    title: String,
    description: String,
    body: String,
    open: bool,
    dirty: bool,
    guarding: bool,
    result: Option<DialogResult>,
    viewport: Rect,
    bounds: Rect,
    title_box: Rect,
    description_box: Rect,
    body_box: Rect,
    handle: Rect,
    radii: CornerRadii,
    text_ids: [WidgetId; 3],
    actions: [Button; 3],
    active: usize,
}
impl Dialog {
    /// Creates a closed medium dialog.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            layer: Layer::new(),
            slide: Entrance::settled(),
            scrim: Entrance::settled(),
            action_bounds: [Rect::ZERO; 3],
            kind: Panel::Dialog,
            size: DialogSize::Md,
            title: title.into(),
            description: String::new(),
            body: String::new(),
            open: false,
            dirty: false,
            guarding: false,
            result: None,
            viewport: Rect::ZERO,
            bounds: Rect::ZERO,
            title_box: Rect::ZERO,
            description_box: Rect::ZERO,
            body_box: Rect::ZERO,
            handle: Rect::ZERO,
            radii: CornerRadii::ZERO,
            text_ids: std::array::from_fn(|_| WidgetId::next()),
            actions: Self::buttons(Panel::Dialog, false),
            active: 0,
        }
    }
    fn buttons(kind: Panel, guard: bool) -> [Button; 3] {
        let (secondary, primary) = if guard {
            ("Keep editing", "Discard")
        } else if kind == Panel::Prompt {
            ("Decline", "Allow")
        } else {
            ("Cancel", "Confirm")
        };
        [
            Button::new(secondary),
            Button::new(primary).with_variant(if guard {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            }),
            Button::new("").with_variant(ButtonVariant::Ghost),
        ]
    }
    /// Sets the desktop width.
    #[must_use]
    pub fn with_size(mut self, size: DialogSize) -> Self {
        self.size = size;
        self
    }
    /// Adds supporting text below the heading.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
    /// Sets the body copy. Leave empty to render custom content in the body slot.
    #[must_use]
    pub fn with_body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }
    /// Attaches the host's dismissal stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layer.bind(layers);
        self
    }
    /// Enables confirmation of implicit dismissals for unsaved edits.
    pub fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty
    }
    /// Whether the discard confirmation is active.
    #[must_use]
    pub fn is_guarding(&self) -> bool {
        self.guarding
    }
    /// Shows the dialog and clears its previous result. Opening before the
    /// first layout is static. Use [Self::open_animated] to arm the host clock.
    pub fn open(&mut self) {
        self.show(!self.viewport.is_empty());
    }
    fn show(&mut self, animate: bool) {
        if self.open {
            return;
        }
        if animate {
            self.start_entrance();
        }
        self.open = true;
        self.result = None;
        self.active = if self.kind == Panel::Prompt { 0 } else { 1 };
        self.actions = Self::buttons(self.kind, false);
        self.register();
    }
    /// Opens even on first use with motion. Merge the returned response into the host event.
    pub fn open_animated(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        self.show(true);
        EventResponse {
            needs_repaint: true,
            ..self.advance(&Event::Tick { dt_ms: 0. }, ctx)
        }
    }
    fn start_entrance(&mut self) {
        self.slide = Entrance::start(match self.kind {
            Panel::Sheet(_) => Pace::Slow,
            _ => Pace::Normal,
        });
        if self.kind != Panel::Prompt {
            self.scrim = Entrance::start(Pace::Normal);
        }
    }
    fn advance(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.slide.advance(e, ctx).merge(self.scrim.advance(e, ctx))
    }
    fn offset(&self, ctx: &UiContext<'_>) -> Point {
        let remaining = 1. - self.slide.progress(ctx);
        let s = ctx.theme.spacing;
        match self.kind {
            Panel::Sheet(SheetSide::Right) => Point::new(self.bounds.width * remaining, 0.),
            Panel::Sheet(SheetSide::Bottom) => Point::new(0., self.bounds.height * remaining),
            Panel::Dialog => Point::new(0., s.s2 * remaining),
            Panel::Prompt => Point::new(0., s.s1_5 * remaining),
        }
    }
    // Button paints from its retained bounds. Restore the logical rectangles
    // before routing input, then place the buttons at the current paint offset.
    fn position_actions(&mut self, delta: Point, ctx: &UiContext<'_>) {
        for i in 0..self.count() {
            self.actions[i].layout(shifted(self.action_bounds[i], delta), ctx);
        }
    }
    fn register(&mut self) {
        let prompt = self.kind == Panel::Prompt;
        self.layer.register(
            if prompt {
                LayerKind::Popover
            } else {
                LayerKind::Modal
            },
            vec![self.bounds],
            !prompt,
        );
    }
    /// Whether the panel is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Closes the panel programmatically without invoking the dirty guard.
    pub fn close(&mut self) {
        self.layer.remove();
        self.slide = Entrance::settled();
        self.scrim = Entrance::settled();
        self.open = false;
        self.guarding = false;
        self.dirty = false;
    }
    /// Takes the last completed action once.
    pub fn take_result(&mut self) -> Option<DialogResult> {
        self.result.take()
    }
    /// Body content slot between the fixed header and footer.
    #[must_use]
    pub fn body_bounds(&self) -> Rect {
        self.body_box
    }
    fn choose(&mut self, index: usize, ctx: &UiContext<'_>) {
        if (index == 2 && self.dirty) || (self.guarding && index == 0) {
            self.guarding = !self.guarding;
            self.actions = Self::buttons(self.kind, self.guarding);
            self.active = 0;
            self.layout(self.viewport, ctx);
            return;
        }
        self.result = Some(match (index, self.guarding) {
            (1, true) => DialogResult::Discarded,
            (1, false) => DialogResult::Confirmed,
            _ => DialogResult::Cancelled,
        });
        self.close();
    }
    fn count(&self) -> usize {
        if self.guarding || self.kind == Panel::Prompt {
            2
        } else {
            3
        }
    }
    fn heading(&self) -> &str {
        if self.guarding {
            "Discard your changes?"
        } else {
            &self.title
        }
    }
    fn layout_panel(&mut self, v: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let h = ctx.control_height();
        let prompt = self.kind == Panel::Prompt;
        let right = self.kind == Panel::Sheet(SheetSide::Right);
        let bottom = self.kind == Panel::Sheet(SheetSide::Bottom) || (!right && ctx.compact);
        let pad = if ctx.compact || prompt { s.s4 } else { s.s6 };
        let margin = if prompt && !bottom { s.s4 } else { 0. };
        let width = if bottom {
            v.width
        } else {
            self.size.width().min(v.width * 0.9)
        };
        let grab = if !prompt && (bottom || right) {
            s.s4
        } else {
            0.
        };
        let desc = if self.description.is_empty() || self.guarding {
            0.
        } else {
            s.s6
        };
        let footer = if ctx.compact { 2. * h + s.touch_gap } else { h };
        let body = if self.guarding || prompt {
            s.s3
        } else {
            s.s8 * 4.
        };
        let height = if right {
            v.height
        } else {
            (pad * 2. + grab + h + desc + body + s.s4 + footer).min(v.height - 2. * margin)
        };
        let r = Rect::new(
            if prompt || right {
                v.right() - margin - width
            } else {
                v.center().x - width * 0.5
            },
            if bottom || prompt || right {
                v.bottom() - margin - height
            } else {
                v.center().y - height * 0.5
            },
            width,
            height,
        );
        self.bounds = r;
        self.radii = CornerRadii::all(if prompt { t.radii.xl } else { t.radii.xxl });
        if bottom {
            self.radii.bottom_left = 0.;
            self.radii.bottom_right = 0.;
        }
        if right {
            self.radii.top_right = 0.;
            self.radii.bottom_right = 0.;
        }
        self.handle = if grab > 0. {
            Rect::new(r.center().x - s.s5, r.y + s.s3, s.s5 * 2., s.s1)
        } else {
            Rect::ZERO
        };
        let inner = r.inset(Insets::all(pad));
        let header_y = inner.y + grab;
        self.title_box = Rect::new(
            inner.x,
            header_y,
            inner.width - if self.count() == 3 { h + s.s2 } else { 0. },
            h,
        );
        self.description_box = Rect::new(inner.x, header_y + h, inner.width, desc);
        let start = self.description_box.bottom() + s.s2;
        self.body_box = Rect::new(
            inner.x,
            start,
            inner.width,
            inner.bottom() - footer - s.s2 - start,
        );
    }
}
impl Widget for Dialog {
    fn id(&self) -> WidgetId {
        self.layer.id
    }
    fn wants_tick(&self) -> bool {
        self.open && (self.slide.pending() || self.scrim.pending())
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        Size::new(c.max_width, c.max_height)
    }
    fn layout(&mut self, v: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.viewport = v;
        if !self.open {
            return LayoutNode::new(
                self.id(),
                "Closed",
                WidgetRole::Overlay,
                Rect::new(v.x, v.y, 0., 0.),
            );
        }
        self.layout_panel(v, ctx);
        self.register();
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let mut nodes = vec![
            LayoutNode::new(
                self.text_ids[0],
                self.heading(),
                WidgetRole::Text,
                self.title_box,
            )
            .with_contrast(p.text, p.surface_overlay, false),
        ];
        if !self.description_box.is_empty() {
            nodes.push(
                LayoutNode::new(
                    self.text_ids[1],
                    &self.description,
                    WidgetRole::Text,
                    self.description_box,
                )
                .with_contrast(p.muted, p.surface_overlay, false),
            );
        }
        if !self.guarding && self.kind != Panel::Prompt {
            nodes.push(
                LayoutNode::new(
                    self.text_ids[2],
                    "Body",
                    WidgetRole::Container,
                    self.body_box,
                )
                .with_contrast(p.text, p.surface_overlay, false),
            );
        }
        let h = ctx.control_height();
        let r = self.body_box;
        let mut x = r.right();
        let mut y = self.bounds.bottom() - (self.title_box.x - self.bounds.x) - h;
        for i in [1, 0] {
            let w = if ctx.compact {
                r.width
            } else {
                self.actions[i]
                    .measure(
                        Constraints::loose(Size::new((r.width - s.s2) * 0.5, h)),
                        ctx,
                    )
                    .width
            };
            self.action_bounds[i] = Rect::new(x - w, y, w, h);
            nodes.push(self.actions[i].layout(self.action_bounds[i], ctx));
            if ctx.compact {
                y -= h + s.touch_gap
            } else {
                x -= w + s.s2
            }
        }
        if self.count() == 3 {
            self.action_bounds[2] = Rect::new(r.right() - h, self.title_box.y, h, h);
            let mut close = self.actions[2].layout(self.action_bounds[2], ctx);
            close.label = "Close".into();
            nodes.push(close);
        }
        self.slide.prepare(ctx);
        self.scrim.prepare(ctx);
        let delta = self.offset(ctx);
        if delta != Point::ZERO {
            self.position_actions(delta, ctx);
        }
        let name = match self.kind {
            Panel::Dialog => "Dialog",
            Panel::Sheet(_) => "Sheet",
            Panel::Prompt => "alertdialog",
        };
        let role = if self.kind == Panel::Prompt {
            AccessRole::AlertDialog
        } else {
            AccessRole::Dialog
        };
        LayoutNode::new(self.id(), name, WidgetRole::Overlay, self.bounds)
            .with_semantics(
                Semantics::new(role)
                    .named(self.heading())
                    .described(self.description.clone()),
            )
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if !self.open {
            return;
        }
        let t = ctx.theme;
        let p = &t.palette;
        let prompt = self.kind == Panel::Prompt;
        if !prompt {
            let scrim = p
                .scrim
                .with_alpha(0.)
                .mix(p.scrim, self.scrim.progress(ctx));
            c.fill_rect(self.viewport, scrim);
        }
        let delta = self.offset(ctx);
        if delta != Point::ZERO {
            c.push_clip(self.viewport);
        }
        surface(
            c,
            shifted(self.bounds, delta),
            self.radii,
            if prompt { 3 } else { 4 },
            ctx,
        );
        if !self.handle.is_empty() {
            c.fill_rounded_rect(
                shifted(self.handle, delta),
                CornerRadii::all(t.radii.pill),
                p.muted,
            )
        }
        let title = shifted(self.title_box, delta);
        label(
            c,
            title,
            self.heading(),
            t.type_scale.heading,
            p.text,
            false,
        );
        if !self.description_box.is_empty() {
            label(
                c,
                shifted(self.description_box, delta),
                &self.description,
                copy_size(ctx),
                p.muted,
                false,
            )
        }
        if !self.body_box.is_empty() && !self.guarding {
            let body = shifted(self.body_box, delta);
            let mut line = body;
            line.height = font::line_height(copy_size(ctx)) + t.spacing.s1;
            c.push_clip(body);
            for text in self.body.lines() {
                label(c, line, text, copy_size(ctx), p.text, false);
                line.y += line.height;
                if line.y >= body.bottom() {
                    break;
                }
            }
            c.pop_clip();
        }
        for (i, button) in self.actions.iter().take(self.count()).enumerate() {
            let focused = i == self.active && ctx.is_focused(self.id());
            button.paint(
                c,
                &UiContext {
                    focused: focused.then(|| button.id()),
                    ..*ctx
                },
            );
        }
        if self.count() == 3 {
            let x = title.right() + t.spacing.s2 + ctx.control_height() * 0.5;
            let y = title.center().y;
            let d = t.spacing.s1_5;
            for dy in [-d, d] {
                c.draw_line(
                    Point::new(x - d, y - dy),
                    Point::new(x + d, y + dy),
                    t.focus_width,
                    p.text,
                )
            }
        }
        if delta != Point::ZERO {
            c.pop_clip();
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.open {
            return EventResponse::IGNORED;
        }
        let moving = self.slide.0.value() < 1.;
        let motion = self.advance(e, ctx);
        if moving && !matches!(e, Event::Tick { .. }) {
            self.position_actions(Point::ZERO, ctx);
        }
        let response = self.input(e, ctx);
        if !self.open {
            return response;
        }
        if moving {
            self.position_actions(self.offset(ctx), ctx);
        }
        response.merge(motion)
    }
}
impl Dialog {
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.layer.top() {
            return EventResponse::IGNORED;
        }
        let modal = self.kind != Panel::Prompt;
        if self.layer.dismissal(e).is_some() {
            self.choose(2, ctx);
            return EventResponse {
                release_focus: !self.open,
                request_focus: self.open,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        let count = self.count();
        if let Event::KeyDown { key, modifiers, .. } = e {
            if !modal && !ctx.is_focused(self.id()) {
                return EventResponse::IGNORED;
            }
            match key {
                Key::Tab if !modal => return EventResponse::IGNORED,
                Key::Tab | Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                    let back = matches!(key, Key::ArrowLeft | Key::ArrowUp)
                        || (*key == Key::Tab && modifiers.shift);
                    self.active = (self.active + if back { count - 1 } else { 1 }) % count;
                }
                Key::Home => self.active = 0,
                Key::End => self.active = count - 1,
                Key::Enter | Key::Character(' ') => self.choose(self.active, ctx),
                _ => return EventResponse::IGNORED,
            }
            return EventResponse {
                request_focus: self.open,
                release_focus: !self.open,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        let mut response = EventResponse::IGNORED;
        for i in 0..count {
            let button = &mut self.actions[i];
            let result = button.handle_event(
                e,
                &UiContext {
                    focused: None,
                    ..*ctx
                },
            );
            if result.request_focus {
                self.active = i
            }
            response = response.merge(result);
            if button.was_clicked() {
                self.choose(i, ctx);
                response.release_focus = !self.open;
                return response;
            }
        }
        if modal && matches!(e, Event::PointerDown { .. } | Event::PointerUp { .. }) {
            response.handled = true
        }
        response
    }
}

/// Modal drawer with a fixed header and actions.
pub struct Sheet(Dialog);
impl Sheet {
    /// Creates a closed drawer on the given edge.
    #[must_use]
    pub fn new(title: impl Into<String>, side: SheetSide) -> Self {
        let mut d = Dialog::new(title).with_size(DialogSize::Sm);
        d.kind = Panel::Sheet(side);
        Self(d)
    }
    /// Adds body copy to the drawer.
    #[must_use]
    pub fn with_body(mut self, body: impl Into<String>) -> Self {
        self.0.body = body.into();
        self
    }
    /// Available content rectangle between header and footer.
    #[must_use]
    pub fn body_bounds(&self) -> Rect {
        self.0.body_bounds()
    }
    /// Returns and clears the last action.
    pub fn take_result(&mut self) -> Option<DialogResult> {
        self.0.take_result()
    }
}
/// Non-modal alert dialog that stays open during outside interactions.
pub struct PromptCard(Dialog);
impl PromptCard {
    /// Creates a closed permission prompt.
    #[must_use]
    pub fn new(title: impl Into<String>, description: impl Into<String>) -> Self {
        let mut d = Dialog::new(title)
            .with_description(description)
            .with_size(DialogSize::Sm);
        d.kind = Panel::Prompt;
        Self(d)
    }
    /// Takes the last decision (true for Allow, false for Decline or Escape).
    pub fn take_response(&mut self) -> Option<bool> {
        self.0.take_result().map(|v| v == DialogResult::Confirmed)
    }
}
macro_rules! panel_widget {
    ($name:ident) => {
        impl $name {
            /// Connects this panel to the host dismissal stack.
            #[must_use]
            pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
                self.0.layer.bind(layers);
                self
            }
            /// Shows this panel.
            pub fn open(&mut self) {
                self.0.open()
            }
            /// Opens with motion and returns the frame request for the host.
            pub fn open_animated(&mut self, ctx: &UiContext<'_>) -> EventResponse {
                self.0.open_animated(ctx)
            }
            /// Hides this panel.
            pub fn close(&mut self) {
                self.0.close()
            }
            /// Whether the panel is visible.
            #[must_use]
            pub fn is_open(&self) -> bool {
                self.0.is_open()
            }
        }
        impl Widget for $name {
            fn id(&self) -> WidgetId {
                self.0.id()
            }
            fn wants_tick(&self) -> bool {
                self.0.wants_tick()
            }
            fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
                self.0.measure(c, ctx)
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
                self.0.layout(r, ctx)
            }
            fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                self.0.paint(c, ctx)
            }
            fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
                self.0.handle_event(e, ctx)
            }
        }
    };
}
panel_widget!(Sheet);
panel_widget!(PromptCard);

/// Fill applied inside a host border.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayTone {
    /// Translucent backdrop.
    Scrim,
    /// Neutral content surface.
    Surface,
    /// Solid accent for active state.
    Accent,
}
/// Passive cover concentric with its host.
pub struct Overlay {
    layer: Layer,
    tone: OverlayTone,
    radius: f32,
    border: f32,
    bounds: Rect,
}
impl Overlay {
    /// Creates a cover given the host's outer radius and border thickness.
    #[must_use]
    pub fn new(tone: OverlayTone, host_radius: f32, host_border: f32) -> Self {
        Self {
            layer: Layer::new(),
            tone,
            radius: host_radius,
            border: host_border.max(0.),
            bounds: Rect::ZERO,
        }
    }
    /// Connects the passive cover to the host stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layer.bind(layers);
        self
    }
    /// Returns the exact radii used when painting this cover.
    #[must_use]
    pub fn radii(&self) -> CornerRadii {
        CornerRadii::all(self.radius).inner(self.border)
    }
}
impl Widget for Overlay {
    fn id(&self) -> WidgetId {
        self.layer.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        Size::new(c.max_width, c.max_height)
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r.inset(Insets::all(self.border));
        self.layer
            .register(LayerKind::Passive, vec![self.bounds], false);
        LayoutNode::new(self.id(), "Overlay", WidgetRole::Overlay, self.bounds).with_passive()
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let p = &ctx.theme.palette;
        c.fill_rounded_rect(
            self.bounds,
            self.radii(),
            match self.tone {
                OverlayTone::Scrim => p.scrim,
                OverlayTone::Surface => p.surface,
                OverlayTone::Accent => p.accent,
            },
        )
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
