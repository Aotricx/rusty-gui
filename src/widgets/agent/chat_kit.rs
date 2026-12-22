//! Shared plumbing for the conversation widgets: roving target sets, text helpers, popups.

use crate::widgets::dialog::{Layer, place, surface};
use crate::{
    AccessAction, Canvas, Color, CornerRadii, Event, EventResponse, FontWeight, Key, LayerKind,
    LayerStack, MouseButton, Point, Rect, Size, UiContext, Widget, WidgetId, font,
    input::CursorIcon, overlay::AnchorPlacement, widget::pointer_action,
};
use std::{cell::RefCell, rc::Rc};

/// Returns a context whose focus is `child` while `own` holds focus (routing focus downwards).
pub(super) fn child_ctx<'a>(
    ctx: &UiContext<'a>,
    own: WidgetId,
    child: Option<WidgetId>,
) -> UiContext<'a> {
    if ctx.is_focused(own) {
        UiContext {
            focused: child,
            ..*ctx
        }
    } else {
        *ctx
    }
}

/// Minimum gap between adjacent interactive targets.
pub(super) fn gap(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.spacing.touch_gap
    } else {
        ctx.theme.spacing.s1
    }
}

/// Width of `text` at `size`.
pub(super) fn text_w(text: &str, size: f32, weight: FontWeight) -> f32 {
    font::measure_text(text, size, weight).width
}

/// Draws single-line text vertically centered in `r`, clipped to it.
pub(super) fn text_in(
    c: &mut Canvas<'_>,
    r: Rect,
    text: &str,
    size: f32,
    weight: FontWeight,
    ink: Color,
    center: bool,
) {
    crate::widgets::line_label(c, r, text, size, weight, ink, center);
}

/// Draws a square icon centered in `r`.
pub(super) fn icon_in(
    c: &mut Canvas<'_>,
    r: Rect,
    name: crate::IconName,
    ink: Color,
    ctx: &UiContext<'_>,
) {
    let side = ctx.theme.spacing.s5;
    let b = Rect::new(
        r.center().x - side * 0.5,
        r.center().y - side * 0.5,
        side,
        side,
    );
    crate::widgets::icon::symbol(c, b, name, ink, ctx);
}

/// Fill for a ghost control in the given pointer state.
pub(super) fn state_fill(ctx: &UiContext<'_>, hover: bool, down: bool, selected: bool) -> Color {
    let p = &ctx.theme.palette;
    if down {
        p.press
    } else if selected {
        p.selected
    } else if hover {
        p.hover
    } else {
        p.surface.with_alpha(0.)
    }
}

/// A flat set of focusable pointer targets with roving keyboard focus.
#[derive(Debug, Default)]
pub(super) struct Targets {
    pub ids: Vec<WidgetId>,
    pub rects: Vec<Rect>,
    pub enabled: Vec<bool>,
    pub hover: Option<usize>,
    pub pressed: Option<usize>,
    pub active: Option<usize>,
}

impl Targets {
    pub fn set(&mut self, rects: Vec<Rect>, enabled: Vec<bool>) {
        while self.ids.len() < rects.len() {
            self.ids.push(WidgetId::next());
        }
        self.ids.truncate(rects.len());
        let n = rects.len();
        self.rects = rects;
        self.enabled = enabled;
        for slot in [&mut self.hover, &mut self.pressed, &mut self.active] {
            if slot.is_some_and(|i| i >= n) {
                *slot = None;
            }
        }
    }
    /// Follows a list whose items moved: `before[i]` is where item `i` used to stand, if it was
    /// there. Identity, geometry, hover, press and focus stay with their item.
    pub fn reorder(&mut self, before: &[Option<usize>]) {
        let was = std::mem::take(self);
        self.ids = before
            .iter()
            .map(|b| {
                b.and_then(|b| was.ids.get(b).copied())
                    .unwrap_or_else(WidgetId::next)
            })
            .collect();
        self.rects = before
            .iter()
            .map(|b| {
                b.and_then(|b| was.rects.get(b).copied())
                    .unwrap_or(Rect::ZERO)
            })
            .collect();
        self.enabled = before
            .iter()
            .map(|b| b.and_then(|b| was.enabled.get(b).copied()).unwrap_or(true))
            .collect();
        let moved = |slot: Option<usize>| {
            slot.and_then(|slot| before.iter().position(|b| *b == Some(slot)))
        };
        self.hover = moved(was.hover);
        self.pressed = moved(was.pressed);
        self.active = moved(was.active);
    }
    pub fn len(&self) -> usize {
        self.rects.len()
    }
    pub fn hit(&self, p: Point) -> Option<usize> {
        (0..self.len()).find(|&i| self.enabled[i] && self.rects[i].contains_half_open(p))
    }
    fn first(&self) -> Option<usize> {
        (0..self.len()).find(|&i| self.enabled[i])
    }
    fn last(&self) -> Option<usize> {
        (0..self.len()).rev().find(|&i| self.enabled[i])
    }
    /// The keyboard-active target (defaults to the first enabled one).
    pub fn current(&self) -> Option<usize> {
        self.active.filter(|&i| self.enabled[i]).or(self.first())
    }
    pub fn focus_edge(&mut self, first: bool) {
        self.active = if first { self.first() } else { self.last() };
    }
    pub fn clear_focus(&mut self) {
        self.active = None;
        self.hover = None;
        self.pressed = None;
    }
    pub fn focused_id(&self, own: WidgetId, ctx: &UiContext<'_>) -> Option<WidgetId> {
        if ctx.is_focused(own) {
            self.current().map(|i| self.ids[i])
        } else {
            None
        }
    }
    fn step(&self, from: usize, forward: bool) -> Option<usize> {
        if forward {
            (from + 1..self.len()).find(|&i| self.enabled[i])
        } else {
            (0..from).rev().find(|&i| self.enabled[i])
        }
    }
    pub fn ring(
        &self,
        c: &mut Canvas<'_>,
        i: usize,
        radii: CornerRadii,
        own: WidgetId,
        ctx: &UiContext<'_>,
    ) {
        if ctx.is_focus_visible(own) && self.current() == Some(i) {
            let t = ctx.theme;
            c.draw_focus_ring(
                self.rects[i],
                radii,
                t.focus_width,
                t.focus_offset,
                t.palette.focus,
            );
        }
    }
    /// Handles pointer and keyboard input. Returns the activated target, if any.
    pub fn handle(
        &mut self,
        e: &Event,
        own: WidgetId,
        ctx: &UiContext<'_>,
        horizontal: bool,
    ) -> (EventResponse, Option<usize>) {
        let repaint = EventResponse::HANDLED_REPAINT;
        let none = (EventResponse::IGNORED, None);
        match *e {
            Event::PointerMove(p) => {
                let h = self.hit(p);
                let changed = h != self.hover;
                self.hover = h;
                (
                    EventResponse {
                        needs_repaint: changed,
                        cursor: h.map(|_| CursorIcon::Pointer),
                        ..EventResponse::IGNORED
                    },
                    None,
                )
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => match self.hit(pos) {
                Some(i) => {
                    self.hover = Some(i);
                    self.pressed = Some(i);
                    self.active = Some(i);
                    (
                        EventResponse {
                            request_focus: true,
                            ..repaint
                        },
                        None,
                    )
                }
                None => none,
            },
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => match self.pressed.take() {
                Some(i) => (repaint, (self.hit(pos) == Some(i)).then_some(i)),
                None => none,
            },
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(own) => {
                let Some(cur) = self.current() else {
                    return none;
                };
                let (back, fwd) = if horizontal {
                    (Key::ArrowLeft, Key::ArrowRight)
                } else {
                    (Key::ArrowUp, Key::ArrowDown)
                };
                let next = match key {
                    k if k == fwd => self.step(cur, true),
                    k if k == back => self.step(cur, false),
                    Key::Home => self.first(),
                    Key::End => self.last(),
                    Key::Tab => {
                        let n = self.step(cur, !modifiers.shift);
                        if n.is_none() {
                            return none;
                        }
                        n
                    }
                    Key::Enter | Key::Character(' ') => return (repaint, Some(cur)),
                    _ => return none,
                };
                if let Some(n) = next {
                    self.active = Some(n);
                }
                (repaint, None)
            }
            Event::FocusLost => {
                self.clear_focus();
                (
                    EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    },
                    None,
                )
            }
            _ => none,
        }
    }
    /// Index of the target with accessibility id `id`.
    pub fn index_of(&self, id: WidgetId) -> Option<usize> {
        self.ids.iter().position(|&i| i == id)
    }
}

/// Replays an assistive-technology `Press` on a sub-part as a click at `center`.
pub(super) fn part_action<W: Widget + ?Sized>(
    widget: &mut W,
    center: Point,
    action: &AccessAction,
    ctx: &UiContext<'_>,
) -> EventResponse {
    match action {
        AccessAction::Press => pointer_action(widget, center, ctx),
        AccessAction::Focus => EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        },
        _ => EventResponse::IGNORED,
    }
}

/// An anchored popup surface registered on a [`LayerStack`].
pub(super) struct Pop {
    layer: Layer,
    rect: Option<Rect>,
}

impl Pop {
    pub fn new() -> Self {
        Self {
            layer: Layer::new(),
            rect: None,
        }
    }
    pub fn bind(&mut self, stack: Rc<RefCell<LayerStack>>) {
        self.layer.bind(stack);
    }
    pub fn id(&self) -> WidgetId {
        self.layer.id
    }
    pub fn rect(&self) -> Option<Rect> {
        self.rect
    }
    pub fn is_open(&self) -> bool {
        self.rect.is_some()
    }
    pub fn is_top(&self) -> bool {
        self.layer.top()
    }
    /// Positions the popup next to `anchor` and registers it.
    pub fn open(
        &mut self,
        anchor: Rect,
        size: Size,
        viewport: Option<Rect>,
        placement: AnchorPlacement,
        kind: LayerKind,
        ctx: &UiContext<'_>,
    ) -> Rect {
        let r = place(anchor, size, viewport, placement, ctx);
        self.layer.register(kind, vec![anchor, r], true);
        self.rect = Some(r);
        r
    }
    pub fn close(&mut self) {
        self.layer.remove();
        self.rect = None;
    }
    /// Escape / outside-press dismissal of this layer when it is on top.
    pub fn dismissal(&mut self, e: &Event) -> Option<EventResponse> {
        if self.rect.is_none() || !self.layer.top() {
            return None;
        }
        let r = self.layer.dismissal(e)?;
        self.close();
        Some(r)
    }
    pub fn paint_surface(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if let Some(r) = self.rect {
            surface(c, r, CornerRadii::all(ctx.theme.radii.lg), 3, ctx);
        }
    }
}

impl std::fmt::Debug for Pop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pop").field("rect", &self.rect).finish()
    }
}

/// Greedy word wrap to at most `max_lines` lines of `width`; the last line is ellipsized.
pub(super) fn wrap_lines(
    text: &str,
    size: f32,
    weight: FontWeight,
    width: f32,
    max_lines: usize,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let trial = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if text_w(&trial, size, weight) <= width || cur.is_empty() {
            cur = trial;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines
}

/// Host an `http(s)` URL really leads to (`https://www.example.com/a` → `example.com`), empty
/// for anything else.
pub(super) fn host_of(url: &str) -> String {
    let host = crate::untrusted::display_host(url).unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

/// `host` cut from the front to fit `width`: the end of a host is the part that says who runs it.
pub(super) fn clip_host(host: &str, width: f32, size: f32, weight: FontWeight) -> String {
    if text_w(host, size, weight) <= width {
        return host.to_owned();
    }
    host.char_indices()
        .skip(1)
        .map(|(i, _)| format!("…{}", &host[i..]))
        .find(|short| text_w(short, size, weight) <= width)
        .unwrap_or_else(|| "…".to_owned())
}

/// Compact count (`1234` → `1.2k`), used for tokens and for reactions.
pub(super) fn fmt_tokens(n: u64) -> String {
    let trim = |v: f64, unit: &str| {
        let s = format!("{v:.1}");
        let s = s.strip_suffix(".0").unwrap_or(&s);
        format!("{s}{unit}")
    };
    // What would round to 1000k is a million already.
    if n >= 999_950 {
        trim(n as f64 / 1_000_000., "M")
    } else if n >= 1_000 {
        trim(n as f64 / 1_000., "k")
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_short_and_never_a_thousand_of_a_unit() {
        for (n, short) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1k"),
            (1_550, "1.6k"),
            (999_949, "999.9k"),
            (999_999, "1M"),
            (4_294_967_295, "4295M"),
        ] {
            assert_eq!(fmt_tokens(n), short);
        }
    }
}
