//! Inline citation chips with a source card, and a collapsible source list.

use super::chat_kit::{
    Pop, Targets, clip_host, host_of, icon_in, part_action, state_fill, text_in, text_w, wrap_lines,
};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    IconName, Insets, Key, LayerKind, LayerStack, LayoutNode, MouseButton, OverlapPolicy, Rect,
    Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font, overlay::AnchorPlacement,
    untrusted::display_host, widget::keyboard_action,
};
use std::{cell::RefCell, rc::Rc};

/// A cited source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    /// Page title.
    pub title: String,
    /// Full URL (only the host is displayed).
    pub url: String,
    /// Quoted snippet shown on the hover card.
    pub snippet: String,
}

impl Citation {
    /// Creates a citation.
    #[must_use]
    pub fn new(
        title: impl Into<String>,
        url: impl Into<String>,
        snippet: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            url: url.into(),
            snippet: snippet.into(),
        }
    }
    /// Host part of the URL.
    #[must_use]
    pub fn host(&self) -> String {
        host_of(&self.url)
    }
}

/// Numbered chip (`[1]`) that shows the source card on hover or keyboard focus and reports
/// activation (open the URL) via [`Self::take_activated`].
pub struct InlineCitation {
    id: WidgetId,
    number: usize,
    citation: Citation,
    bounds: Rect,
    hovered: bool,
    pressed: bool,
    pinned: bool,
    activated: bool,
    pop: Pop,
    viewport: Option<Rect>,
}

impl std::fmt::Debug for InlineCitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InlineCitation")
            .field("number", &self.number)
            .finish()
    }
}

impl InlineCitation {
    /// Creates chip `number` (1-based) for `citation`.
    #[must_use]
    pub fn new(number: usize, citation: Citation) -> Self {
        Self {
            id: WidgetId::next(),
            number,
            citation,
            bounds: Rect::ZERO,
            hovered: false,
            pressed: false,
            pinned: false,
            activated: false,
            pop: Pop::new(),
            viewport: None,
        }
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
    /// Whether the source card is showing.
    #[must_use]
    pub fn is_card_open(&self) -> bool {
        self.pop.is_open()
    }
    /// Takes the pending activation, returning the URL to open: only ever `http` or `https`.
    pub fn take_activated(&mut self) -> Option<String> {
        std::mem::take(&mut self.activated)
            .then(|| self.citation.url.clone())
            .filter(|url| display_host(url).is_some())
    }
    fn side(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.control_heights.touch
        } else {
            ctx.theme.control_heights.xs
        }
    }
    fn card_width(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 9.
    }
    fn card_lines(&self, ctx: &UiContext<'_>) -> Vec<String> {
        let w = Self::card_width(ctx) - 2. * ctx.theme.spacing.s3;
        wrap_lines(
            &self.citation.snippet,
            ctx.theme.type_scale.copy,
            FontWeight::Regular,
            w,
            4,
        )
    }
    fn card_size(&self, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let t = &ctx.theme.type_scale;
        let lines = self.card_lines(ctx).len() as f32;
        Size::new(
            Self::card_width(ctx),
            2. * s.s3
                + font::line_height(t.copy)
                + s.s1
                + font::line_height(t.label)
                + if lines > 0. {
                    s.s2 + lines * font::line_height(t.copy)
                } else {
                    0.
                },
        )
    }
    fn sync(&mut self, ctx: &UiContext<'_>) -> bool {
        let was = self.pop.is_open();
        let want = self.pinned || (!ctx.compact && (self.hovered || ctx.is_focus_visible(self.id)));
        if want && !self.bounds.is_empty() {
            let kind = if self.pinned {
                LayerKind::Popover
            } else {
                LayerKind::Passive
            };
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
    fn name(&self) -> String {
        format!("Source {}: {}", self.number, self.citation.title)
    }
}

impl Widget for InlineCitation {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let w = (text_w(
            &self.number.to_string(),
            ctx.theme.type_scale.label,
            FontWeight::SemiBold,
        ) + 2. * ctx.theme.spacing.s2)
            .max(Self::side(ctx));
        c.constrain(Size::new(w, Self::side(ctx)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.sync(ctx);
        let p = &ctx.theme.palette;
        let fill = state_fill(ctx, self.hovered, self.pressed, false);
        let bg = if fill.a == 0 { p.surface_sunken } else { fill };
        let mut children = Vec::new();
        if let Some(card) = self.pop.rect() {
            let s = ctx.theme.spacing;
            let t = &ctx.theme.type_scale;
            let mut y = card.y + s.s3;
            let mut kids = vec![
                LayoutNode::new(
                    self.pop.id().derived(0),
                    self.citation.title.clone(),
                    WidgetRole::Text,
                    Rect::new(
                        card.x + s.s3,
                        y,
                        card.width - 2. * s.s3,
                        font::line_height(t.copy),
                    ),
                )
                .with_semantics(
                    Semantics::new(AccessRole::StaticText).named(self.citation.title.clone()),
                )
                .with_contrast(p.text, p.surface_overlay, false),
            ];
            y += font::line_height(t.copy) + s.s1;
            kids.push(
                LayoutNode::new(
                    self.pop.id().derived(1),
                    self.citation.host(),
                    WidgetRole::Text,
                    Rect::new(
                        card.x + s.s3,
                        y,
                        card.width - 2. * s.s3,
                        font::line_height(t.label),
                    ),
                )
                .with_semantics(Semantics::new(AccessRole::StaticText).named(self.citation.host()))
                .with_contrast(p.muted, p.surface_overlay, false),
            );
            children.push(
                LayoutNode::new(self.pop.id(), "Source card", WidgetRole::Overlay, card)
                    .with_semantics(
                        Semantics::new(AccessRole::Tooltip).named(self.citation.snippet.clone()),
                    )
                    .with_contrast(p.text, p.surface_overlay, false)
                    .with_children(kids),
            );
        }
        LayoutNode::new(self.id, self.name(), WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::Link)
                    .named(self.name())
                    .described(self.citation.host())
                    .expanded(self.pop.is_open()),
            )
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_contrast(p.text, bg, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.bounds;
        let radii = CornerRadii::all(t.radii.pill);
        c.fill_rounded_rect(r, radii, p.surface_sunken);
        let fill = state_fill(ctx, self.hovered, self.pressed, false);
        if fill.a != 0 {
            c.fill_rounded_rect(r, radii, fill);
        }
        c.stroke_rounded_rect(r, radii, t.border_width(), p.control_border(self.hovered));
        text_in(
            c,
            r,
            &self.number.to_string(),
            t.type_scale.label,
            FontWeight::SemiBold,
            p.text,
            true,
        );
        if ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
        }
        if let Some(card) = self.pop.rect() {
            self.pop.paint_surface(c, ctx);
            let tt = &t.type_scale;
            let mut y = card.y + s.s3;
            let w = card.width - 2. * s.s3;
            text_in(
                c,
                Rect::new(card.x + s.s3, y, w, font::line_height(tt.copy)),
                &self.citation.title,
                tt.copy,
                FontWeight::SemiBold,
                p.text,
                false,
            );
            y += font::line_height(tt.copy) + s.s1;
            text_in(
                c,
                Rect::new(card.x + s.s3, y, w, font::line_height(tt.label)),
                &clip_host(&self.citation.host(), w, tt.label, FontWeight::Medium),
                tt.label,
                FontWeight::Medium,
                p.muted,
                false,
            );
            y += font::line_height(tt.label) + s.s2;
            let side = crate::text::bidi::direction(&self.citation.snippet);
            for line in self.card_lines(ctx) {
                crate::widgets::paragraph_line(
                    c,
                    Rect::new(card.x + s.s3, y, w, font::line_height(tt.copy)),
                    &line,
                    tt.copy,
                    FontWeight::Regular,
                    p.text,
                    side,
                );
                y += font::line_height(tt.copy);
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
            // A long press on touch screens, where nothing hovers, opens the card to read.
            Event::ContextMenu { pos } if self.bounds.contains_half_open(pos) => {
                self.pinned = true;
                self.pressed = false;
                resp = EventResponse::HANDLED_REPAINT;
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
                self.activated |= self.bounds.contains_half_open(pos);
                resp = EventResponse::HANDLED_REPAINT;
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } if ctx.is_focused(self.id) => {
                self.activated = true;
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

/// Collapsible "Used N sources" list.
#[derive(Debug)]
pub struct Sources {
    id: WidgetId,
    items: Vec<Citation>,
    expanded: bool,
    targets: Targets,
    bounds: Rect,
    activated: Option<usize>,
}

impl Sources {
    /// Creates a collapsed list.
    #[must_use]
    pub fn new(items: Vec<Citation>) -> Self {
        Self {
            id: WidgetId::next(),
            items,
            expanded: false,
            targets: Targets::default(),
            bounds: Rect::ZERO,
            activated: None,
        }
    }
    /// Starts expanded.
    #[must_use]
    pub fn with_expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }
    /// Whether the list is expanded.
    #[must_use]
    pub fn is_expanded(&self) -> bool {
        self.expanded
    }
    /// Expands or collapses the list.
    pub fn set_expanded(&mut self, expanded: bool) {
        self.expanded = expanded;
    }
    /// Takes the index of the activated source (open its URL).
    pub fn take_activated(&mut self) -> Option<usize> {
        self.activated.take()
    }
    fn title(&self) -> String {
        match self.items.len() {
            1 => "Used 1 source".into(),
            n => format!("Used {n} sources"),
        }
    }
    fn row_h(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height()
    }
    /// Touch rows keep their distance.
    fn row_gap(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            0.
        }
    }
    fn height(&self, ctx: &UiContext<'_>) -> f32 {
        let pad = ctx.theme.spacing.s1;
        let rows = if self.expanded {
            self.items.len() as f32
        } else {
            0.
        };
        2. * pad + Self::row_h(ctx) * (1. + rows) + Self::row_gap(ctx) * rows
    }
}

impl Widget for Sources {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(ctx.theme.spacing.s8 * 12., self.height(ctx)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let p = &t.palette;
        let pad = t.spacing.s1;
        let h = self.height(ctx);
        self.bounds = Rect::new(r.x, r.y, r.width, h.min(r.height.max(h)));
        let inner = Rect::new(r.x + pad, r.y + pad, r.width - 2. * pad, Self::row_h(ctx));
        let mut rects = vec![inner];
        if self.expanded {
            for i in 0..self.items.len() {
                rects.push(Rect::new(
                    inner.x,
                    inner.bottom() + i as f32 * Self::row_h(ctx),
                    inner.width,
                    Self::row_h(ctx),
                ));
            }
        }
        for (i, row) in rects.iter_mut().enumerate() {
            row.y += i as f32 * Self::row_gap(ctx);
        }
        let n = rects.len();
        self.targets.set(rects, vec![true; n]);
        let mut nodes = Vec::new();
        for i in 0..n {
            let (name, sem) = if i == 0 {
                (
                    self.title(),
                    Semantics::new(AccessRole::Button)
                        .named(self.title())
                        .expanded(self.expanded),
                )
            } else {
                let c = &self.items[i - 1];
                (
                    format!("{}. {}", i, c.title),
                    Semantics::new(AccessRole::Link)
                        .named(format!("{}. {}", i, c.title))
                        .described(c.host()),
                )
            };
            let fill = state_fill(
                ctx,
                self.targets.hover == Some(i),
                self.targets.pressed == Some(i),
                false,
            );
            let bg = if fill.a == 0 { p.surface } else { fill };
            nodes.push(
                LayoutNode::new(
                    self.targets.ids[i],
                    name,
                    WidgetRole::Control,
                    self.targets.rects[i],
                )
                .with_semantics(sem)
                .with_contrast(p.text, bg, false),
            );
        }
        LayoutNode::new(self.id, "Sources", WidgetRole::Surface, self.bounds)
            .with_semantics(Semantics::new(AccessRole::Group).named("Sources"))
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let size = t.type_scale.copy;
        let outer = CornerRadii::all(t.radii.lg);
        let inner = outer.inner(s.s1);
        c.fill_rounded_rect(self.bounds, outer, p.surface);
        c.stroke_rounded_rect(self.bounds, outer, t.border_width(), p.border);
        for i in 0..self.targets.len() {
            let r = self.targets.rects[i];
            let fill = state_fill(
                ctx,
                self.targets.hover == Some(i),
                self.targets.pressed == Some(i),
                false,
            );
            if fill.a != 0 {
                c.fill_rounded_rect(r, inner, fill);
            }
            if i == 0 {
                text_in(
                    c,
                    r.inset(Insets::symmetric(s.s3, 0.)),
                    &self.title(),
                    size,
                    FontWeight::Medium,
                    p.text,
                    false,
                );
                let icon = if self.expanded {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                };
                icon_in(
                    c,
                    Rect::new(r.right() - s.s8, r.y, s.s8, r.height),
                    icon,
                    p.muted,
                    ctx,
                );
            } else {
                let cit = &self.items[i - 1];
                let num = Rect::new(r.x + s.s2, r.y, s.s6, r.height);
                text_in(
                    c,
                    num,
                    &format!("{i}"),
                    t.type_scale.label,
                    FontWeight::SemiBold,
                    p.muted,
                    true,
                );
                let size_h = t.type_scale.label;
                let host = clip_host(&cit.host(), r.width * 0.35, size_h, FontWeight::Regular);
                let hw = text_w(&host, size_h, FontWeight::Regular).min(r.width * 0.35);
                text_in(
                    c,
                    Rect::new(r.right() - s.s3 - hw, r.y, hw, r.height),
                    &host,
                    t.type_scale.label,
                    FontWeight::Regular,
                    p.muted,
                    false,
                );
                let tx = num.right() + s.s1;
                text_in(
                    c,
                    Rect::new(
                        tx,
                        r.y,
                        (r.right() - s.s3 - hw - s.s2 - tx).max(0.),
                        r.height,
                    ),
                    &cit.title,
                    size,
                    FontWeight::Regular,
                    p.text,
                    false,
                );
            }
            self.targets.ring(c, i, inner, self.id, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::KeyDown { key: Key::Tab, .. } = e {
            return EventResponse::IGNORED;
        }
        let cur = self.targets.current();
        if let Event::KeyDown { key, .. } = e {
            if ctx.is_focused(self.id) && cur == Some(0) {
                match key {
                    Key::ArrowRight | Key::ArrowLeft => {
                        let want = *key == Key::ArrowRight;
                        if want != self.expanded {
                            self.expanded = want;
                            return EventResponse::HANDLED_REPAINT;
                        }
                    }
                    _ => {}
                }
            }
        }
        let (r, act) = self.targets.handle(e, self.id, ctx, false);
        if let Some(i) = act {
            if i == 0 {
                self.expanded = !self.expanded;
            } else if self
                .items
                .get(i - 1)
                .is_some_and(|c| display_host(&c.url).is_some())
            {
                self.activated = Some(i - 1);
            }
        }
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = self.targets.index_of(target) {
            if i == 0 {
                match action {
                    AccessAction::Expand => {
                        self.expanded = true;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    AccessAction::Collapse => {
                        self.expanded = false;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    _ => {}
                }
            }
            self.targets.active = Some(i);
            let c = self.targets.rects[i].center();
            return part_action(self, c, action, ctx);
        }
        keyboard_action(self, target, action, ctx)
    }
}
