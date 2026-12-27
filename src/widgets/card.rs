//! Framed surfaces and keyboard-navigable groups of tiles.
use super::{Control, badge::Badge, copy_size, label, list::Leading};
use crate::{AccessRole, Semantics};
use crate::{
    Avatar, IconName,
    text::{TextLayout, WrapMode, with_shared_line_cache},
    untrusted::display_text,
};
use crate::{
    Canvas, Color, Constraints, CornerRadii, Event, EventResponse, FontWeight, Insets, Key,
    LayoutNode, Rect, Size, Theme, UiContext, Widget, WidgetId, WidgetRole, font,
};
use std::sync::Arc;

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
    /// Less padding and a title as large as a text, for a grid of many or a card in a message.
    Dense,
    /// Edge-to-edge content.
    Flush,
    /// Recessed color.
    Sunken,
}
/// A panel with optional heading, supporting copy, badge and footer.
#[derive(Debug)]
pub struct Card {
    control: Control,
    action: bool,
    clicked: bool,
    leading: Option<Leading>,
    subtitle_lines: usize,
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
            control: Control::new(),
            action: false,
            clicked: false,
            leading: None,
            subtitle_lines: 1,
            variant: CardVariant::Default,
            title: None,
            subtitle: None,
            aside_badge: None,
            footer_text: None,
        }
    }
    /// Makes the entire card one button. Supply its accessible name with [Self::with_title].
    #[must_use]
    pub fn with_action(mut self, enabled: bool) -> Self {
        self.action = enabled;
        self
    }
    /// Consumes a click, keyboard activation or assistive press.
    pub fn was_clicked(&mut self) -> bool {
        std::mem::take(&mut self.clicked)
    }
    /// Places an icon beside the heading, replacing any avatar.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.leading = Some(Leading::Icon(icon));
        self
    }
    /// Places a photo or initials beside the heading, replacing any icon.
    #[must_use]
    pub fn with_avatar(mut self, avatar: Avatar) -> Self {
        self.leading = Some(Leading::Avatar(Box::new(avatar)));
        self
    }
    /// Wraps the subtitle to at most this many lines, ending overflow with an
    /// ellipsis. Zero and one both keep the default single-line presentation.
    #[must_use]
    pub fn with_subtitle_lines(mut self, lines: usize) -> Self {
        self.subtitle_lines = lines.max(1);
        self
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
        if self.action && self.control.hovered {
            if self.control.pressed {
                t.palette.press
            } else {
                t.palette.hover
            }
        } else if self.variant == CardVariant::Sunken {
            t.palette.surface_sunken
        } else {
            t.palette.surface
        }
    }
    fn lines(&self, t: &Theme) -> [Option<(&str, f32)>; 3] {
        let title = match self.variant {
            CardVariant::Dense => t.type_scale.copy_lg,
            _ => t.type_scale.heading,
        };
        [
            self.title.as_deref().map(|s| (s, title)),
            self.subtitle.as_deref().map(|s| (s, t.type_scale.copy)),
            self.footer_text.as_deref().map(|s| (s, t.type_scale.label)),
        ]
    }
    fn wrapped(&self, width: f32, t: &Theme) -> Option<Arc<TextLayout>> {
        if self.subtitle_lines == 1 {
            return None;
        }
        let text = display_text(self.subtitle.as_deref()?);
        let room = (width - 2. * self.pad(t).max(t.spacing.s2)).max(1.);
        Some(with_shared_line_cache(|cache| {
            cache.layout(
                &text,
                t.type_scale.copy,
                FontWeight::Medium,
                WrapMode::Word,
                Some(room),
                1.,
            )
        }))
    }
    fn heights(&self, t: &Theme, words: Option<&TextLayout>) -> [f32; 3] {
        let mut h = self
            .lines(t)
            .map(|l| l.map_or(0., |(_, s)| font::line_height(s)));
        if self.aside_badge.is_some() {
            h[0] = h[0].max(t.control_heights.xs);
        }
        if self.leading.is_some() {
            h[0] = h[0].max(t.control_heights.md);
        }
        if let Some(words) = words {
            h[1] *= words.lines.len().min(self.subtitle_lines) as f32;
        }
        h
    }
    fn slots(&self, r: Rect, ctx: &UiContext<'_>, words: Option<&TextLayout>) -> [Rect; 5] {
        let t = ctx.theme;
        // Flush leaves the body unpadded but keeps text clear of the corners.
        let inner = r.inset(Insets::all(self.pad(t).max(t.spacing.s2)));
        let [a, b, d] = self.heights(t, words);
        let side = if self.leading.is_some() {
            t.control_heights.md.min(inner.width).min(inner.height)
        } else {
            0.
        };
        let inset = if side > 0. { side + t.spacing.s2 } else { 0. };
        let pill = self.aside_badge.as_ref().map_or(Size::default(), |x| {
            x.measure(
                Constraints::loose(Size::new((inner.width - inset).max(0.) * 0.5, inner.height)),
                ctx,
            )
        });
        let first = Rect::new(
            inner.x + inset,
            inner.y,
            inner.width - inset - pill.width - if pill.width > 0. { t.spacing.s2 } else { 0. },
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
            Rect::new(inner.x, first.center().y - side * 0.5, side, side),
        ]
    }
}
impl Widget for Card {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let words = self.wrapped(full(c, 0., t).width, t);
        let [a, b, d] = self.heights(t, words.as_deref());
        let height = 2. * self.pad(t).max(t.spacing.s2)
            + a
            + b
            + d
            + if a * b > 0. { t.spacing.s1 } else { 0. }
            + if d > 0. { t.spacing.s5 } else { 0. };
        full(
            c,
            if self.action {
                height.max(ctx.control_height())
            } else {
                height
            },
            t,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let t = ctx.theme;
        let bg = self.bg(t);
        let words = self.wrapped(r.width, t);
        let slots = self.slots(r, ctx, words.as_deref());
        let mut n = LayoutNode::new(self.id(), "Card", WidgetRole::Surface, r)
            .with_padding(Insets::all(self.pad(t)));
        for (i, line) in self.lines(t).into_iter().enumerate() {
            if let Some((s, _)) = line {
                n.children.push(text_node(
                    self.id(),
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
        let image = match &mut self.leading {
            Some(Leading::Avatar(face)) => Some(face.layout_row(slots[4], ctx)),
            Some(Leading::Pair(pair)) => Some(pair.layout(slots[4], ctx)),
            _ => None,
        };
        if let Some(node) = image {
            if !self.action {
                n.children.push(node);
            }
        }
        let badge = self.aside_badge.as_mut().map(|b| b.layout(slots[3], ctx));
        if self.action {
            let presence = match &self.leading {
                Some(Leading::Avatar(face)) => face.presence(),
                _ => None,
            };
            let detail = [
                badge.as_ref().map(|b| b.label.as_str()),
                self.subtitle.as_deref(),
                self.footer_text.as_deref(),
                presence.as_deref(),
            ]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
            let name = self
                .title
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Card");
            n.role = WidgetRole::Control;
            n = n.with_interactive(true).with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(name)
                    .described(detail),
            );
        }
        n.children.extend(badge);
        if self.action {
            // Keep geometry probes, but speak just one button with its complete description.
            for part in &mut n.children {
                let mut text = Semantics::new(AccessRole::StaticText);
                text.states.hidden = true;
                part.semantics = Some(text);
            }
        }
        n
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.control.bounds;
        let radius = CornerRadii::all(t.radii.xl);
        let bg = self.bg(t);
        c.draw_elevation_shadow(r, radius, 1, t.mode);
        if self.action {
            self.control.focus_shape(c, ctx, radius);
        }
        c.fill_rounded_rect(r, radius, bg);
        let hover = self.action && self.control.hovered;
        c.stroke_rounded_rect(
            r,
            radius,
            if hover && self.control.pressed {
                t.focus_width
            } else {
                t.border_width()
            },
            if hover {
                p.control_border(true)
            } else {
                p.border
            },
        );
        let words = self.wrapped(r.width, t);
        let slots = self.slots(r, ctx, words.as_deref());
        for (i, line) in self.lines(t).into_iter().enumerate() {
            if let Some((s, size)) = line {
                let r = slots[i];
                if let (1, Some(words)) = (i, &words) {
                    let line = font::line_height(size);
                    let count = words
                        .lines
                        .len()
                        .min(self.subtitle_lines)
                        .min((r.height / line).round() as usize);
                    let color = ink(p.muted, bg, t);
                    for j in 0..count {
                        let row = Rect::new(r.x, r.y + j as f32 * line, r.width, line);
                        if j + 1 == count && count < words.lines.len() {
                            super::cut_line(c, row, words, j, color);
                        } else {
                            super::paragraph_line(
                                c,
                                row,
                                words.line_text(j),
                                size,
                                words.weight,
                                color,
                                words.line_direction(j),
                            );
                        }
                    }
                    continue;
                }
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
        match &self.leading {
            Some(Leading::Avatar(face)) => face.paint(c, ctx),
            Some(Leading::Pair(pair)) => pair.paint(c, ctx),
            Some(Leading::Icon(icon)) => {
                let art = slots[4];
                super::draw_icon(
                    c,
                    art.inset(Insets::all(((art.width - t.spacing.s5) * 0.5).max(0.))),
                    *icon,
                    t.input_border_width(),
                    ink(p.muted, bg, t),
                );
            }
            None => {}
        }
        if let Some(b) = &self.aside_badge {
            b.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.action {
            return EventResponse::IGNORED;
        }
        let (response, clicked) = self.control.handle(event, ctx);
        self.clicked |= clicked;
        response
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
