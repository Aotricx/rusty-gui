//! Modal `Dialog`, side/bottom `Sheet`, `PromptCard`, and host-radius-inheriting `Overlay`.
#[path = "form_modal.rs"]
mod form_modal;
use super::copy_size;
use crate::{
    AccessRole, Button, ButtonVariant, Canvas, ClipPolicy, Color, Constraints, CornerRadii, Easing,
    Event, EventResponse, FontWeight, Insets, Key, LayerEntry, LayerKind, LayerStack, LayoutNode,
    Pace, Point, Rect, Semantics, Size, SpringlessTransition, UiContext, Widget, WidgetId,
    WidgetRole, font,
    input::CursorIcon,
    overlay::{
        AnchorPlacement, PlacementRequest, compute_placement, popup_area, safe_area,
        window_viewport,
    },
    text::TextLayout,
    untrusted::display_text,
};
use std::{cell::RefCell, rc::Rc};

/// A settled entrance also represents a static, initially open snapshot.
#[derive(Debug)]
pub(super) struct Entrance(SpringlessTransition, f32);
impl Entrance {
    pub(super) fn settled() -> Self {
        let still = SpringlessTransition::new(1., Pace::Fast, Easing::EaseOutCubic);
        Self(still, 1.)
    }
    pub(super) fn start(pace: Pace) -> Self {
        let away = SpringlessTransition::new(0., pace, Easing::EaseOutCubic);
        Self(away, 1.)
    }
    /// Goes on from `now` to where it stands, or out again.
    fn head(&mut self, now: f32, out: bool) {
        self.0.snap_to(now);
        self.1 = if out { 0. } else { 1. };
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
        self.0.value() != self.1
    }
    pub(super) fn prepare(&mut self, ctx: &UiContext<'_>) {
        self.0.set_target(self.1, &ctx.theme.motion);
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
/// Remote text as the person deciding on it must see it.
fn printable(text: &str) -> String {
    display_text(text)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
}
fn wrapped(text: &str, size: f32, width: f32) -> TextLayout {
    TextLayout::wrapped(&printable(text), size, FontWeight::Medium, width.max(1.)).aligned()
}
/// Draws the lines of `text` `step` apart, centred in `area` when they do not fill it. Only
/// lines inside the current clip are emitted.
fn draw_lines(c: &mut Canvas<'_>, text: &TextLayout, area: Rect, step: f32, ink: Color) {
    let line = font::line_height(text.font_size);
    let used = text.lines.len() as f32 * step;
    let top = area.y + (area.height - used).max(0.) * 0.5 + (step - line) * 0.5;
    let clip = c.current_clip();
    let first = ((clip.y - top) / step).floor().max(0.) as usize;
    for i in first..text.lines.len() {
        let y = top + i as f32 * step;
        if y >= clip.bottom() {
            break;
        }
        c.draw_text_line(text, i, Point::new(area.x, y), ink);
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
    let viewport = viewport.or_else(popup_area).unwrap_or_else(|| {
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

/// A sheet that follows the pointer.
#[derive(Clone, Copy, Debug)]
struct Pull {
    from: f32,
    by: f32,
    /// The way of the last movement, which tells a flick from a slow pull.
    step: f32,
}

/// Modal panel. Lay out using the full viewport and share a stack with child popovers.
pub struct Dialog {
    layer: Layer,
    slide: Entrance,
    scrim: Entrance,
    /// A finger or mouse that pulls the panel out by its head.
    drag: Option<Pull>,
    /// The panel is on its way out.
    leaving: bool,
    /// It went along with a finger, so it also goes back all the way.
    slid: bool,
    action_bounds: [Rect; 3],
    kind: Panel,
    size: DialogSize,
    /// The control it belongs to and stands next to.
    beside: Option<Rect>,
    title: String,
    description: String,
    body: String,
    form: Option<form_modal::Form>,
    /// What the application asked to keep free for content of its own.
    body_height: f32,
    open: bool,
    dirty: bool,
    guarding: bool,
    result: Option<DialogResult>,
    /// Own words on the two buttons.
    words: Option<[String; 2]>,
    /// What the main button does cannot be taken back.
    danger: bool,
    viewport: Rect,
    bounds: Rect,
    /// The room between the lower edge and the actions.
    foot: f32,
    title_box: Rect,
    description_box: Rect,
    body_box: Rect,
    /// Wrapped copy from the last layout: heading, description and body.
    title_text: Option<TextLayout>,
    description_text: Option<TextLayout>,
    body_text: Option<TextLayout>,
    /// Region the copy is seen through, and how far it has been scrolled within it.
    text_view: Rect,
    scroll: f32,
    max_scroll: f32,
    handle: Rect,
    radii: CornerRadii,
    text_ids: [WidgetId; 4],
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
            drag: None,
            leaving: false,
            slid: false,
            action_bounds: [Rect::ZERO; 3],
            kind: Panel::Dialog,
            size: DialogSize::Md,
            beside: None,
            title: title.into(),
            description: String::new(),
            body: String::new(),
            form: None,
            body_height: 0.,
            open: false,
            dirty: false,
            guarding: false,
            result: None,
            words: None,
            danger: false,
            viewport: Rect::ZERO,
            bounds: Rect::ZERO,
            foot: 0.,
            title_box: Rect::ZERO,
            description_box: Rect::ZERO,
            body_box: Rect::ZERO,
            title_text: None,
            description_text: None,
            body_text: None,
            text_view: Rect::ZERO,
            scroll: 0.,
            max_scroll: 0.,
            handle: Rect::ZERO,
            radii: CornerRadii::ZERO,
            text_ids: std::array::from_fn(|_| WidgetId::next()),
            actions: Self::buttons(Panel::Dialog, false, None, false),
            active: 0,
        }
    }
    fn relabel(&mut self) {
        let words = self.words.as_ref();
        self.actions = Self::buttons(self.kind, self.guarding, words, self.danger);
    }
    fn buttons(kind: Panel, guard: bool, words: Option<&[String; 2]>, danger: bool) -> [Button; 3] {
        let (secondary, primary) = if guard {
            ("Keep editing", "Discard")
        } else if let Some([secondary, primary]) = words {
            (secondary.as_str(), primary.as_str())
        } else if kind == Panel::Prompt {
            ("Decline", "Allow")
        } else {
            ("Cancel", "Confirm")
        };
        [
            Button::new(secondary),
            Button::new(primary).with_variant(if guard || danger {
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
    /// Opens next to a control, such as the picture of the person who uses the app, and leaves
    /// the window behind it as bright as it was. On a phone it is a sheet like every dialog.
    #[must_use]
    pub fn beside(mut self, control: Rect) -> Self {
        self.beside = Some(control);
        self
    }
    /// The control it stands next to, unless it is a sheet.
    fn anchor(&self) -> Option<Rect> {
        self.beside
            .filter(|r| self.kind == Panel::Dialog && self.handle.is_empty() && !r.is_empty())
    }
    /// Puts own words on the buttons, such as "Keep" and "Delete". The second one is the main
    /// button and gives [`DialogResult::Confirmed`].
    #[must_use]
    pub fn with_actions(mut self, cancel: impl Into<String>, confirm: impl Into<String>) -> Self {
        self.words = Some([cancel.into(), confirm.into()]);
        self.relabel();
        self
    }
    /// Marks the main button as one that destroys something. The keyboard begins on the other one.
    #[must_use]
    pub fn with_danger(mut self) -> Self {
        self.danger = true;
        self.relabel();
        self
    }
    /// Adds supporting text below the heading.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
    /// Sets the body copy. For content of your own see [`Self::with_body_height`].
    #[must_use]
    pub fn with_body(mut self, body: impl Into<String>) -> Self {
        self.form = None;
        self.body = body.into();
        self
    }
    /// Keeps at least this much height free for content you draw at [`Self::body_bounds`].
    #[must_use]
    pub fn with_body_height(mut self, height: f32) -> Self {
        self.body_height = height.max(0.);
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
        if animate && self.form.is_none() {
            self.start_entrance();
        }
        if let Some(form) = &mut self.form {
            form.reset();
        }
        self.open = true;
        self.slid = false;
        self.scroll = 0.;
        self.result = None;
        // Enter alone neither allows nor destroys anything.
        self.active = usize::from(self.kind != Panel::Prompt && !self.danger);
        self.relabel();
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
        let pulled = self.drag.map_or(0., |d| d.by);
        match (self.kind, self.edge()) {
            (_, Some(SheetSide::Right)) => Point::new(self.bounds.width * remaining + pulled, 0.),
            (Panel::Sheet(_), _) => Point::new(0., self.bounds.height * remaining + pulled),
            // It comes with a short way and goes where the finger takes it.
            (Panel::Dialog, Some(_)) if pulled > 0. || self.leaving || self.slid => {
                Point::new(0., self.bounds.height * remaining + pulled)
            }
            (Panel::Dialog, _) => Point::new(0., s.s2 * remaining),
            (Panel::Prompt, _) => Point::new(0., s.s1_5 * remaining),
        }
    }
    /// The side of the window a sheet comes from. On a phone every dialog is one, from below.
    fn edge(&self) -> Option<SheetSide> {
        match self.kind {
            Panel::Sheet(side) => Some(side),
            Panel::Dialog if !self.handle.is_empty() => Some(SheetSide::Bottom),
            _ => None,
        }
    }
    // Button paints from its retained bounds. Restore the logical rectangles
    // before routing input, then place the buttons at the current paint offset.
    fn position_actions(&mut self, delta: Point, ctx: &UiContext<'_>) {
        for i in self.buttons_shown() {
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
        self.drag = None;
        self.leaving = false;
        self.open = false;
        self.scroll = 0.;
        self.guarding = false;
        self.dirty = false;
    }
    /// Takes the last completed action once.
    pub fn take_result(&mut self) -> Option<DialogResult> {
        self.result.take()
    }
    /// Body content slot between the fixed header and footer, at least as high as
    /// [`Self::with_body_height`] asked for unless the window is too low.
    #[must_use]
    pub fn body_bounds(&self) -> Rect {
        self.body_box
    }
    fn choose(&mut self, index: usize, ctx: &UiContext<'_>) {
        if (self.dirty && (index == 2 || (index == 0 && self.form.is_some())))
            || (self.guarding && index == 0)
        {
            self.guarding = !self.guarding;
            if !self.guarding {
                if let Some(form) = &mut self.form {
                    form.reset();
                }
            }
            self.relabel();
            self.active = 0;
            self.scroll = 0.;
            self.layout(self.viewport, ctx);
            return;
        }
        self.result = Some(match (index, self.guarding) {
            (1, true) => DialogResult::Discarded,
            (1, false) => DialogResult::Confirmed,
            _ => DialogResult::Cancelled,
        });
        if self.form.is_none() || self.guarding || self.bare() {
            self.close();
        }
    }
    fn count(&self) -> usize {
        if self.guarding || self.kind == Panel::Prompt {
            2
        } else {
            3
        }
    }
    /// The cross alone, or the two below as well.
    fn buttons_shown(&self) -> std::ops::Range<usize> {
        usize::from(self.bare()) * 2..self.count()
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
        // What a phone draws over: controls and text keep clear of it, the panel itself does not.
        let over = covered(v);
        let clear = |side: f32| if side > 0. { side + s.s2 } else { 0. };
        let sides = Insets {
            left: if bottom {
                pad.max(clear(over.left))
            } else {
                pad
            },
            right: if bottom || right {
                pad.max(clear(over.right))
            } else {
                pad
            },
            top: if right { pad.max(clear(over.top)) } else { pad },
            bottom: if bottom || right {
                pad.max(clear(over.bottom))
            } else {
                pad
            },
        };
        self.foot = sides.bottom;
        let width = if bottom {
            v.width
        } else if right {
            (self.size.width() + sides.right - pad).min(v.width * 0.9)
        } else {
            self.size.width().min(v.width * 0.9)
        };
        let grab = if !prompt && (bottom || right) {
            s.s4
        } else {
            0.
        };
        // Commands and names may come from elsewhere and a person decides on them, so all of
        // it is wrapped, never ellipsised, and scrolls when it does not fit.
        let inner_width = (width - sides.left - sides.right).max(1.);
        let title_width = inner_width - if self.count() == 3 { h + s.s2 } else { 0. };
        let copy = copy_size(ctx);
        let title = wrapped(self.heading(), t.type_scale.heading, title_width);
        let description = (!self.description.is_empty() && !self.guarding)
            .then(|| wrapped(&self.description, copy, title_width));
        let text = (!self.body.is_empty() && !self.guarding)
            .then(|| wrapped(&self.body, copy, title_width));
        let title_height = h.max(title.size.height);
        let desc = description.as_ref().map_or(0., |d| d.size.height.max(s.s6));
        let text_height = text.as_ref().map_or(0., |b| {
            b.lines.len() as f32 * (font::line_height(copy) + s.s1)
        });
        self.title_text = Some(title);
        self.description_text = description;
        self.body_text = text;
        let bare = self.bare();
        let footer = match (bare, ctx.compact) {
            (true, _) => 0.,
            (_, true) => 2. * h + s.touch_gap,
            _ => h,
        };
        let fitted = self.form.as_ref().is_some_and(|form| form.fitted);
        let own = match self.body_height {
            _ if self.guarding => 0.,
            height if fitted => height,
            _ if bare && bottom => v.height,
            height if bare && height == 0. => s.s8 * 14.,
            height => height,
        };
        let form_height = if self.guarding || (bare && !fitted) {
            0.
        } else {
            self.form
                .as_mut()
                .map_or(0., |f| f.measure(inner_width, ctx))
        };
        let body = s.s3.max(text_height).max(own).max(form_height);
        let height = if right {
            v.height
        } else {
            let most = v.height - 2. * margin - over.top - if bottom { 0. } else { over.bottom };
            (sides.top + sides.bottom + grab + title_height + desc + body + s.s4 + footer).min(most)
        };
        let r = Rect::new(
            if prompt || right {
                v.right() - margin - if right { 0. } else { over.right } - width
            } else {
                v.center().x - width * 0.5
            },
            if bottom || right {
                v.bottom() - height
            } else if prompt {
                v.bottom() - margin - over.bottom - height
            } else {
                v.center().y - height * 0.5
            },
            width,
            height,
        );
        self.handle = if grab > 0. {
            Rect::new(r.center().x - s.s5, r.y + s.s3, s.s5 * 2., s.s1)
        } else {
            Rect::ZERO
        };
        let r = match self.anchor() {
            Some(control) => place(control, r.size(), Some(v), AnchorPlacement::RightStart, ctx),
            None => r,
        };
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
        let inner = r.inset(sides);
        let header_y = inner.y + grab;
        let end = inner.bottom() - footer - if bare { 0. } else { s.s2 };
        // Leaves the close button's column alone.
        self.text_view = Rect::new(inner.x, header_y, title_width, (end - header_y).max(0.));
        let content = title_height
            + desc
            + if text_height > 0. {
                s.s2 + text_height
            } else {
                0.
            };
        let overflow = content - self.text_view.height;
        self.max_scroll = if overflow > 0.5 { overflow } else { 0. };
        self.scroll = self.scroll.min(self.max_scroll);
        self.title_box = Rect::new(inner.x, header_y - self.scroll, title_width, title_height);
        self.description_box = Rect::new(inner.x, self.title_box.bottom(), inner.width, desc);
        let start = self.description_box.bottom() + s.s2;
        let body_height = if self.max_scroll > 0. && text_height > 0. {
            text_height
        } else {
            (end - start).max(0.)
        };
        self.body_box = Rect::new(inner.x, start, inner.width, body_height);
    }
    fn scroll_by(&mut self, delta: f32) {
        let next = (self.scroll + delta).max(0.).min(self.max_scroll);
        let moved = self.scroll - next;
        self.scroll = next;
        for r in [
            &mut self.title_box,
            &mut self.description_box,
            &mut self.body_box,
        ] {
            r.y += moved;
        }
    }
}
/// How far the system of a phone draws into each side of `v`.
fn covered(v: Rect) -> Insets {
    let (safe, window) = (safe_area(), window_viewport().unwrap_or(v));
    Insets {
        left: (window.x + safe.left - v.x).max(0.),
        right: (v.right() - (window.right() - safe.right)).max(0.),
        top: (window.y + safe.top - v.y).max(0.),
        bottom: (v.bottom() - (window.bottom() - safe.bottom)).max(0.),
    }
}
impl Widget for Dialog {
    fn id(&self) -> WidgetId {
        self.layer.id
    }
    fn wants_tick(&self) -> bool {
        self.open
            && (self.slide.pending()
                || self.scrim.pending()
                || (!self.guarding && self.form.as_ref().is_some_and(|f| f.ticking())))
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
        self.slide.prepare(ctx);
        self.scrim.prepare(ctx);
        let delta = self.offset(ctx);
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let mut copy = vec![
            LayoutNode::new(
                self.text_ids[0],
                printable(self.heading()),
                WidgetRole::Text,
                self.title_box,
            )
            .with_contrast(p.text, p.surface_overlay, false),
        ];
        if !self.description_box.is_empty() {
            copy.push(
                LayoutNode::new(
                    self.text_ids[1],
                    printable(&self.description),
                    WidgetRole::Text,
                    self.description_box,
                )
                .with_contrast(p.muted, p.surface_overlay, false),
            );
        }
        if let Some(form) = self.form.as_mut().filter(|_| !self.guarding) {
            copy.push(form.layout(shifted(self.body_box, delta), ctx));
        } else if !self.guarding && self.kind != Panel::Prompt {
            copy.push(
                LayoutNode::new(
                    self.text_ids[2],
                    "Body",
                    WidgetRole::Container,
                    self.body_box,
                )
                .with_contrast(p.text, p.surface_overlay, false),
            );
        }
        let mut nodes = if self.max_scroll > 0. {
            vec![
                LayoutNode::new(
                    self.text_ids[3],
                    "Message",
                    WidgetRole::Container,
                    self.text_view,
                )
                .with_clip_policy(ClipPolicy::ScrollViewport)
                .with_children(copy),
            ]
        } else {
            copy
        };
        let h = ctx.control_height();
        let r = self.body_box;
        let mut x = r.right();
        let mut y = self.bounds.bottom() - self.foot - h;
        let below: &[usize] = if self.bare() { &[] } else { &[1, 0] };
        for &i in below {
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
            self.action_bounds[2] = Rect::new(r.right() - h, self.text_view.y, h, h);
            let mut close = self.actions[2].layout(self.action_bounds[2], ctx);
            close.label = "Close".into();
            nodes.push(close);
        }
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
                    .named(printable(self.heading()))
                    .described(printable(&self.description)),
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
        if !prompt && self.anchor().is_none() {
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
        let view = shifted(self.text_view, delta);
        c.push_clip(view);
        if let Some(text) = &self.title_text {
            let area = shifted(self.title_box, delta);
            draw_lines(c, text, area, font::line_height(text.font_size), p.text);
        }
        if let Some(text) = &self.description_text {
            let area = shifted(self.description_box, delta);
            draw_lines(c, text, area, font::line_height(text.font_size), p.muted);
        }
        if let Some(text) = &self.body_text {
            let mut area = shifted(self.body_box, delta);
            let step = font::line_height(text.font_size) + t.spacing.s1;
            area.height = text.lines.len() as f32 * step;
            draw_lines(c, text, area, step, p.text);
        }
        c.pop_clip();
        if self.max_scroll > 0. {
            // Shows that there is more to read before deciding.
            let shown = view.height / (view.height + self.max_scroll);
            let height = (view.height * shown).max(t.spacing.s4).min(view.height);
            let y = view.y + (view.height - height) * self.scroll / self.max_scroll;
            c.fill_rounded_rect(
                Rect::new(
                    shifted(self.body_box, delta).right() + t.spacing.s1,
                    y,
                    t.spacing.s1,
                    height,
                ),
                CornerRadii::all(t.radii.pill),
                p.muted,
            );
        }
        for i in self.buttons_shown() {
            let button = &self.actions[i];
            let focused = !self.editing() && i == self.active && ctx.is_focused(self.id());
            button.paint(
                c,
                &UiContext {
                    focused: focused.then(|| button.id()),
                    ..*ctx
                },
            );
        }
        if self.count() == 3 {
            let Point { x, y } = shifted(self.action_bounds[2], delta).center();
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
        if let Some(form) = self.form.as_ref().filter(|_| !self.guarding) {
            form.paint(c, ctx);
        }
        if delta != Point::ZERO {
            c.pop_clip();
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if !self.open || self.guarding {
            return None;
        }
        self.form.as_ref()?.caret(ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.form_action(target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.open {
            return EventResponse::IGNORED;
        }
        let moving = self.slide.0.value() < 1. || self.drag.is_some();
        let motion = self.advance(e, ctx);
        if self.leaving {
            if self.slide.pending() && !ctx.theme.motion.reduced {
                return EventResponse {
                    handled: !matches!(e, Event::Tick { .. }),
                    ..motion
                };
            }
            self.leaving = false;
            self.choose(2, ctx);
            if self.open {
                self.slide.head(0., false);
                self.scrim.head(0., false);
            }
            return EventResponse {
                release_focus: !self.open,
                request_tick: self.open,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        if moving && !matches!(e, Event::Tick { .. }) {
            self.position_actions(Point::ZERO, ctx);
        }
        let response = self.input(e, ctx);
        if !self.open {
            return response;
        }
        if moving || self.drag.is_some() {
            self.position_actions(self.offset(ctx), ctx);
        }
        response.merge(motion)
    }
}
impl Dialog {
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Some(response) = self.form_event(e, ctx) {
            return response;
        }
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
        if let Event::Scroll { pos, delta_y, .. } = *e {
            if self.max_scroll > 0. && self.bounds.contains_half_open(pos) {
                self.scroll_by(delta_y);
                return EventResponse::HANDLED_REPAINT;
            }
            // The page behind keeps still. A body without words is where the app has its own.
            let own = self.body.is_empty() && self.body_box.contains_half_open(pos);
            return EventResponse {
                handled: modal && !own,
                ..EventResponse::IGNORED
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
                Key::PageUp | Key::PageDown if self.max_scroll > 0. => {
                    let line = font::line_height(copy_size(ctx));
                    let page = (self.text_view.height - line).max(line);
                    self.scroll_by(if *key == Key::PageUp { -page } else { page });
                }
                _ if self.bare() => match key {
                    Key::Enter | Key::Character(' ') => self.choose(2, ctx),
                    _ => return EventResponse::IGNORED,
                },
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
        if let Some(response) = self.pull(e, ctx) {
            return response;
        }
        let mut response = EventResponse::IGNORED;
        for i in self.buttons_shown() {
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
    /// The part of a sheet it is pulled out by: what is above its content.
    fn head(&self) -> Rect {
        let b = self.bounds;
        let bottom = self.title_box.bottom().max(self.handle.bottom());
        Rect::new(b.x, b.y, b.width, (bottom - b.y).max(0.))
    }
    fn pull(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let edge = self.edge();
        let along = |p: Point| match edge {
            Some(SheetSide::Right) => Some((p.x, self.bounds.width)),
            Some(SheetSide::Bottom) => Some((p.y, self.bounds.height)),
            None => None,
        };
        match *e {
            Event::PointerDown {
                pos,
                button: crate::MouseButton::Left,
                ..
            } if self.head().contains_half_open(pos)
                && !self.action_bounds[2].contains_half_open(pos) =>
            {
                let (from, _) = along(pos)?;
                self.drag = Some(Pull {
                    from,
                    by: 0.,
                    step: 0.,
                });
                Some(EventResponse::HANDLED_REPAINT)
            }
            Event::PointerMove(pos) => {
                let (at, _) = along(pos)?;
                // This tells a touch host that a finger moves the panel here and scrolls nothing.
                let cursor = crate::input::marks::finger().then_some(match edge {
                    Some(SheetSide::Right) => CursorIcon::ResizeEW,
                    _ => CursorIcon::ResizeNS,
                });
                let Some(drag) = self.drag.as_mut() else {
                    let held = self.head().contains_half_open(pos)
                        && !self.action_bounds[2].contains_half_open(pos);
                    return (held && cursor.is_some()).then_some(EventResponse {
                        handled: true,
                        cursor,
                        ..EventResponse::IGNORED
                    });
                };
                let by = (at - drag.from).max(0.);
                drag.step = by - drag.by;
                drag.by = by;
                Some(EventResponse {
                    cursor,
                    ..EventResponse::HANDLED_REPAINT
                })
            }
            Event::PointerUp { pos, .. } => {
                let drag = self.drag.take()?;
                let (_, size) = along(pos)?;
                let flung = drag.step > ctx.theme.spacing.s2;
                let out = drag.by > size * 0.3 || (flung && drag.by > ctx.theme.spacing.s6);
                self.slide.head(1. - drag.by / size.max(1.), out);
                self.scrim.head(1., out);
                self.leaving = out;
                self.slid = true;
                Some(EventResponse {
                    request_tick: true,
                    ..EventResponse::HANDLED_REPAINT
                })
            }
            Event::FocusLost => {
                let drag = self.drag.take()?;
                let (_, size) = along(Point::ZERO)?;
                self.slide.head(1. - drag.by / size.max(1.), false);
                self.slid = true;
                None
            }
            _ => None,
        }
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
    /// Keeps at least this much height free for content you draw at [`Self::body_bounds`]. A drawer
    /// at the right edge has the height of the window anyway.
    #[must_use]
    pub fn with_body_height(self, height: f32) -> Self {
        Self(self.0.with_body_height(height))
    }
    /// Puts own words on the buttons, see [`Dialog::with_actions`].
    #[must_use]
    pub fn with_actions(self, cancel: impl Into<String>, confirm: impl Into<String>) -> Self {
        Self(self.0.with_actions(cancel, confirm))
    }
    /// Marks the main button as one that destroys something. The keyboard begins on the other one.
    #[must_use]
    pub fn with_danger(self) -> Self {
        Self(self.0.with_danger())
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
