//! Reorderable rows and a native file or text drop target.
use super::{Control, copy_size, label, pick_list::RowWheel};
use crate::{
    Canvas, Color, Constraints, CornerRadii, DragPhase, DropPayload, Event, EventResponse,
    FontWeight, IconName, Insets, Key, LayoutNode, MouseButton, Point, Rect, Size, UiContext,
    Widget, WidgetId, WidgetRole, font, widgets::draw_icon,
};

/// A reorderable entry. Identity travels with the entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragItem {
    /// Stable application identifier.
    pub id: String,
    /// Main label.
    pub title: String,
    /// Optional second line.
    pub subtitle: Option<String>,
    /// Optional trailing tag.
    pub badge: Option<String>,
}
impl DragItem {
    /// Creates a single-line entry.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            badge: None,
        }
    }
    /// Adds detail below the title.
    #[must_use]
    pub fn with_subtitle(mut self, value: impl Into<String>) -> Self {
        self.subtitle = Some(value.into());
        self
    }
    /// Adds a trailing tag.
    #[must_use]
    pub fn with_badge(mut self, value: impl Into<String>) -> Self {
        self.badge = Some(value.into());
        self
    }
}

/// A single-selection list. Drag a row or use Alt+Up/Down to move it.
pub struct DragList {
    control: Control,
    items: Vec<DragItem>,
    ids: Vec<WidgetId>,
    selected: Option<usize>,
    hover: Option<usize>,
    drag: Option<(usize, usize)>,
    reordered: Option<(usize, usize)>,
    first: usize,
    visible: usize,
    stride: f32,
    gap: f32,
    wheel: RowWheel,
}
impl DragList {
    /// Builds a list with the first row selected, if present.
    pub fn new(items: impl IntoIterator<Item = DragItem>) -> Self {
        let items: Vec<_> = items.into_iter().collect();
        Self {
            control: Control::new(),
            ids: items.iter().map(|_| WidgetId::next()).collect(),
            selected: (!items.is_empty()).then_some(0),
            items,
            hover: None,
            drag: None,
            reordered: None,
            first: 0,
            visible: 0,
            stride: 0.,
            gap: 0.,
            wheel: RowWheel::default(),
        }
    }
    /// Entries in their current order.
    #[must_use]
    pub fn items(&self) -> &[DragItem] {
        &self.items
    }
    /// Selected row in the current order.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    /// Takes the latest move as (original index, final index).
    pub fn take_reordered(&mut self) -> Option<(usize, usize)> {
        self.reordered.take()
    }
    /// Disables input and cancels an in-progress drag.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.control.disabled = disabled;
        if disabled {
            self.drag = None;
            self.hover = None;
            self.wheel = RowWheel::default();
        }
    }
    /// Sets the initial disabled state.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.set_disabled(disabled);
        self
    }

    fn height(&self, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let text = font::line_height(copy_size(ctx))
            + if self.items.iter().any(|i| i.subtitle.is_some()) {
                font::line_height(t.type_scale.label)
            } else {
                0.
            };
        ctx.control_height().max(text + 2. * t.spacing.s2)
    }
    fn spacing(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s1
        }
    }
    fn rows(&self) -> std::ops::Range<usize> {
        self.first..self.first + self.visible
    }
    fn row(&self, i: usize) -> Rect {
        let r = self.control.bounds;
        Rect::new(
            r.x,
            r.y + (i - self.first) as f32 * self.stride,
            r.width,
            self.stride - self.gap,
        )
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.rows().find(|&i| self.row(i).contains_half_open(p))
    }
    fn select(&mut self, to: usize, reorder: bool) {
        if let Some(from) = self.selected.filter(|&i| reorder && i != to) {
            let item = self.items.remove(from);
            let id = self.ids.remove(from);
            self.items.insert(to, item);
            self.ids.insert(to, id);
            self.reordered = Some((from, to));
        }
        self.selected = Some(to);
        self.first = self
            .first
            .min(to)
            .max((to + 1).saturating_sub(self.visible.max(1)));
    }
    fn colors(&self, i: usize, ctx: &UiContext<'_>) -> (Color, Color) {
        let p = &ctx.theme.palette;
        if self.control.disabled {
            return (p.muted, p.surface_sunken);
        }
        let bg = if self.drag.is_some_and(|(from, _)| i == from) {
            p.press
        } else if self.hover == Some(i) {
            p.hover
        } else if self.selected == Some(i) {
            p.selected
        } else {
            p.surface
        };
        (p.text, bg)
    }
}
fn row_text(
    c: &mut Canvas<'_>,
    rect: Rect,
    text: &str,
    size: f32,
    ink: Color,
    ctx: &UiContext<'_>,
) {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        c.push_clip(rect);
        let origin = Point::new(rect.x, rect.center().y - font::line_height(size) * 0.5);
        let painted = font::draw_fallback_line(
            c,
            text,
            origin,
            size,
            FontWeight::Medium,
            ink,
            ctx.scale_factor,
        );
        c.pop_clip();
        if painted {
            return;
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = ctx;
    label(c, rect, text, size, ink, false);
}
impl Widget for DragList {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let n = self.items.len();
        c.constrain(Size::new(
            ctx.theme.spacing.s8 * 10.,
            self.height(ctx) * n as f32 + Self::spacing(ctx) * n.saturating_sub(1) as f32,
        ))
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = bounds;
        self.gap = Self::spacing(ctx);
        self.stride = self.height(ctx) + self.gap;
        self.visible =
            (((bounds.height + self.gap) / self.stride).floor() as usize).min(self.items.len());
        self.first = self.first.min(self.items.len() - self.visible);
        let mut root = LayoutNode::new(self.id(), "Reorder", WidgetRole::Container, bounds);
        for i in self.rows() {
            let (fg, bg) = self.colors(i, ctx);
            root.children.push(
                LayoutNode::new(
                    self.ids[i],
                    &self.items[i].title,
                    WidgetRole::Control,
                    self.row(i),
                )
                .with_interactive(!self.control.disabled)
                .with_contrast(fg, bg, false),
            );
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let radii = CornerRadii::all(t.radii.md);
        for i in self.rows() {
            let r = self.row(i);
            let (fg, bg) = self.colors(i, ctx);
            c.fill_rounded_rect(r, radii, bg);
            c.stroke_rounded_rect(
                r,
                radii,
                t.border_width(),
                if self.control.disabled {
                    p.border_subtle
                } else {
                    p.control_border(self.hover == Some(i))
                },
            );
            c.push_clip(r);
            let mut text = r.inset(Insets::symmetric(s.s3, 0.));
            let y = r.center().y;
            let active = self.selected == Some(i) && !self.control.disabled;
            if active {
                c.fill_rounded_rect(
                    Rect::new(r.x + s.s1, y - s.s2, t.focus_width, 2. * s.s2),
                    CornerRadii::all(t.radii.pill),
                    p.accent_ink,
                );
            }
            for x in [text.x + s.s1, text.x + s.s2] {
                for dy in [-s.s1, 0., s.s1] {
                    c.fill_circle(Point::new(x, y + dy), t.focus_width * 0.5, p.muted);
                }
            }
            text.x += s.s5;
            text.width = (text.width - s.s5).max(0.);
            let item = &self.items[i];
            if let Some(badge) = &item.badge {
                let w =
                    font::measure_text(badge, t.type_scale.label, FontWeight::Medium).width + s.s4;
                if w < text.width * 0.5 {
                    let h = t.control_heights.xs;
                    let tag = Rect::new(text.right() - w, y - h * 0.5, w, h);
                    c.fill_rounded_rect(tag, CornerRadii::all(t.radii.pill), p.surface_sunken);
                    label(c, tag, badge, t.type_scale.label, p.muted, true);
                    text.width -= w + s.s2;
                }
            }
            if let Some(detail) = &item.subtitle {
                let h = font::line_height(copy_size(ctx));
                let sub = font::line_height(t.type_scale.label);
                text.y = y - (h + sub) * 0.5;
                text.height = h;
                row_text(
                    c,
                    Rect::new(text.x, text.bottom(), text.width, sub),
                    detail,
                    t.type_scale.label,
                    p.muted,
                    ctx,
                );
            }
            row_text(c, text, &item.title, copy_size(ctx), fg, ctx);
            c.pop_clip();
            if active && ctx.is_focus_visible(self.id()) {
                c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
            }
        }
        if let Some((from, to)) = self
            .drag
            .filter(|&(a, b)| a != b && self.rows().contains(&b))
        {
            let row = self.row(to);
            let y = if from < to {
                row.bottom() + self.gap * 0.5
            } else {
                row.y - self.gap * 0.5
            };
            c.draw_line(
                Point::new(row.x + s.s1, y),
                Point::new(row.right() - s.s1, y),
                t.focus_width,
                p.accent_ink,
            );
        }
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.control.disabled || self.items.is_empty() {
            return EventResponse::IGNORED;
        }
        let last = self.items.len() - 1;
        match event {
            Event::PointerDown {
                pos,
                button: button @ (MouseButton::Left | MouseButton::Right),
                ..
            } => {
                let Some(i) = self.hit(*pos) else {
                    return EventResponse::IGNORED;
                };
                self.drag = (*button == MouseButton::Left).then_some((i, i));
                self.selected = Some(i);
                self.hover = Some(i);
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerMove(pos) => {
                let hit = self.hit(*pos);
                let changed = hit != self.hover;
                self.hover = hit;
                if let Some((from, _)) = self.drag {
                    self.drag = Some((from, hit.unwrap_or(from)));
                } else {
                    return EventResponse {
                        needs_repaint: changed,
                        ..EventResponse::IGNORED
                    };
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.drag.is_some() => {
                self.drag = None;
                self.hover = self.hit(*pos);
                if let Some(i) = self.hover {
                    self.select(i, true);
                }
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self.control.bounds.contains_half_open(*pos)
                && self.visible < self.items.len() =>
            {
                let Some(steps) = self.wheel.steps(*delta_x, *delta_y, ctx) else {
                    return EventResponse::IGNORED;
                };
                self.first = self
                    .first
                    .saturating_add_signed(steps)
                    .min(self.items.len() - self.visible);
                self.hover = self.hit(*pos);
                if let Some((from, _)) = self.drag {
                    self.drag = Some((from, self.hover.unwrap_or(from)));
                }
            }
            Event::FocusLost => {
                self.drag = None;
                self.hover = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown {
                key: Key::Escape, ..
            } if self.drag.is_some() => self.drag = None,
            Event::KeyDown { key, modifiers, .. }
                if ctx.is_focused(self.id()) && self.drag.is_none() =>
            {
                let i = self.selected.unwrap_or(0);
                let to = match key {
                    Key::Home => 0,
                    Key::End => last,
                    Key::ArrowUp => i.saturating_sub(1),
                    Key::ArrowDown => (i + 1).min(last),
                    _ => return EventResponse::IGNORED,
                };
                self.select(to, modifiers.alt);
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}

/// File or plain-text drop target, optionally activatable to request a file browser.
pub struct DropZone {
    control: Control,
    title: String,
    browse: bool,
    requested: bool,
    over: bool,
    dropped: Option<DropPayload>,
}
impl DropZone {
    /// Creates a drop-only target.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            control: Control::new(),
            title: title.into(),
            browse: false,
            requested: false,
            over: false,
            dropped: None,
        }
    }
    /// Enables click, Enter and Space requests for the host to open a browser.
    #[must_use]
    pub fn with_browse(mut self, browse: bool) -> Self {
        self.browse = browse;
        self
    }
    /// Enables or disables interaction, cancelling any pending press.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.control.disabled = disabled;
        if disabled {
            self.over = false;
            self.control.reset();
        }
    }
    /// Sets the initial disabled state.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.set_disabled(disabled);
        self
    }
    /// Whether the current native drag is over this target.
    #[must_use]
    pub fn is_drag_over(&self) -> bool {
        self.over
    }
    /// Takes the most recent payload once.
    pub fn take_dropped(&mut self) -> Option<DropPayload> {
        self.dropped.take()
    }
    /// Takes the latest browse request once, without running a nested event loop.
    pub fn take_browse_requested(&mut self) -> bool {
        std::mem::take(&mut self.requested)
    }
    fn colors(&self, ctx: &UiContext<'_>) -> (Color, Color) {
        let p = &ctx.theme.palette;
        if self.control.disabled {
            (p.muted, p.surface_sunken)
        } else if self.over {
            (p.text, p.selected)
        } else if self.control.pressed {
            (p.text, p.press)
        } else if self.control.hovered {
            (p.text, p.hover)
        } else {
            (p.text, p.surface)
        }
    }
}
impl Widget for DropZone {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(
            ctx.theme.spacing.s8 * 10.,
            ctx.control_height() + ctx.theme.spacing.s6 * 2.,
        ))
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = bounds;
        let (fg, bg) = self.colors(ctx);
        LayoutNode::new(self.id(), &self.title, WidgetRole::Control, bounds)
            .with_interactive(!self.control.disabled)
            .with_contrast(fg, bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let (fg, bg) = self.colors(ctx);
        let r = self.control.bounds;
        let radii = CornerRadii::all(t.radii.md);
        c.fill_rounded_rect(r, radii, bg);
        let (border, width) = if self.over {
            (p.accent_ink, t.focus_width)
        } else {
            (
                if self.control.disabled {
                    p.border_subtle
                } else {
                    p.control_border(self.control.hovered)
                },
                t.border_width(),
            )
        };
        c.stroke_rounded_rect(r, radii, width, border);
        let mut text = r.inset(Insets::symmetric(s.s4, 0.));
        c.push_clip(r);
        let icon = if self.over {
            IconName::ArrowDown
        } else {
            IconName::Folder
        };
        draw_icon(
            c,
            Rect::new(text.x, r.center().y - s.s3, s.s6, s.s6),
            icon,
            t.focus_width,
            if self.over { p.accent_ink } else { p.muted },
        );
        text.x += s.s8;
        text.width = (text.width - s.s8).max(0.);
        label(
            c,
            text,
            if self.over {
                "Release to import"
            } else {
                &self.title
            },
            copy_size(ctx),
            fg,
            false,
        );
        c.pop_clip();
        if self.browse {
            self.control.focus(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.control.disabled {
            return EventResponse::IGNORED;
        }
        if let Event::FileDrop {
            phase,
            pos,
            payload,
        } = e
        {
            let inside = self.control.bounds.contains_half_open(*pos);
            let old = self.over;
            self.over = inside && matches!(phase, DragPhase::Enter | DragPhase::Hover);
            let accepted = inside && *phase == DragPhase::Drop && payload.is_some();
            if accepted {
                self.dropped = payload.clone();
            }
            return EventResponse {
                handled: self.over || accepted,
                needs_repaint: self.over != old || accepted,
                ..EventResponse::IGNORED
            };
        }
        if matches!(e, Event::FocusLost) {
            self.over = false;
        }
        if self.browse {
            let (r, clicked) = self.control.handle(e, ctx);
            self.requested |= clicked;
            return r;
        }
        EventResponse::IGNORED
    }
}
