//! A displayed document is just pixels. Input is returned to the application.
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, ContentFit, CornerRadii,
    Event, EventResponse, FontWeight, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole, WrappedText, input::CursorIcon, scene::ImageData,
    untrusted::display_text,
};
use std::{collections::VecDeque, sync::Arc};

/// An event delivered to a particular version of the document.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentInput {
    /// Revision passed to [`DocumentFrame::set_frame`].
    pub revision: u64,
    /// Pointer coordinates and scroll distances are in source units. Tab is a departure
    /// notification, including Shift for reverse traversal. FocusLost cancels a drag.
    pub event: Event,
    /// Unused vertical wheel distance in window units for the outer page. If the entire
    /// delta is unused the original event bubbles instead.
    pub residual_y: f32,
}

struct Frame {
    revision: u64,
    pixels: Arc<ImageData>,
    size: Size,
}

/// Host-rendered document viewport. Contains no browser, transport or navigation policy.
/// Drain [`Self::take_input`] after events and layouts. Use one revision for each document,
/// including its successive repaints, and a fresh revision when switching documents.
pub struct DocumentFrame {
    id: WidgetId,
    label: String,
    fallback: String,
    error: Option<String>,
    frame: Option<Frame>,
    bounds: Rect,
    selection: Option<Rect>,
    cursor: Option<CursorIcon>,
    pressed: Option<MouseButton>,
    focused: bool,
    stale_focus: bool,
    scroll: Option<(f32, f32)>,
    input: VecDeque<DocumentInput>,
}

impl DocumentFrame {
    /// Creates an inert placeholder with an accessible name.
    pub fn new(label: impl Into<String>) -> Self {
        let label = display_text(&label.into()).into_owned();
        Self {
            id: WidgetId::next(),
            fallback: label.clone(),
            label,
            error: None,
            frame: None,
            bounds: Rect::ZERO,
            selection: None,
            cursor: None,
            pressed: None,
            focused: false,
            stale_focus: false,
            scroll: None,
            input: VecDeque::new(),
        }
    }
    /// Equivalent text for assistive technology and failed loads.
    #[must_use]
    pub fn with_fallback(mut self, text: impl Into<String>) -> Self {
        self.fallback = display_text(&text.into()).into_owned();
        self
    }
    /// Replace the pixels. Logical size is independent of pixel density.
    pub fn set_frame(&mut self, revision: u64, pixels: Arc<ImageData>, size: Size) {
        if pixels.is_empty()
            || !size.width.is_finite()
            || !size.height.is_finite()
            || size.width <= 0.
            || size.height <= 0.
        {
            self.set_failed("Invalid document frame");
            return;
        }
        if self
            .frame
            .as_ref()
            .is_some_and(|old| old.revision != revision)
        {
            self.clear_frame();
        }
        self.frame = Some(Frame {
            revision,
            pixels,
            size,
        });
        self.error = None;
    }
    /// Stop forwarding input and cancel outstanding interaction with the old revision.
    pub fn clear_frame(&mut self) {
        if self.frame.is_some() {
            self.input.clear();
            self.stale_focus = self.focused;
            self.blur();
        }
        self.frame = None;
        self.error = None;
        self.selection = None;
        self.cursor = None;
        self.scroll = None;
    }
    /// Display an error together with the inert fallback.
    pub fn set_failed(&mut self, reason: impl Into<String>) {
        self.clear_frame();
        self.error = Some(display_text(&reason.into()).into_owned());
    }
    /// Vertical offset and furthest offset in source units. Without metrics the host
    /// receives the whole scroll. Report both as zero for a document that fits.
    pub fn set_metrics(&mut self, offset: f32, limit: f32) {
        let limit = limit.max(0.);
        self.scroll = Some((offset.max(0.).min(limit), limit));
    }
    /// Cursor to request while the pointer is over the displayed image.
    pub fn set_cursor(&mut self, cursor: CursorIcon) {
        self.cursor = Some(cursor);
    }
    /// Highlight a rectangle in source coordinates or clear it.
    pub fn set_selection(&mut self, rect: Option<Rect>) {
        self.selection = rect;
    }
    /// The displayed image, excluding letterboxing.
    #[must_use]
    pub fn frame_bounds(&self) -> Rect {
        self.frame.as_ref().map_or(Rect::ZERO, |f| {
            ContentFit::Contain.bounds(f.size, self.bounds)
        })
    }
    /// Visible selection in logical window coordinates.
    #[must_use]
    pub fn selection_bounds(&self) -> Option<Rect> {
        let s = self.selection?;
        let r = self.frame_bounds();
        let scale = r.width / self.frame.as_ref()?.size.width;
        Rect::new(
            r.x + s.x * scale,
            r.y + s.y * scale,
            s.width * scale,
            s.height * scale,
        )
        .intersection(&r)
    }
    /// Next request, in delivery order. Adjacent motion samples coalesce.
    pub fn take_input(&mut self) -> Option<DocumentInput> {
        self.input.pop_front()
    }
    fn send(&mut self, event: Event, residual_y: f32) {
        let Some(frame) = &self.frame else { return };
        if matches!(event, Event::PointerMove(_))
            && self
                .input
                .back()
                .is_some_and(|i| matches!(i.event, Event::PointerMove(_)))
        {
            self.input.pop_back();
        }
        self.input.push_back(DocumentInput {
            revision: frame.revision,
            event,
            residual_y,
        });
    }
    fn focus(&mut self) {
        self.stale_focus = false;
        if !self.focused && self.frame.is_some() {
            self.focused = true;
            self.send(Event::FocusGained, 0.);
        }
    }
    fn blur(&mut self) {
        if self.focused || self.pressed.is_some() {
            self.send(Event::FocusLost, 0.);
        }
        self.focused = false;
        self.pressed = None;
    }
    fn description(&self) -> String {
        match &self.error {
            Some(reason) => format!("{reason}\n{}", self.fallback),
            None => self.fallback.clone(),
        }
    }
}

impl Widget for DocumentFrame {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let size = self.frame.as_ref().map_or_else(
            || {
                crate::measure_wrapped(
                    &self.description(),
                    ctx.theme.type_scale.copy,
                    FontWeight::Regular,
                    c.max_width,
                )
            },
            |f| f.size,
        );
        let width = if c.max_width.is_finite() {
            c.max_width
        } else {
            size.width
        };
        let height = if self.frame.is_some() {
            size.height * width / size.width
        } else {
            size.height
        };
        c.constrain(Size::new(width, height.max(ctx.control_height()).max(s.s6)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let live = self.frame.is_some();
        if !ctx.is_focused(self.id) {
            self.stale_focus = false;
            self.blur();
        } else if live && !self.stale_focus {
            self.focus();
        }
        let mut sem = Semantics::new(AccessRole::Document)
            .named(&self.label)
            .described(self.description());
        if live {
            sem = sem.with_actions(&[AccessActionKind::Focus]);
        }
        LayoutNode::new(self.id, "DocumentFrame", WidgetRole::Container, r)
            .with_interactive(live)
            .with_semantics(sem)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        if let Some(f) = &self.frame {
            let r = self.frame_bounds();
            c.draw_image(&f.pixels, r, r, CornerRadii::ZERO, 1.);
            if let Some(selection) = self.selection_bounds() {
                c.fill_rect(selection, p.accent.with_alpha(0.2));
            }
            if self.pressed.is_some() {
                c.stroke_rounded_rect(r, CornerRadii::ZERO, t.focus_width, p.muted);
            }
            if ctx.is_focus_visible(self.id) && !self.stale_focus {
                c.draw_focus_ring(r, CornerRadii::ZERO, t.focus_width, t.focus_offset, p.focus);
            }
        } else {
            c.push_clip(self.bounds);
            c.draw_text_wrapped(
                &self.description(),
                self.bounds,
                &WrappedText::new(t.type_scale.copy, FontWeight::Regular, p.text),
            );
            c.pop_clip();
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.id && self.frame.is_some() && matches!(action, AccessAction::Focus) {
            self.focus();
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        EventResponse::IGNORED
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let ignored = EventResponse::IGNORED;
        let Some(f) = &self.frame else { return ignored };
        let r = self.frame_bounds();
        if r.is_empty() {
            self.blur();
            return ignored;
        }
        let scale = f.size.width / r.width;
        let local = |p: Point| Point::new((p.x - r.x) * scale, (p.y - r.y) * scale);
        let mut response = EventResponse::HANDLED_REPAINT;
        let mut residual = 0.;
        let event = match *e {
            Event::PointerDown {
                pos,
                button,
                modifiers,
            } if r.contains_half_open(pos) => {
                self.focus();
                self.pressed = Some(button);
                response.request_focus = true;
                Event::PointerDown {
                    pos: local(pos),
                    button,
                    modifiers,
                }
            }
            Event::PointerMove(pos) if self.pressed.is_some() || r.contains_half_open(pos) => {
                response.cursor = self.cursor;
                response.handled = self.pressed.is_some();
                Event::PointerMove(local(pos))
            }
            Event::PointerUp {
                pos,
                button,
                modifiers,
            } if self.pressed == Some(button) => {
                self.pressed = None;
                Event::PointerUp {
                    pos: local(pos),
                    button,
                    modifiers,
                }
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if r.contains_half_open(pos) => {
                let mut dy = delta_y * scale;
                if let Some((offset, limit)) = &mut self.scroll {
                    let next = (*offset + dy).clamp(0., *limit);
                    dy = next - *offset;
                    *offset = next;
                    residual = delta_y - dy / scale;
                    if dy == 0. && delta_x == 0. {
                        return ignored;
                    }
                }
                Event::Scroll {
                    pos: local(pos),
                    delta_x: delta_x * scale,
                    delta_y: dy,
                    modifiers,
                }
            }
            Event::FocusLost => {
                self.blur();
                return EventResponse {
                    needs_repaint: true,
                    ..ignored
                };
            }
            Event::FocusGained if ctx.is_focused(self.id) => {
                self.focus();
                return ignored;
            }
            Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput(_)
                if ctx.is_focused(self.id) && !self.stale_focus =>
            {
                self.focus();
                if matches!(e, Event::KeyDown { key: Key::Tab, .. }) {
                    response = ignored;
                }
                e.clone()
            }
            _ => return ignored,
        };
        self.send(event, residual);
        response
    }
}
