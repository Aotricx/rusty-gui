use super::*;
use crate::scene::ImageData;
use std::sync::Arc;

/// A named preview of one edit to the original picture.
pub struct PhotoEdit {
    name: String,
    picture: Arc<ImageData>,
}
impl PhotoEdit {
    /// Supplies a short label and an aligned preview, in the original aspect ratio.
    pub fn new(name: impl Into<String>, picture: Arc<ImageData>) -> Self {
        Self {
            name: display_text(&name.into()).into_owned(),
            picture,
        }
    }
}

/// Chooses an edit and compares it against the original with a [CompareSlider].
pub struct PhotoPicker {
    column: Column,
    preview: Shared<CompareSlider>,
    edits: Shared<Edits>,
    bounds: Rect,
}
impl PhotoPicker {
    /// Shows the first available edit. An empty collection has no controls.
    pub fn new(original: Arc<ImageData>, edits: impl IntoIterator<Item = PhotoEdit>) -> Self {
        let items: Vec<_> = edits.into_iter().collect();
        let preview =
            shared(CompareSlider::new(original.clone(), original).with_labels("Original", "Edit"));
        let edits = shared(Edits {
            items,
            id: WidgetId::next(),
            selected: 0,
            changed: None,
            pressed: None,
            hover: None,
            cells: vec![],
            cols: 1,
            preview: preview.clone(),
        });
        let mut column = Column::new();
        if !edits.borrow().items.is_empty() {
            edits.borrow_mut().select(0, false);
            column = column
                .push_sized(preview.clone(), Sizing::fill())
                .push_sized(edits.clone(), Sizing::new(Length::Fill, Length::Shrink));
        }
        Self {
            column,
            preview,
            edits,
            bounds: Rect::ZERO,
        }
    }
    /// Choose an edit without sending a change back to the application.
    pub fn select(&mut self, index: usize) {
        self.edits.borrow_mut().select(index, false);
    }
    /// Name of the selected preview.
    pub fn current(&self) -> Option<String> {
        let e = self.edits.borrow();
        e.items.get(e.selected).map(|item| item.name.clone())
    }
    /// Selected index, for looking up the original editing instructions.
    pub fn selected_index(&self) -> Option<usize> {
        let e = self.edits.borrow();
        (!e.items.is_empty()).then_some(e.selected)
    }
    /// Takes the latest user selection once, as a zero-based index.
    pub fn take_changed(&mut self) -> Option<usize> {
        self.edits.borrow_mut().changed.take()
    }
    /// Fraction of the preview showing the original.
    pub fn position(&self) -> f32 {
        self.preview.borrow().position()
    }
}
impl Widget for PhotoPicker {
    fn id(&self) -> WidgetId {
        self.column.id()
    }
    fn wants_tick(&self) -> bool {
        self.column.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let pad = ctx.theme.spacing.s4 * 2.;
        let width = (c.max_width - pad).max(0.);
        let inner = self
            .column
            .measure(Constraints::loose(Size::new(width, c.max_height)), ctx);
        c.constrain(Size::new(
            inner.width.max(ctx.theme.spacing.s8 * 6.) + pad,
            inner.height.max(ctx.control_height()) + pad,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        if self.selected_index().is_none() {
            return LayoutNode::new(self.id(), "No edits available", WidgetRole::Text, r);
        }
        let mut node = self
            .column
            .layout(r.inset(Insets::all(ctx.theme.spacing.s4)), ctx);
        node.bounds = r;
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let corners = CornerRadii::all(t.radii.xxl);
        c.fill_rounded_rect(self.bounds, corners, t.palette.surface);
        c.stroke_rounded_rect(self.bounds, corners, t.border_width(), t.palette.border);
        if self.selected_index().is_none() {
            line_label(
                c,
                self.bounds,
                "No edits available",
                t.type_scale.copy,
                FontWeight::Regular,
                t.palette.muted,
                true,
            );
        } else {
            self.column.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.column.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.column.handle_accessibility_action(id, a, ctx)
    }
}

struct Edits {
    id: WidgetId,
    items: Vec<PhotoEdit>,
    preview: Shared<CompareSlider>,
    selected: usize,
    changed: Option<usize>,
    pressed: Option<usize>,
    hover: Option<usize>,
    cells: Vec<Rect>,
    cols: usize,
}
impl Edits {
    fn select(&mut self, i: usize, user: bool) {
        if let Some(item) = self.items.get(i) {
            if !user {
                self.changed = None;
            } else if self.selected != i {
                self.changed = Some(i);
            }
            self.selected = i;
            self.preview
                .borrow_mut()
                .set_after(item.picture.clone(), &item.name);
        }
    }
    fn grid(&self, width: f32, t: &Theme) -> (usize, f32) {
        let s = t.spacing;
        let cols = (((width + s.touch_gap) / (t.type_scale.copy * 4. + s.touch_gap)).floor()
            as usize)
            .max(1)
            .min(self.items.len().max(1));
        let n = self.items.len().max(1);
        (
            n.div_ceil(n.div_ceil(cols)),
            t.control_heights.touch + s.s2 + t.type_scale.label + s.s2,
        )
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.cells.iter().position(|r| r.contains_half_open(p))
    }
}
impl Widget for Edits {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (cols, h) = self.grid(c.max_width, ctx.theme);
        let gap = ctx.theme.spacing.touch_gap;
        c.constrain(Size::new(
            c.max_width.min(ctx.theme.spacing.s8 * 15.),
            self.items.len().div_ceil(cols) as f32 * (h + gap) - gap,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let gap = t.spacing.touch_gap;
        let (cols, h) = self.grid(r.width, t);
        self.cols = cols;
        self.cells.clear();
        let stride = (r.width + gap) / cols as f32;
        let mut node = LayoutNode::new(self.id, "Choose an edit", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::TabList).named("Choose an edit"));
        for (i, item) in self.items.iter().enumerate() {
            let rect = Rect::new(
                r.x + (i % cols) as f32 * stride,
                r.y + (i / cols) as f32 * (h + gap),
                stride - gap,
                h,
            );
            self.cells.push(rect);
            node.children.push(
                LayoutNode::new(
                    self.id.derived(i as u32),
                    &item.name,
                    WidgetRole::Control,
                    rect,
                )
                .with_semantics(
                    Semantics::new(AccessRole::Tab)
                        .named(&item.name)
                        .selected(i == self.selected)
                        .with_place(i + 1, self.items.len()),
                )
                .with_contrast(t.palette.text, t.palette.surface, false),
            );
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        for (i, (&r, item)) in self.cells.iter().zip(&self.items).enumerate() {
            let selected = i == self.selected;
            let rect = Rect::new(r.x, r.y + s.s1, r.width, t.control_heights.touch + s.s1);
            let corners = CornerRadii::all(t.radii.md);
            let source = Size::new(item.picture.width() as f32, item.picture.height() as f32);
            let inset = if selected { s.s1 } else { 0. };
            let image = rect.inset(Insets::all(inset));
            c.draw_shared_image(
                &item.picture,
                ContentFit::Cover.bounds(source, image),
                image,
                corners.inner(inset),
                1.,
            );
            if self.hover == Some(i) || self.pressed == Some(i) {
                c.fill_rounded_rect(
                    image,
                    corners.inner(inset),
                    p.text
                        .with_alpha(if self.pressed == Some(i) { 0.26 } else { 0.1 }),
                );
            }
            if selected {
                c.stroke_rounded_rect(rect, corners, t.focus_width, p.accent_ink);
                if ctx.is_focus_visible(self.id) {
                    c.draw_focus_ring(rect, corners, t.focus_width, t.focus_offset, p.focus);
                }
            }
            line_label(
                c,
                Rect::new(
                    r.x,
                    rect.bottom() + s.s1,
                    r.width,
                    r.bottom() - rect.bottom() - s.s1,
                ),
                &item.name,
                t.type_scale.label,
                if selected {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Regular
                },
                if selected { p.accent_ink } else { p.text },
                true,
            );
        }
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if matches!(a, AccessAction::Focus | AccessAction::Press) {
            if let Some(i) = (0..self.items.len()).find(|i| self.id.derived(*i as u32) == id) {
                self.select(i, true);
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        crate::widget::keyboard_action(self, id, a, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let last = self.items.len().saturating_sub(1);
        match e {
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let i = self.selected;
                let to = match key {
                    Key::ArrowRight => i + 1,
                    Key::ArrowLeft => i.saturating_sub(1),
                    Key::ArrowUp => i.saturating_sub(self.cols),
                    Key::ArrowDown => i + self.cols,
                    Key::Home => 0,
                    Key::End => last,
                    _ => return EventResponse::IGNORED,
                };
                self.select(to.min(last), true);
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self.hit(*pos);
                if self.pressed.is_none() {
                    return EventResponse::IGNORED;
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed.is_some() => {
                if let Some(i) = self.pressed.take().filter(|&i| Some(i) == self.hit(*pos)) {
                    self.select(i, true);
                }
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(*pos);
                return EventResponse {
                    needs_repaint: old != self.hover,
                    cursor: self.hover.map(|_| crate::input::CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                };
            }
            Event::FocusLost => {
                let reset = self.hover.take().is_some() | self.pressed.take().is_some();
                return EventResponse {
                    needs_repaint: reset,
                    ..EventResponse::IGNORED
                };
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
