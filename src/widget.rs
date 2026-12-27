//! Core `Widget` trait, `UiContext`, stable `WidgetId`, and dismissable `LayerStack`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::accessibility::text_edit::{self, TextEdit};
use crate::accessibility::{AccessAction, keyboard_equivalent};
use crate::event::{Event, EventResponse, Modifiers};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::layout::LayoutNode;
use crate::paint::Canvas;
use crate::theme::Theme;

static NEXT_WIDGET_ID: AtomicU64 = AtomicU64::new(1);

/// Stable unique identifier for a widget instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WidgetId(u64);

impl WidgetId {
    /// Allocates a fresh unique widget ID.
    #[must_use]
    pub fn next() -> Self {
        Self(NEXT_WIDGET_ID.fetch_add(1, Ordering::Relaxed))
    }

    /// Creates a deterministic widget ID (useful in tests and fixtures).
    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// Derives a stable synthetic identifier for the `index`-th duplicate of this id.
    ///
    /// Several widgets reuse their own id for row and cell layout nodes; the accessibility tree
    /// uses derived ids so every element stays individually addressable. Derived ids live in the
    /// upper half of the id space and never collide with [`Self::next`].
    #[must_use]
    pub const fn derived(self, index: u32) -> Self {
        Self((1 << 63) | ((self.0 & 0x7FFF_FFFF) << 32) | index as u64)
    }

    /// Returns the raw numeric identifier.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// Shared read-only UI context passed into every widget's measure, layout, paint, and event passes.
#[derive(Debug, Clone, Copy)]
pub struct UiContext<'a> {
    /// Active theme tokens.
    pub theme: &'a Theme,
    /// Currently focused widget, if any.
    pub focused: Option<WidgetId>,
    /// Physical-to-logical scale factor (`1.0` standard, `2.0` Retina).
    pub scale_factor: f32,
    /// `true` when operating in compact / touch mode (44px minimum targets).
    pub compact: bool,
    /// `true` when focus was activated via keyboard navigation (`:focus-visible`).
    ///
    /// Non-text controls (buttons, tabs, charts, cards) only draw focus rings when
    /// `focus_visible` is `true`, keeping pointer clicks calm and outline-free.
    pub focus_visible: bool,
}

impl<'a> UiContext<'a> {
    /// Returns `true` if `id` currently holds keyboard focus.
    #[must_use]
    pub fn is_focused(&self, id: WidgetId) -> bool {
        self.focused == Some(id)
    }

    /// Returns `true` if `id` holds keyboard-visible focus (`:focus-visible`) and should
    /// display an outer keyboard focus ring.
    #[must_use]
    pub fn is_focus_visible(&self, id: WidgetId) -> bool {
        self.focus_visible && self.focused == Some(id)
    }

    /// Standard control height for desktop vs compact/touch mode.
    #[must_use]
    pub fn control_height(&self) -> f32 {
        if self.compact {
            self.theme.control_heights.touch
        } else {
            self.theme.control_heights.md
        }
    }
}

/// Core trait implemented by every widget in `rusty-gui`.
pub trait Widget {
    /// Returns this widget's stable identifier.
    fn id(&self) -> WidgetId;

    /// Measures the desired size of this widget within `constraints`.
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size;

    /// Assigns `bounds` to this widget and returns its `LayoutNode` for automated probes.
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode;

    /// Renders this widget onto `canvas`.
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>);

    /// Handles an incoming UI event.
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse;

    /// Optional logical rectangle of the active text caret or IME composition anchor,
    /// used by native hosts to position IME candidate windows.
    fn ime_cursor_rect(&self, _ctx: &UiContext<'_>) -> Option<Rect> {
        None
    }

    /// Whether this widget (or any descendant) is animating and needs `Event::Tick` frames.
    ///
    /// Hosts poll this after every layout pass, so an animation discovered during layout
    /// arms frames without waiting for another input event. Defaults to `false`; idle
    /// windows therefore stay at zero frames. Containers must forward to their children.
    fn wants_tick(&self) -> bool {
        false
    }

    /// How often, in milliseconds, the ticks `wants_tick` asks for must arrive, when that is
    /// slower than a display frame. `None` (the default) means every frame while something
    /// moves, and about 12 times a second once ticks have changed nothing for a while, as between two
    /// blinks of a caret. A widget that must hear of every frame even then returns a small number.
    ///
    /// A window whose only animation is slow (a 12 fps backdrop) returns its period here so the
    /// host wakes at that rate instead of 60 times a second. Hosts read it from the root widget
    /// after each layout and event, so a root that also hosts faster animations must return `None` while
    /// any of them runs.
    fn tick_interval_ms(&self) -> Option<f32> {
        None
    }

    /// Whether something in this widget should take all the width there is, such as a child of a
    /// [`Row`](crate::widgets::Row) with [`Sizing::fill`](crate::layout_engine::Sizing::fill).
    ///
    /// A [`Column`](crate::widgets::Column) then gives it its whole width, although
    /// [`Self::measure`] tells the least it needs. A widget around another one hands the question on.
    fn fills_width(&self) -> bool {
        false
    }

    /// Performs an assistive-technology `action` aimed at the accessibility node `target`.
    ///
    /// The default implementation handles actions aimed at this widget's own [`Self::id`] by
    /// replaying the equivalent keyboard input while presenting the widget as focused: `Press`
    /// acts like Enter, `Increment`/`Decrement` like ArrowUp/ArrowDown, `Expand`/`Collapse` like
    /// ArrowRight/ArrowLeft, and `Focus` requests keyboard focus. Text edits reach the editor as
    /// typing does. Actions aimed at other ids are
    /// [`EventResponse::IGNORED`]. Container widgets must forward the call to their children;
    /// widgets that expose several accessibility nodes or accept `SetValue` override it.
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        keyboard_action(self, target, action, ctx)
    }
}

/// A boxed widget is a widget, so wrappers such as [`Kept`](crate::widgets::Kept) can hold a
/// `Box<dyn Widget>`.
impl<W: Widget + ?Sized> Widget for Box<W> {
    fn id(&self) -> WidgetId {
        (**self).id()
    }
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        (**self).measure(constraints, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        (**self).layout(bounds, ctx)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        (**self).paint(canvas, ctx);
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        (**self).handle_event(event, ctx)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        (**self).ime_cursor_rect(ctx)
    }
    fn wants_tick(&self) -> bool {
        (**self).wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        (**self).tick_interval_ms()
    }
    fn fills_width(&self) -> bool {
        (**self).fills_width()
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        (**self).handle_accessibility_action(target, action, ctx)
    }
}

/// A widget that the application and a container hold together, see [`shared`].
pub type Shared<W> = Rc<RefCell<W>>;

/// Makes a widget that can go into a container and be read and changed from outside afterwards.
///
/// [`Column`](crate::widgets::Column) and the other containers take their children. Put a clone of
/// the handle in and keep the other one:
///
/// ```
/// use rusty_gui::prelude::*;
///
/// let name = shared(TextBox::new());
/// let page = Column::new().push(FormRow::new("Name", name.clone()));
/// name.borrow_mut().set_value("Ada");
/// assert_eq!(name.borrow().value(), "Ada");
/// ```
///
/// Borrow it only for as long as you need it. A borrow that is still there when the window lays
/// out, paints or handles an event makes the program panic.
pub fn shared<W: Widget>(widget: W) -> Shared<W> {
    Rc::new(RefCell::new(widget))
}

/// Every call borrows the widget for as long as it takes.
impl<W: Widget + ?Sized> Widget for Shared<W> {
    fn id(&self) -> WidgetId {
        self.borrow().id()
    }
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        self.borrow().measure(constraints, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.borrow_mut().layout(bounds, ctx)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.borrow().paint(canvas, ctx);
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.borrow_mut().handle_event(event, ctx)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.borrow().ime_cursor_rect(ctx)
    }
    fn wants_tick(&self) -> bool {
        self.borrow().wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.borrow().tick_interval_ms()
    }
    fn fills_width(&self) -> bool {
        self.borrow().fills_width()
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.borrow_mut()
            .handle_accessibility_action(target, action, ctx)
    }
}

/// A widget that follows what the application knows, see [`follow`].
pub struct Following<W> {
    inner: RefCell<(W, Update<W>)>,
}
type Update<W> = Box<dyn FnMut(&mut W)>;

/// Keeps a widget up to date by itself: `update` runs before the widget is measured and placed,
/// which is after every event the window handles.
///
/// The text of a button or a line that says how things stand needs no code in
/// [`WindowRoot::on_event`](crate::widgets::WindowRoot::on_event) this way:
///
/// ```
/// use rusty_gui::prelude::*;
///
/// let field = shared(TextBox::new());
/// let count = {
///     let field = field.clone();
///     follow(Text::new(""), move |line| {
///         line.set_text(format!("{} letters", field.borrow().value().chars().count()));
///     })
/// };
/// let page = Column::new().push(field).push(count);
/// # drop(page);
/// ```
///
/// Only read in `update`, and keep it short. It must not borrow a widget it stands in. To ask the
/// widget what happened to it, follow a clone of its [`shared`] handle.
pub fn follow<W: Widget>(widget: W, update: impl FnMut(&mut W) + 'static) -> Following<W> {
    Following {
        inner: RefCell::new((widget, Box::new(update))),
    }
}
impl<W: Widget> Following<W> {
    fn update(&self) {
        let (widget, update) = &mut *self.inner.borrow_mut();
        update(widget);
    }
}
impl<W: Widget> Widget for Following<W> {
    fn id(&self) -> WidgetId {
        self.inner.borrow().0.id()
    }
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        self.update();
        self.inner.borrow().0.measure(constraints, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.update();
        self.inner.get_mut().0.layout(bounds, ctx)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.inner.borrow().0.paint(canvas, ctx);
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.inner.get_mut().0.handle_event(event, ctx)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.inner.borrow().0.ime_cursor_rect(ctx)
    }
    fn wants_tick(&self) -> bool {
        self.inner.borrow().0.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.inner.borrow().0.tick_interval_ms()
    }
    fn fills_width(&self) -> bool {
        self.inner.borrow().0.fills_width()
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let widget = &mut self.inner.get_mut().0;
        widget.handle_accessibility_action(target, action, ctx)
    }
}

/// Replays `action` as the equivalent keyboard input when it targets `widget` itself.
///
/// This is the default behavior of [`Widget::handle_accessibility_action`]; widgets that override
/// the method for extra actions (`SetValue`, child nodes) call it for everything else.
pub fn keyboard_action<W: Widget + ?Sized>(
    widget: &mut W,
    target: WidgetId,
    action: &AccessAction,
    ctx: &UiContext<'_>,
) -> EventResponse {
    if target != widget.id() {
        return EventResponse::IGNORED;
    }
    if matches!(action, AccessAction::Focus) {
        return EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
    }
    let focused_ctx = UiContext {
        focused: Some(target),
        ..*ctx
    };
    if let Some(edit) = TextEdit::of(action) {
        let (response, accepted) = text_edit::deliver(target, vec![edit], |event| {
            widget.handle_event(event, &focused_ctx)
        });
        let accepted = accepted == Some(true);
        return EventResponse {
            handled: accepted,
            request_focus: accepted,
            ..response
        };
    }
    let Some(key) = keyboard_equivalent(action) else {
        return EventResponse::IGNORED;
    };
    let mut response = widget.handle_event(
        &Event::KeyDown {
            keypad: false,
            key,
            modifiers: Modifiers::default(),
        },
        &focused_ctx,
    );
    response.request_focus |= response.handled;
    response
}

/// Replays a primary-button click at `pos`, the pointer equivalent of `Press` for widgets that
/// expose several accessibility nodes (tabs, rows, menu items).
pub fn pointer_action<W: Widget + ?Sized>(
    widget: &mut W,
    pos: Point,
    ctx: &UiContext<'_>,
) -> EventResponse {
    let modifiers = Modifiers::default();
    let button = crate::event::MouseButton::Left;
    let down = widget.handle_event(
        &Event::PointerDown {
            pos,
            button,
            modifiers,
        },
        ctx,
    );
    let up = widget.handle_event(
        &Event::PointerUp {
            pos,
            button,
            modifiers,
        },
        ctx,
    );
    let mut merged = down.merge(up);
    merged.request_focus |= down.request_focus || merged.handled;
    merged
}

/// Kind of dismissable overlay registered on `LayerStack`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    /// Anchored popover or menu.
    Popover,
    /// Blocking modal dialog or sheet.
    Modal,
    /// Passive tooltip (never absorbs presses).
    Passive,
}

/// A single active overlay entry on `LayerStack`.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerEntry {
    /// Identifier of the overlay widget.
    pub id: WidgetId,
    /// Layer behavior kind.
    pub kind: LayerKind,
    /// Bounding boxes considered "inside" this layer (popover + trigger).
    pub inside_rects: Vec<Rect>,
    /// Whether Escape dismisses this layer.
    pub dismiss_on_escape: bool,
    /// Whether an outside pointer-down dismisses this layer.
    pub dismiss_on_outside: bool,
}

/// Unified overlay dismiss stack ensuring Escape and outside-press dismiss only the topmost layer.
#[derive(Debug, Default, Clone)]
pub struct LayerStack {
    layers: Vec<LayerEntry>,
}

impl LayerStack {
    /// Creates an empty layer stack.
    #[must_use]
    pub fn new() -> Self {
        Self { layers: Vec::new() }
    }

    /// Pushes or updates a layer at the top of the stack.
    pub fn push(&mut self, entry: LayerEntry) {
        self.remove(entry.id);
        self.layers.push(entry);
    }

    /// Removes a layer by ID.
    pub fn remove(&mut self, id: WidgetId) {
        self.layers.retain(|l| l.id != id);
    }

    fn interactive(&self) -> impl Iterator<Item = &LayerEntry> {
        self.layers
            .iter()
            .rev()
            .filter(|l| l.kind != LayerKind::Passive)
    }

    /// Returns the topmost non-passive layer ID, if any.
    #[must_use]
    pub fn top_interactive(&self) -> Option<WidgetId> {
        self.interactive().next().map(|l| l.id)
    }

    /// Evaluates an Escape key press, returning the layer ID to dismiss (if any).
    ///
    /// Only the topmost interactive layer is considered: a non-dismissible top modal blocks
    /// Escape from reaching layers beneath it.
    #[must_use]
    pub fn handle_escape(&self) -> Option<WidgetId> {
        let top = self.interactive().next()?;
        top.dismiss_on_escape.then_some(top.id)
    }

    /// Evaluates a pointer-down at `pos`, returning `(dismissed_layer_id, consume_click)`.
    #[must_use]
    pub fn handle_pointer_down(&self, pos: Point) -> (Option<WidgetId>, bool) {
        let mut layers = self.interactive();
        let Some(top) = layers.next() else {
            return (None, false);
        };
        if top.inside_rects.iter().any(|r| r.contains_half_open(pos)) {
            return (None, false);
        }
        if top.dismiss_on_outside {
            let consume = top.kind == LayerKind::Modal || layers.next().is_some();
            (Some(top.id), consume)
        } else {
            (None, top.kind == LayerKind::Modal)
        }
    }
}
