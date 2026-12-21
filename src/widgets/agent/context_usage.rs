//! Token budget meter with a breakdown card.

use super::chat_kit::{Pop, fmt_tokens, icon_in, text_in, text_w};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    IconName, Key, LayerKind, LayerStack, LayoutNode, MouseButton, OverlapPolicy, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole, font, overlay::AnchorPlacement,
    widget::keyboard_action,
};
use std::{cell::RefCell, rc::Rc};

/// Severity of the context budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageLevel {
    /// Below 75 %.
    Normal,
    /// 75 % up to 90 %.
    Warning,
    /// 90 % and above.
    Critical,
}

impl UsageLevel {
    fn label(self) -> &'static str {
        match self {
            Self::Normal => "OK",
            Self::Warning => "Warning",
            Self::Critical => "Critical",
        }
    }
}

/// Compact meter (`bar + 12.4k / 200k`) that reveals a breakdown card on hover, keyboard focus
/// or click. Warning and critical levels add an icon and a word, never color alone.
pub struct ContextUsage {
    id: WidgetId,
    used: u64,
    limit: u64,
    parts: Vec<(String, u64)>,
    bounds: Rect,
    hovered: bool,
    pressed: bool,
    pinned: bool,
    card_pinned: bool,
    pop: Pop,
    viewport: Option<Rect>,
}

impl std::fmt::Debug for ContextUsage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContextUsage")
            .field("used", &self.used)
            .field("limit", &self.limit)
            .finish()
    }
}

impl ContextUsage {
    /// Creates a meter for `used` of `limit` tokens.
    #[must_use]
    pub fn new(used: u64, limit: u64) -> Self {
        Self {
            id: WidgetId::next(),
            used,
            limit: limit.max(1),
            parts: Vec::new(),
            bounds: Rect::ZERO,
            hovered: false,
            pressed: false,
            pinned: false,
            card_pinned: false,
            pop: Pop::new(),
            viewport: None,
        }
    }
    /// Adds a labelled breakdown (system prompt, messages, tools, ...).
    #[must_use]
    pub fn with_breakdown(
        mut self,
        parts: impl IntoIterator<Item = (impl Into<String>, u64)>,
    ) -> Self {
        self.parts = parts.into_iter().map(|(l, n)| (l.into(), n)).collect();
        self
    }
    /// Shares the app layer stack.
    #[must_use]
    pub fn with_layers(mut self, stack: Rc<RefCell<LayerStack>>) -> Self {
        self.pop.bind(stack);
        self
    }
    /// Constrains the card to `viewport`.
    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }
    /// Updates the usage.
    pub fn set_used(&mut self, used: u64) {
        self.used = used;
    }
    /// Tokens used.
    #[must_use]
    pub fn used(&self) -> u64 {
        self.used
    }
    /// Fraction of the budget used (may exceed `1.0`).
    #[must_use]
    pub fn ratio(&self) -> f32 {
        self.used as f32 / self.limit as f32
    }
    /// Current severity (warning at 75 %, critical at 90 %).
    #[must_use]
    pub fn level(&self) -> UsageLevel {
        let r = self.ratio();
        if r >= 0.9 {
            UsageLevel::Critical
        } else if r >= 0.75 {
            UsageLevel::Warning
        } else {
            UsageLevel::Normal
        }
    }
    /// Whether the breakdown card is visible.
    #[must_use]
    pub fn is_card_open(&self) -> bool {
        self.pop.is_open()
    }
    fn summary(&self) -> String {
        format!("{} / {}", fmt_tokens(self.used), fmt_tokens(self.limit))
    }
    fn percent(&self) -> u32 {
        (self.ratio() * 100.).round().max(0.) as u32
    }
    fn fill(&self, ctx: &UiContext<'_>) -> crate::Color {
        let p = &ctx.theme.palette;
        match self.level() {
            UsageLevel::Normal => p.muted,
            UsageLevel::Warning => p.warning,
            UsageLevel::Critical => p.danger,
        }
    }
    fn bar_w(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 2.
    }
    fn badge(&self) -> Option<&'static str> {
        match self.level() {
            UsageLevel::Normal => None,
            l => Some(l.label()),
        }
    }
    fn trigger_width(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let size = ctx.theme.type_scale.label;
        let mut w = s.s3
            + Self::bar_w(ctx)
            + s.s2
            + text_w(&self.summary(), size, FontWeight::Medium)
            + s.s3;
        if let Some(b) = self.badge() {
            w += s.s5 + s.s1 + text_w(b, size, FontWeight::SemiBold) + s.s2;
        }
        w
    }
    fn card_lines(&self) -> usize {
        self.parts.len()
    }
    fn card_size(&self, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let t = &ctx.theme.type_scale;
        let row = font::line_height(t.copy) + s.s1;
        let h = s.s3 * 2.
            + font::line_height(t.copy_lg)
            + s.s2
            + s.s2
            + s.s2
            + font::line_height(t.label)
            + if self.card_lines() > 0 {
                s.s3 + row * self.card_lines() as f32
            } else {
                0.
            };
        Size::new(s.s8 * 8. + s.s6, h)
    }
    fn want_open(&self, ctx: &UiContext<'_>) -> bool {
        self.pinned || (!ctx.compact && (self.hovered || ctx.is_focus_visible(self.id)))
    }
    fn sync(&mut self, ctx: &UiContext<'_>) -> bool {
        let was = self.pop.is_open();
        if self.want_open(ctx) && !self.bounds.is_empty() {
            let kind = if self.pinned {
                LayerKind::Popover
            } else {
                LayerKind::Passive
            };
            if self.card_pinned != self.pinned {
                self.pop.close();
            }
            self.card_pinned = self.pinned;
            let size = self.card_size(ctx);
            self.pop.open(
                self.bounds,
                size,
                self.viewport,
                AnchorPlacement::TopStart,
                kind,
                ctx,
            );
        } else {
            self.pop.close();
        }
        was != self.pop.is_open()
    }
}

impl Widget for ContextUsage {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(self.trigger_width(ctx), ctx.control_height()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.sync(ctx);
        let p = &ctx.theme.palette;
        let mut sem = Semantics::new(AccessRole::Button)
            .named("Context usage")
            .described(format!(
                "{} of {} tokens used, {} percent{}",
                self.used,
                self.limit,
                self.percent(),
                self.badge().map_or(String::new(), |b| format!(", {b}"))
            ))
            .expanded(self.pop.is_open());
        sem = sem.with_text_value(self.summary());
        let bg = if self.hovered { p.hover } else { p.bg };
        let mut children = Vec::new();
        if let Some(card) = self.pop.rect() {
            let s = ctx.theme.spacing;
            let t = &ctx.theme.type_scale;
            let row = font::line_height(t.copy) + s.s1;
            let mut y = card.y
                + s.s3
                + font::line_height(t.copy_lg)
                + s.s2 * 3.
                + font::line_height(t.label)
                + s.s3;
            let mut rows = Vec::new();
            for (i, (label, n)) in self.parts.iter().enumerate() {
                let txt = format!("{label} {}", fmt_tokens(*n));
                rows.push(
                    LayoutNode::new(
                        self.pop.id().derived(i as u32),
                        txt.clone(),
                        WidgetRole::Text,
                        Rect::new(card.x + s.s3, y, card.width - 2. * s.s3, row),
                    )
                    .with_semantics(Semantics::new(AccessRole::StaticText).named(txt))
                    .with_contrast(p.text, p.surface_overlay, false),
                );
                y += row;
            }
            children.push(
                LayoutNode::new(
                    self.pop.id(),
                    "Context breakdown",
                    WidgetRole::Overlay,
                    card,
                )
                .with_semantics(Semantics::new(AccessRole::Tooltip).named("Context breakdown"))
                .with_contrast(p.text, p.surface_overlay, false)
                .with_children(rows),
            );
        }
        LayoutNode::new(self.id, "Context usage", WidgetRole::Control, r)
            .with_semantics(sem)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_contrast(p.text, bg, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.bounds;
        let size = t.type_scale.label;
        let radii = CornerRadii::all(t.radii.md);
        if self.pressed {
            c.fill_rounded_rect(r, radii, p.press);
        } else if self.hovered || self.pop.is_open() {
            c.fill_rounded_rect(r, radii, p.hover);
        }
        let bar = Rect::new(r.x + s.s3, r.center().y - s.s1, Self::bar_w(ctx), s.s2);
        c.fill_rounded_rect(bar, CornerRadii::all(s.s1), p.surface_sunken);
        c.stroke_rounded_rect(
            bar,
            CornerRadii::all(s.s1),
            t.focus_width * 0.5,
            p.border_subtle,
        );
        let w = (bar.width * self.ratio().clamp(0., 1.)).max(if self.used > 0 { s.s2 } else { 0. });
        if w > 0. {
            c.fill_rounded_rect(
                Rect::new(bar.x, bar.y, w, bar.height),
                CornerRadii::all(s.s1),
                self.fill(ctx),
            );
        }
        let mut x = bar.right() + s.s2;
        let sw = text_w(&self.summary(), size, FontWeight::Medium);
        text_in(
            c,
            Rect::new(x, r.y, sw, r.height),
            &self.summary(),
            size,
            FontWeight::Medium,
            p.text,
            false,
        );
        x += sw;
        if let Some(b) = self.badge() {
            x += s.s2;
            let ink = match self.level() {
                UsageLevel::Critical => p.danger,
                _ => p.warning,
            };
            icon_in(
                c,
                Rect::new(x, r.y, s.s5, r.height),
                IconName::Warning,
                ink,
                ctx,
            );
            x += s.s5 + s.s1;
            text_in(
                c,
                Rect::new(x, r.y, text_w(b, size, FontWeight::SemiBold), r.height),
                b,
                size,
                FontWeight::SemiBold,
                p.text,
                false,
            );
        }
        if ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
        }
        if let Some(card) = self.pop.rect() {
            self.pop.paint_surface(c, ctx);
            let tt = &t.type_scale;
            let mut y = card.y + s.s3;
            let inner = Rect::new(
                card.x + s.s3,
                y,
                card.width - 2. * s.s3,
                font::line_height(tt.copy_lg),
            );
            text_in(
                c,
                inner,
                &format!(
                    "{} of {} tokens",
                    fmt_tokens(self.used),
                    fmt_tokens(self.limit)
                ),
                tt.copy_lg,
                FontWeight::SemiBold,
                p.text,
                false,
            );
            y = inner.bottom() + s.s2;
            let meter = Rect::new(inner.x, y, inner.width, s.s2);
            c.fill_rounded_rect(meter, CornerRadii::all(s.s1), p.surface_sunken);
            c.fill_rounded_rect(
                Rect::new(
                    meter.x,
                    meter.y,
                    (meter.width * self.ratio().clamp(0., 1.)).max(if self.used > 0 {
                        s.s2
                    } else {
                        0.
                    }),
                    meter.height,
                ),
                CornerRadii::all(s.s1),
                self.fill(ctx),
            );
            y = meter.bottom() + s.s2;
            let status = format!("{}% used · {}", self.percent(), self.level().label());
            text_in(
                c,
                Rect::new(inner.x, y, inner.width, font::line_height(tt.label)),
                &status,
                tt.label,
                FontWeight::Medium,
                p.muted,
                false,
            );
            y += font::line_height(tt.label) + s.s3;
            let row = font::line_height(tt.copy) + s.s1;
            for (label, n) in &self.parts {
                let rr = Rect::new(inner.x, y, inner.width, row);
                text_in(c, rr, label, tt.copy, FontWeight::Regular, p.text, false);
                let v = fmt_tokens(*n);
                let vw = text_w(&v, tt.copy, FontWeight::Medium);
                text_in(
                    c,
                    Rect::new(rr.right() - vw, rr.y, vw, rr.height),
                    &v,
                    tt.copy,
                    FontWeight::Medium,
                    p.muted,
                    false,
                );
                y += row;
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Some(r) = self.pop.dismissal(e) {
            self.pinned = false;
            self.hovered = false;
            if matches!(e, Event::KeyDown { .. }) || r.handled {
                return r;
            }
        }
        let mut resp = EventResponse::IGNORED;
        match *e {
            Event::PointerMove(p) => {
                let was = self.hovered;
                self.hovered = self.bounds.contains_half_open(p);
                resp.needs_repaint = was != self.hovered;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.bounds.contains_half_open(pos) => {
                self.pressed = true;
                resp = EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed => {
                self.pressed = false;
                if self.bounds.contains_half_open(pos) {
                    self.pinned = !self.pinned;
                }
                resp = EventResponse::HANDLED_REPAINT;
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } if ctx.is_focused(self.id) => {
                self.pinned = !self.pinned;
                resp = EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost => {
                self.hovered = false;
                self.pressed = false;
                self.pinned = false;
                resp.needs_repaint = true;
            }
            _ => return EventResponse::IGNORED,
        }
        if self.sync(ctx) {
            resp.needs_repaint = true;
        }
        resp
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        keyboard_action(self, target, action, ctx)
    }
}
