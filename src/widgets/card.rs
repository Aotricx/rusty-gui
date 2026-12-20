//! Framed surfaces and keyboard-navigable groups of tiles.
use super::{Control, badge::Badge, copy_size, label};
use crate::{AccessRole, Semantics};
use crate::{
    Canvas, Color, Constraints, CornerRadii, Event, EventResponse, FontWeight, Insets, Key,
    LayoutNode, Rect, Size, Theme, UiContext, Widget, WidgetId, WidgetRole, font,
};

pub(super) fn width(text: &str, size: f32) -> f32 {
    font::measure_text(text, size, FontWeight::Medium).width
}
pub(super) fn ink(preferred: Color, bg: Color, t: &Theme) -> Color {
    if preferred.contrast_ratio(bg) >= 4.5 {
        preferred
    } else {
        t.palette.text
    }
}
pub(super) fn focus(c: &mut Canvas<'_>, r: Rect, radii: CornerRadii, t: &Theme) {
    c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, t.palette.focus);
}
pub(super) fn text_node(id: WidgetId, s: &str, r: Rect, fg: Color, bg: Color) -> LayoutNode {
    LayoutNode::new(id, s, WidgetRole::Text, r).with_contrast(fg, bg, false)
}
pub(super) fn full(c: Constraints, h: f32, t: &Theme) -> Size {
    let w = if c.max_width.is_finite() {
        c.max_width
    } else {
        t.control_heights.md * 10.
    };
    c.constrain(Size::new(w, h))
}
pub(super) fn child_ctx<'a>(
    ctx: &UiContext<'a>,
    parent: WidgetId,
    child: WidgetId,
) -> UiContext<'a> {
    UiContext {
        focused: ctx.is_focused(parent).then_some(child),
        ..*ctx
    }
}

/// Density and elevation of a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardVariant {
    /// Comfortable padding and a raised surface.
    #[default]
    Default,
    /// Reduced padding.
    Dense,
    /// Edge-to-edge content.
    Flush,
    /// Recessed color.
    Sunken,
}
/// A panel with optional heading, supporting copy, badge and footer.
#[derive(Debug)]
pub struct Card {
    id: WidgetId,
    bounds: Rect,
    variant: CardVariant,
    title: Option<String>,
    subtitle: Option<String>,
    aside_badge: Option<Badge>,
    footer_text: Option<String>,
}
impl Default for Card {
    fn default() -> Self {
        Self::new()
    }
}
impl Card {
    /// Creates a blank panel.
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            variant: CardVariant::Default,
            title: None,
            subtitle: None,
            aside_badge: None,
            footer_text: None,
        }
    }
    /// Sets the panel style.
    #[must_use]
    pub fn with_variant(mut self, v: CardVariant) -> Self {
        self.variant = v;
        self
    }
    /// Sets the heading.
    #[must_use]
    pub fn with_title(mut self, s: impl Into<String>) -> Self {
        self.title = Some(s.into());
        self
    }
    /// Adds a line of supporting copy.
    #[must_use]
    pub fn with_subtitle(mut self, s: impl Into<String>) -> Self {
        self.subtitle = Some(s.into());
        self
    }
    /// Places a pill beside the heading.
    #[must_use]
    pub fn with_aside_badge(mut self, s: impl Into<String>) -> Self {
        self.aside_badge = Some(Badge::new(s));
        self
    }
    /// Adds a footer separated by a hairline.
    #[must_use]
    pub fn with_footer_text(mut self, s: impl Into<String>) -> Self {
        self.footer_text = Some(s.into());
        self
    }
    fn pad(&self, t: &Theme) -> f32 {
        match self.variant {
            CardVariant::Flush => 0.,
            CardVariant::Dense => t.spacing.s3,
            _ => t.spacing.s5,
        }
    }
    fn bg(&self, t: &Theme) -> Color {
        if self.variant == CardVariant::Sunken {
            t.palette.surface_sunken
        } else {
            t.palette.surface
        }
    }
    fn lines(&self, t: &Theme) -> [Option<(&str, f32)>; 3] {
        [
            self.title.as_deref().map(|s| (s, t.type_scale.heading)),
            self.subtitle.as_deref().map(|s| (s, t.type_scale.copy)),
            self.footer_text.as_deref().map(|s| (s, t.type_scale.label)),
        ]
    }
    fn heights(&self, t: &Theme) -> [f32; 3] {
        let mut h = self
            .lines(t)
            .map(|l| l.map_or(0., |(_, s)| font::line_height(s)));
        if self.aside_badge.is_some() {
            h[0] = h[0].max(t.control_heights.xs);
        }
        h
    }
    fn slots(&self, r: Rect, ctx: &UiContext<'_>) -> [Rect; 4] {
        let t = ctx.theme;
        // Flush leaves the body unpadded but keeps text clear of the corners.
        let inner = r.inset(Insets::all(self.pad(t).max(t.spacing.s2)));
        let [a, b, d] = self.heights(t);
        let pill = self.aside_badge.as_ref().map_or(Size::default(), |x| {
            x.measure(
                Constraints::loose(Size::new(inner.width * 0.5, inner.height)),
                ctx,
            )
        });
        let first = Rect::new(
            inner.x,
            inner.y,
            inner.width - pill.width - if pill.width > 0. { t.spacing.s2 } else { 0. },
            a.min(inner.height),
        );
        let y = first.bottom() + if a > 0. { t.spacing.s1 } else { 0. };
        let footer = Rect::new(
            inner.x,
            (inner.bottom() - d).max(inner.y),
            inner.width,
            d.min(inner.height),
        );
        [
            first,
            Rect::new(inner.x, y.min(footer.y), inner.width, b.min(footer.y - y)),
            footer,
            Rect::new(
                inner.right() - pill.width,
                first.center().y - pill.height * 0.5,
                pill.width,
                pill.height,
            ),
        ]
    }
}
impl Widget for Card {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let [a, b, d] = self.heights(t);
        full(
            c,
            2. * self.pad(t).max(t.spacing.s2)
                + a
                + b
                + d
                + if a * b > 0. { t.spacing.s1 } else { 0. }
                + if d > 0. { t.spacing.s5 } else { 0. },
            t,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let bg = self.bg(t);
        let slots = self.slots(r, ctx);
        let mut n = LayoutNode::new(self.id, "Card", WidgetRole::Surface, r)
            .with_padding(Insets::all(self.pad(t)));
        for (i, line) in self.lines(t).into_iter().enumerate() {
            if let Some((s, _)) = line {
                n.children.push(text_node(
                    self.id,
                    s,
                    slots[i],
                    if i == 0 {
                        t.palette.text
                    } else {
                        ink(t.palette.muted, bg, t)
                    },
                    bg,
                ));
            }
        }
        if let Some(badge) = &mut self.aside_badge {
            n.children.push(badge.layout(slots[3], ctx));
        }
        n
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.bounds;
        let radius = CornerRadii::all(t.radii.xl);
        let bg = self.bg(t);
        c.draw_elevation_shadow(r, radius, 1, t.mode);
        c.fill_rounded_rect(r, radius, bg);
        c.stroke_rounded_rect(r, radius, t.border_width(), p.border);
        let slots = self.slots(r, ctx);
        for (i, line) in self.lines(t).into_iter().enumerate() {
            if let Some((s, size)) = line {
                let r = slots[i];
                if i == 2 {
                    c.fill_rect(
                        Rect::new(
                            r.x,
                            r.y - (t.spacing.s2 + t.spacing.s0_5),
                            r.width,
                            t.border_width(),
                        ),
                        p.border_subtle,
                    );
                }
                label(
                    c,
                    r,
                    s,
                    size,
                    if i == 0 { p.text } else { ink(p.muted, bg, t) },
                    false,
                );
            }
        }
        if let Some(b) = &self.aside_badge {
            b.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

/// A toggleable tile with an optional muted appearance.
#[derive(Debug)]
pub struct Tile {
    control: Control,
    title: String,
    selected: bool,
    dimmed: bool,
}
impl Tile {
    /// Creates an unselected tile.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            control: Control::new(),
            title: title.into(),
            selected: false,
            dimmed: false,
        }
    }
    /// Sets initial selection.
    #[must_use]
    pub fn with_selected(mut self, v: bool) -> Self {
        self.selected = v;
        self
    }
    /// Changes selection programmatically.
    pub fn set_selected(&mut self, v: bool) {
        self.selected = v;
    }
    /// Whether the tile is selected.
    pub fn is_selected(&self) -> bool {
        self.selected
    }
    /// Reduces emphasis without disabling input.
    #[must_use]
    pub fn with_dimmed(mut self, v: bool) -> Self {
        self.dimmed = v;
        self
    }
    control_accessors!();
    fn colors(&self, t: &Theme) -> (Color, Color) {
        let p = &t.palette;
        let bg = if self.is_disabled() {
            p.bg
        } else if self.is_hovered() && self.is_pressed() {
            p.press
        } else if self.is_hovered() {
            p.surface_raised
        } else if self.selected {
            p.selected
        } else {
            p.surface
        };
        (
            if self.dimmed || self.is_disabled() {
                ink(p.muted, bg, t)
            } else {
                p.text
            },
            bg,
        )
    }
}
impl Widget for Tile {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        c.constrain(Size::new(
            (width(&self.title, copy_size(ctx)) + 2. * t.spacing.s3).max(ctx.control_height()),
            ctx.control_height() + t.spacing.s4,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let (fg, bg) = self.colors(ctx.theme);
        LayoutNode::new(self.id(), &self.title, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(&self.title)
                    .pressed(self.selected)
                    .disabled(self.is_disabled()),
            )
            .with_interactive(!self.is_disabled())
            .with_contrast(fg, bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.control.bounds;
        let radius = CornerRadii::all(t.radii.lg);
        let (fg, bg) = self.colors(t);
        c.draw_elevation_shadow(
            r,
            radius,
            if self.is_hovered() && !self.is_pressed() {
                2
            } else {
                1
            },
            t.mode,
        );
        if ctx.is_focus_visible(self.id()) && !self.is_disabled() {
            focus(c, r, radius, t);
        }
        c.fill_rounded_rect(r, radius, bg);
        let border = if self.selected {
            ink(p.accent_ink, bg, t)
        } else if self.is_disabled() {
            p.border_subtle
        } else {
            p.control_border(self.is_hovered())
        };
        c.stroke_rounded_rect(
            r,
            radius,
            if self.selected || self.is_pressed() {
                t.focus_width
            } else {
                t.border_width()
            },
            border,
        );
        label(
            c,
            r.inset(Insets::symmetric(t.spacing.s2, 0.)),
            &self.title,
            copy_size(ctx),
            fg,
            true,
        );
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (response, click) = self.control.handle(e, ctx);
        self.selected ^= click;
        response
    }
}

/// Adjacent enabled index, clamped at either end.
pub(super) fn navigate(
    current: Option<usize>,
    len: usize,
    key: Key,
    enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    match key {
        Key::Home => (0..len).find(|&i| enabled(i)),
        Key::End => (0..len).rev().find(|&i| enabled(i)),
        Key::ArrowLeft | Key::ArrowUp => (0..current.unwrap_or(len))
            .rev()
            .find(|&i| enabled(i))
            .or(current),
        _ => (current.map_or(0, |i| i + 1)..len)
            .find(|&i| enabled(i))
            .or(current),
    }
}

/// Horizontal single-selection group. Navigation skips disabled tiles.
#[derive(Debug)]
pub struct TileStrip {
    id: WidgetId,
    tiles: Vec<Tile>,
    bounds: Rect,
    start: usize,
    visible: usize,
}
impl TileStrip {
    /// Creates a strip, keeping the first enabled selection.
    pub fn new(mut tiles: Vec<Tile>) -> Self {
        let first = tiles.iter().position(|t| t.selected && !t.is_disabled());
        for (i, t) in tiles.iter_mut().enumerate() {
            t.selected = Some(i) == first;
        }
        Self {
            id: WidgetId::next(),
            tiles,
            bounds: Rect::ZERO,
            start: first.unwrap_or(0),
            visible: 0,
        }
    }
    /// Index of the active tile.
    pub fn selected_index(&self) -> Option<usize> {
        self.tiles.iter().position(Tile::is_selected)
    }
    fn select(&mut self, index: usize) {
        for (i, t) in self.tiles.iter_mut().enumerate() {
            t.selected = i == index;
        }
    }
    fn cursor(&self) -> Option<usize> {
        self.selected_index()
            .or_else(|| self.tiles.iter().position(|t| !t.is_disabled()))
    }
}
impl Widget for TileStrip {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        full(c, ctx.control_height() + ctx.theme.spacing.s4, ctx.theme)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let gap = ctx.theme.spacing.touch_gap;
        let count = (((r.width + gap) / (ctx.control_height() + gap)).floor() as usize)
            .max(1)
            .min(self.tiles.len());
        self.visible = count;
        self.start = self.start.min(self.tiles.len().saturating_sub(count));
        let w = (r.width + gap) / count.max(1) as f32 - gap;
        let mut n = LayoutNode::new(self.id, "TileStrip", WidgetRole::Container, r);
        for (i, tile) in self
            .tiles
            .iter_mut()
            .skip(self.start)
            .take(count)
            .enumerate()
        {
            n.children
                .push(tile.layout(Rect::new(r.x + (w + gap) * i as f32, r.y, w, r.height), ctx));
        }
        n
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let cursor = self.cursor();
        for (i, tile) in self
            .tiles
            .iter()
            .enumerate()
            .skip(self.start)
            .take(self.visible)
        {
            let sub = child_ctx(ctx, self.id, tile.id());
            tile.paint(c, if cursor == Some(i) { &sub } else { ctx });
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Scroll {
            pos,
            delta_x,
            delta_y,
            ..
        } = *e
        {
            if self.bounds.contains(pos) && self.visible > 0 {
                let delta = if delta_x != 0. { delta_x } else { delta_y };
                let stride =
                    (self.bounds.width + ctx.theme.spacing.touch_gap) / self.visible as f32;
                let steps = (delta.abs() / stride).ceil() as usize;
                let start = if delta < 0. {
                    self.start.saturating_sub(steps)
                } else {
                    self.start
                        .saturating_add(steps)
                        .min(self.tiles.len() - self.visible)
                };
                if start != self.start {
                    for t in self.tiles.iter_mut().skip(self.start).take(self.visible) {
                        t.control.reset();
                    }
                    self.start = start;
                    self.layout(self.bounds, ctx);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
        }
        if let Event::KeyDown {
            key: key @ (Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End),
            ..
        } = e
        {
            if ctx.is_focused(self.id) {
                if let Some(i) = navigate(self.selected_index(), self.tiles.len(), *key, |i| {
                    !self.tiles[i].is_disabled()
                }) {
                    self.select(i);
                    self.start = self.start.min(i).max((i + 1).saturating_sub(self.visible));
                    self.layout(self.bounds, ctx);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
        }
        let cursor = self.cursor();
        let mut result = EventResponse::IGNORED;
        let mut selected = None;
        for (i, tile) in self
            .tiles
            .iter_mut()
            .enumerate()
            .skip(self.start)
            .take(self.visible)
        {
            let sub = child_ctx(ctx, self.id, tile.id());
            let (response, clicked) = tile
                .control
                .handle(e, if cursor == Some(i) { &sub } else { ctx });
            result = result.merge(response);
            if clicked {
                selected = Some(i);
            }
        }
        if let Some(i) = selected {
            self.select(i);
        }
        result.release_focus &= !result.request_focus;
        result
    }
}
