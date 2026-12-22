//! Searchable, provider-grouped model dropdown.

use super::chat_kit::{Pop, icon_in, state_fill, text_in, text_w};
use crate::{
    AccessAction, AccessRole, Canvas, ClipPolicy, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, IconName, Insets, Key, LayerKind, LayerStack, LayoutNode, MouseButton,
    OverlapPolicy, Point, Rect, SearchField, Semantics, Size, UiContext, Widget, WidgetId,
    WidgetRole, font,
    overlay::{AnchorPlacement, window_viewport},
    widget::keyboard_action,
};
use std::{cell::RefCell, rc::Rc};

/// One model offered by [`ModelSelector`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOption {
    /// Stable identifier reported to the app.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Provider used for grouping.
    pub provider: String,
    /// Capability badges (`"Vision"`, `"Tools"`, `"128k"`).
    pub capabilities: Vec<String>,
}

impl ModelOption {
    /// Creates an option without capabilities.
    #[must_use]
    pub fn new(id: &str, name: &str, provider: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            provider: provider.into(),
            capabilities: Vec::new(),
        }
    }
    /// Adds capability badges.
    #[must_use]
    pub fn with_capabilities(mut self, caps: &[&str]) -> Self {
        self.capabilities = caps.iter().map(|c| (*c).to_string()).collect();
        self
    }
    fn matches(&self, q: &str) -> bool {
        let q = q.trim().to_lowercase();
        q.is_empty()
            || self.name.to_lowercase().contains(&q)
            || self.provider.to_lowercase().contains(&q)
            || self
                .capabilities
                .iter()
                .any(|c| c.to_lowercase().contains(&q))
    }
}

enum Row {
    Header(String),
    Option(usize),
}

/// Trigger button plus a popup with a search field and provider-grouped model rows.
///
/// Typing filters, Up/Down/Home/End move the highlighted row, Enter selects, Escape closes
/// (via the shared [`LayerStack`]). The selected row carries a dot *and* a selected fill.
pub struct ModelSelector {
    id: WidgetId,
    options: Vec<ModelOption>,
    option_ids: Vec<WidgetId>,
    selected: Option<usize>,
    changed: bool,
    search: SearchField,
    query: String,
    rows: Vec<Row>,
    /// Top of every row and the height of them all, as last placed.
    tops: Vec<f32>,
    content: f32,
    active: Option<usize>,
    scroll: f32,
    pop: Pop,
    viewport: Option<Rect>,
    trigger: Rect,
    search_rect: Rect,
    list: Rect,
    hover_trigger: bool,
    press_trigger: bool,
    pressed_row: Option<usize>,
    disabled: bool,
}

impl std::fmt::Debug for ModelSelector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelSelector")
            .field("selected", &self.selected)
            .field("open", &self.pop.is_open())
            .finish()
    }
}

impl ModelSelector {
    /// Creates a selector; the first option is selected.
    #[must_use]
    pub fn new(options: Vec<ModelOption>) -> Self {
        let n = options.len();
        let mut s = Self {
            id: WidgetId::next(),
            option_ids: (0..n).map(|_| WidgetId::next()).collect(),
            selected: (n > 0).then_some(0),
            options,
            changed: false,
            search: SearchField::new().with_placeholder("Search models"),
            query: String::new(),
            rows: Vec::new(),
            tops: Vec::new(),
            content: 0.,
            active: None,
            scroll: 0.,
            pop: Pop::new(),
            viewport: None,
            trigger: Rect::ZERO,
            search_rect: Rect::ZERO,
            list: Rect::ZERO,
            hover_trigger: false,
            press_trigger: false,
            pressed_row: None,
            disabled: false,
        };
        s.rebuild();
        s
    }
    /// Selects the option with `id`.
    #[must_use]
    pub fn with_selected(mut self, id: &str) -> Self {
        self.selected = self
            .options
            .iter()
            .position(|o| o.id == id)
            .or(self.selected);
        self
    }
    /// Shares the app layer stack.
    #[must_use]
    pub fn with_layers(mut self, stack: Rc<RefCell<LayerStack>>) -> Self {
        self.pop.bind(stack);
        self
    }
    /// Disables the trigger.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Constrains the popup to `viewport`.
    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }
    /// The selected model.
    #[must_use]
    pub fn selected(&self) -> Option<&ModelOption> {
        self.selected.and_then(|i| self.options.get(i))
    }
    /// Consumes the selection-changed flag.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Whether the popup is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.pop.is_open()
    }
    /// The popup's bounds while open.
    #[must_use]
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.pop.rect()
    }
    /// Current search query.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }
    /// Names of the models currently matching the query, in display order.
    #[must_use]
    pub fn visible_models(&self) -> Vec<&str> {
        self.rows
            .iter()
            .filter_map(|r| match r {
                Row::Option(i) => Some(self.options[*i].name.as_str()),
                Row::Header(_) => None,
            })
            .collect()
    }

    fn rebuild(&mut self) {
        let mut providers: Vec<&str> = Vec::new();
        for o in self.options.iter().filter(|o| o.matches(&self.query)) {
            if !providers.contains(&o.provider.as_str()) {
                providers.push(&o.provider);
            }
        }
        let mut rows = Vec::new();
        for p in providers {
            rows.push(Row::Header(p.to_string()));
            for (i, o) in self.options.iter().enumerate() {
                if o.provider == p && o.matches(&self.query) {
                    rows.push(Row::Option(i));
                }
            }
        }
        self.rows = rows;
        self.active = self
            .rows
            .iter()
            .position(|r| matches!(r, Row::Option(i) if Some(*i) == self.selected))
            .or_else(|| self.rows.iter().position(|r| matches!(r, Row::Option(_))));
        self.scroll = 0.;
    }
    fn header_h(ctx: &UiContext<'_>) -> f32 {
        font::line_height(ctx.theme.type_scale.label) + ctx.theme.spacing.s2 + ctx.theme.spacing.s1
    }
    fn row_h(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height()
    }
    fn row_height(&self, i: usize, ctx: &UiContext<'_>) -> f32 {
        match self.rows[i] {
            Row::Header(_) => Self::header_h(ctx),
            Row::Option(_) => Self::row_h(ctx),
        }
    }
    /// Positions the rows once per placement, so lookups stay constant time.
    fn measure_rows(&mut self, ctx: &UiContext<'_>) {
        let g = crate::widgets::option_gap(ctx);
        let mut y = 0.;
        let mut tops = Vec::with_capacity(self.rows.len());
        for i in 0..self.rows.len() {
            tops.push(y);
            y += self.row_height(i, ctx) + g;
        }
        self.content = if tops.is_empty() { 0. } else { y - g };
        self.tops = tops;
    }
    fn row_top(&self, i: usize) -> f32 {
        self.tops.get(i).copied().unwrap_or(0.)
    }
    fn popup_width(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 11.
    }
    fn max_list(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let cap = Self::row_h(ctx) * 7.;
        match self.viewport.or_else(window_viewport) {
            Some(v) => {
                cap.min((v.height - Self::row_h(ctx) - s.s2 * 4. - s.s4).max(Self::row_h(ctx)))
            }
            None => cap,
        }
    }
    fn list_h(&self, ctx: &UiContext<'_>) -> f32 {
        if self.rows.is_empty() {
            Self::row_h(ctx)
        } else {
            self.content.min(self.max_list(ctx))
        }
    }
    fn popup_size(&self, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        Size::new(
            Self::popup_width(ctx),
            s.s2 + Self::row_h(ctx) + s.s2 + self.list_h(ctx) + s.s2,
        )
    }
    fn place(&mut self, ctx: &UiContext<'_>) {
        self.measure_rows(ctx);
        let size = self.popup_size(ctx);
        let r = self.pop.open(
            self.trigger,
            size,
            self.viewport,
            AnchorPlacement::BottomStart,
            LayerKind::Popover,
            ctx,
        );
        let s = ctx.theme.spacing;
        self.search_rect = Rect::new(
            r.x + s.s2,
            r.y + s.s2,
            r.width - 2. * s.s2,
            Self::row_h(ctx),
        );
        self.list = Rect::new(
            r.x + s.s2,
            self.search_rect.bottom() + s.s2,
            r.width - 2. * s.s2,
            self.list_h(ctx),
        );
        let max = (self.content - self.list.height).max(0.);
        self.scroll = self.scroll.clamp(0., max);
    }
    fn open(&mut self, ctx: &UiContext<'_>) {
        self.query.clear();
        self.search.set_value("");
        self.rebuild();
        self.place(ctx);
        self.reveal(ctx);
    }
    fn close(&mut self) {
        self.pop.close();
        self.pressed_row = None;
    }
    fn row_rect(&self, i: usize, ctx: &UiContext<'_>) -> Rect {
        Rect::new(
            self.list.x,
            self.list.y + self.row_top(i) - self.scroll,
            self.list.width,
            self.row_height(i, ctx),
        )
    }
    fn row_at(&self, p: Point, ctx: &UiContext<'_>) -> Option<usize> {
        if !self.list.contains_half_open(p) {
            return None;
        }
        let y = p.y - self.list.y + self.scroll;
        let i = self.tops.partition_point(|&top| top <= y).checked_sub(1)?;
        (matches!(self.rows.get(i), Some(Row::Option(_)))
            && self.row_rect(i, ctx).contains_half_open(p))
        .then_some(i)
    }
    fn reveal(&mut self, ctx: &UiContext<'_>) {
        let Some(i) = self.active else { return };
        let top = self.row_top(i);
        let bottom = top + self.row_height(i, ctx);
        if top < self.scroll {
            self.scroll = top;
            // Keep the group header in view when moving to its first option.
            if i > 0 && matches!(self.rows[i - 1], Row::Header(_)) {
                self.scroll = self.row_top(i - 1);
            }
        } else if bottom > self.scroll + self.list.height {
            self.scroll = bottom - self.list.height;
        }
    }
    fn step(&mut self, delta: isize, ctx: &UiContext<'_>) {
        let opts: Vec<usize> = (0..self.rows.len())
            .filter(|&i| matches!(self.rows[i], Row::Option(_)))
            .collect();
        if opts.is_empty() {
            return;
        }
        let pos = self.active.and_then(|a| opts.iter().position(|&o| o == a));
        let next = match (pos, delta) {
            (None, _) => 0,
            (Some(p), d) => (p as isize + d).clamp(0, opts.len() as isize - 1) as usize,
        };
        self.active = Some(opts[next]);
        self.reveal(ctx);
    }
    fn choose(&mut self, row: usize) {
        if let Row::Option(i) = self.rows[row] {
            self.changed |= self.selected != Some(i);
            self.selected = Some(i);
        }
        self.close();
    }
    fn trigger_label(&self) -> String {
        self.selected()
            .map_or("Select model".into(), |o| o.name.clone())
    }
    fn sctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: Some(self.search.id()),
            ..*ctx
        }
    }
}

impl Widget for ModelSelector {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let w = text_w(
            &self.trigger_label(),
            crate::widgets::copy_size(ctx),
            FontWeight::Medium,
        ) + s.s3
            + s.s2
            + s.s4
            + s.s3;
        c.constrain(Size::new(w, ctx.control_height()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.trigger = r;
        let p = &ctx.theme.palette;
        if self.pop.is_open() && self.pop.is_top() {
            self.place(ctx);
        }
        let bg = if self.press_trigger {
            p.press
        } else if self.hover_trigger {
            p.hover
        } else {
            p.surface_control
        };
        let mut trig = Semantics::new(AccessRole::ComboBox)
            .named("Model")
            .expanded(self.pop.is_open())
            .disabled(self.disabled)
            .read_only(true);
        trig = trig.with_text_value(self.trigger_label());
        let mut children = Vec::new();
        if let Some(popup) = self.pop.rect() {
            let sctx = self.sctx(ctx);
            let search_node = self.search.layout(self.search_rect, &sctx);
            let mut rows = Vec::new();
            for i in 0..self.rows.len() {
                let rr = self.row_rect(i, ctx);
                if rr.bottom() <= self.list.y || rr.y >= self.list.bottom() {
                    continue;
                }
                match &self.rows[i] {
                    Row::Header(h) => rows.push(
                        LayoutNode::new(self.id.derived(i as u32), h.clone(), WidgetRole::Text, rr)
                            .with_semantics(Semantics::new(AccessRole::StaticText).named(h.clone()))
                            .with_contrast(p.muted, p.surface_overlay, false),
                    ),
                    Row::Option(o) => {
                        let fill = if self.pressed_row == Some(i) {
                            p.press
                        } else if self.selected == Some(*o) {
                            p.selected
                        } else if self.active == Some(i) {
                            p.hover
                        } else {
                            p.surface_overlay
                        };
                        rows.push(
                            LayoutNode::new(
                                self.option_ids[*o],
                                self.options[*o].name.clone(),
                                WidgetRole::Control,
                                rr,
                            )
                            .with_semantics(
                                Semantics::new(AccessRole::ListBoxOption)
                                    .named(self.options[*o].name.clone())
                                    .described(format!(
                                        "{} {}",
                                        self.options[*o].provider,
                                        self.options[*o].capabilities.join(", ")
                                    ))
                                    .selected(self.selected == Some(*o)),
                            )
                            .with_contrast(p.text, fill, false),
                        );
                    }
                }
            }
            if self.rows.is_empty() {
                rows.push(
                    LayoutNode::new(
                        self.id.derived(u32::MAX),
                        "No matching models",
                        WidgetRole::Text,
                        self.list,
                    )
                    .with_semantics(
                        Semantics::new(AccessRole::StaticText).named("No matching models"),
                    )
                    .with_contrast(p.muted, p.surface_overlay, false),
                );
            }
            let list = LayoutNode::new(
                self.id.derived(u32::MAX - 1),
                "Model list",
                WidgetRole::Container,
                self.list,
            )
            .with_semantics(Semantics::new(AccessRole::ListBox).named("Models"))
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_children(rows);
            children.push(
                LayoutNode::new(self.pop.id(), "Models", WidgetRole::Overlay, popup)
                    .with_children(vec![search_node, list]),
            );
        }
        LayoutNode::new(self.id, "Model", WidgetRole::Control, r)
            .with_semantics(trig)
            .with_interactive(!self.disabled)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_contrast(
                if self.disabled { p.muted } else { p.text },
                if self.disabled { p.bg } else { bg },
                false,
            )
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.trigger;
        let radii = CornerRadii::all(t.radii.control());
        let size = crate::widgets::copy_size(ctx);
        if ctx.is_focus_visible(self.id) && !self.disabled {
            c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
        }
        let bg = if self.disabled {
            p.bg
        } else if self.press_trigger {
            p.press
        } else if self.hover_trigger {
            p.hover
        } else {
            p.surface_control
        };
        c.fill_rounded_rect(r, radii, bg);
        c.stroke_rounded_rect(
            r,
            radii,
            t.border_width(),
            if self.disabled {
                p.border_subtle
            } else {
                p.field_border(self.hover_trigger)
            },
        );
        text_in(
            c,
            Rect::new(
                r.x + s.s3,
                r.y,
                (r.width - s.s3 - s.s2 - s.s4 - s.s3).max(0.),
                r.height,
            ),
            &self.trigger_label(),
            size,
            FontWeight::Medium,
            if self.disabled { p.muted } else { p.text },
            false,
        );
        icon_in(
            c,
            Rect::new(r.right() - s.s3 - s.s4, r.y, s.s4, r.height),
            if self.pop.is_open() {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            },
            p.muted,
            ctx,
        );
        let Some(popup) = self.pop.rect() else { return };
        let _ = popup;
        self.pop.paint_surface(c, ctx);
        self.search.paint(c, &self.sctx(ctx));
        c.push_clip(self.list);
        let inner = CornerRadii::all(t.radii.lg).inner(s.s2);
        if self.rows.is_empty() {
            text_in(
                c,
                self.list.inset(Insets::symmetric(s.s3, 0.)),
                "No matching models",
                size,
                FontWeight::Regular,
                p.muted,
                false,
            );
        }
        for i in 0..self.rows.len() {
            let rr = self.row_rect(i, ctx);
            if rr.bottom() <= self.list.y || rr.y >= self.list.bottom() {
                continue;
            }
            match &self.rows[i] {
                Row::Header(h) => text_in(
                    c,
                    Rect::new(
                        rr.x + s.s3,
                        rr.y + s.s1,
                        rr.width - 2. * s.s3,
                        rr.height - s.s1,
                    ),
                    h,
                    t.type_scale.label,
                    FontWeight::SemiBold,
                    p.muted,
                    false,
                ),
                Row::Option(o) => {
                    let o = *o;
                    let fill = if self.pressed_row == Some(i) {
                        p.press
                    } else if self.selected == Some(o) {
                        p.selected
                    } else if self.active == Some(i) {
                        p.hover
                    } else {
                        state_fill(ctx, false, false, false)
                    };
                    if fill.a != 0 {
                        c.fill_rounded_rect(rr, inner, fill);
                    }
                    if self.selected == Some(o) {
                        c.fill_circle(Point::new(rr.x + s.s3, rr.center().y), s.s1, p.accent_ink);
                    }
                    // Capability badges from the right while they fit.
                    let label = t.type_scale.label;
                    let mut right = rr.right() - s.s2;
                    let name_w = text_w(&self.options[o].name, size, FontWeight::Regular);
                    let min_left = rr.x + s.s6 + name_w + s.s2;
                    for cap in self.options[o].capabilities.iter().rev() {
                        let w = text_w(cap, label, FontWeight::Medium) + 2. * s.s2;
                        if right - w < min_left {
                            break;
                        }
                        let bh = font::line_height(label) + s.s1;
                        let b = Rect::new(right - w, rr.center().y - bh * 0.5, w, bh);
                        c.fill_rounded_rect(b, CornerRadii::all(t.radii.pill), p.surface_sunken);
                        c.stroke_rounded_rect(
                            b,
                            CornerRadii::all(t.radii.pill),
                            t.border_width(),
                            p.border_subtle,
                        );
                        text_in(c, b, cap, label, FontWeight::Medium, p.text, true);
                        right -= w + s.s1;
                    }
                    text_in(
                        c,
                        Rect::new(rr.x + s.s6, rr.y, (right - rr.x - s.s6).max(0.), rr.height),
                        &self.options[o].name,
                        size,
                        FontWeight::Regular,
                        p.text,
                        false,
                    );
                }
            }
        }
        c.pop_clip();
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if !ctx.is_focused(self.id) || self.disabled || !self.pop.is_open() || !self.pop.is_top() {
            return None;
        }
        self.search.ime_cursor_rect(&self.sctx(ctx))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let repaint = EventResponse::HANDLED_REPAINT;
        if self.disabled {
            return EventResponse::IGNORED;
        }
        if self.pop.is_open() {
            if let Some(r) = self.pop.dismissal(e) {
                return r;
            }
            match e {
                Event::KeyDown { key, .. } => {
                    match key {
                        Key::ArrowDown => self.step(1, ctx),
                        Key::ArrowUp => self.step(-1, ctx),
                        Key::Home => {
                            self.active = None;
                            self.step(1, ctx);
                        }
                        Key::End => self.step(isize::MAX / 2, ctx),
                        Key::Enter => {
                            if let Some(a) = self.active {
                                self.choose(a);
                            }
                        }
                        Key::Tab => {
                            self.close();
                            return EventResponse {
                                needs_repaint: true,
                                ..EventResponse::IGNORED
                            };
                        }
                        _ => {
                            let sc = self.sctx(ctx);
                            let r = self.search.handle_event(e, &sc);
                            self.sync_query(ctx);
                            return EventResponse {
                                needs_repaint: true,
                                ..r.in_popup(e)
                            };
                        }
                    }
                    return repaint;
                }
                Event::PointerMove(pos) => {
                    let before = (self.active, self.hover_trigger);
                    if let Some(i) = self.row_at(*pos, ctx) {
                        self.active = Some(i);
                    }
                    let sc = self.sctx(ctx);
                    let r = self.search.handle_event(e, &sc);
                    self.hover_trigger = self.trigger.contains_half_open(*pos);
                    return r.merge(EventResponse {
                        handled: true,
                        needs_repaint: before != (self.active, self.hover_trigger),
                        ..EventResponse::IGNORED
                    });
                }
                Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    ..
                } => {
                    if self.trigger.contains_half_open(*pos) {
                        self.close();
                        return EventResponse {
                            request_focus: true,
                            ..repaint
                        };
                    }
                    if let Some(i) = self.row_at(*pos, ctx) {
                        self.pressed_row = Some(i);
                        return repaint;
                    }
                    if self.search_rect.contains_half_open(*pos) {
                        let sc = self.sctx(ctx);
                        let r = self.search.handle_event(e, &sc);
                        self.sync_query(ctx);
                        return r.merge(repaint);
                    }
                    return repaint;
                }
                Event::PointerUp {
                    pos,
                    button: MouseButton::Left,
                    ..
                } => {
                    if let Some(i) = self.pressed_row.take() {
                        if self.row_at(*pos, ctx) == Some(i) {
                            self.choose(i);
                        }
                        return repaint;
                    }
                    let sc = self.sctx(ctx);
                    let r = self.search.handle_event(e, &sc);
                    self.sync_query(ctx);
                    return r;
                }
                Event::Scroll { pos, delta_y, .. } if self.list.contains_half_open(*pos) => {
                    let max = (self.content - self.list.height).max(0.);
                    let old = self.scroll;
                    self.scroll = (self.scroll + delta_y).clamp(0., max);
                    return EventResponse {
                        handled: true,
                        needs_repaint: old != self.scroll,
                        ..EventResponse::IGNORED
                    };
                }
                Event::FocusLost => {
                    self.close();
                    return EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                }
                Event::TextInput(_)
                | Event::Ime(_)
                | Event::Tick { .. }
                | Event::MultiClick { .. } => {
                    let sc = self.sctx(ctx);
                    let r = self.search.handle_event(e, &sc);
                    self.sync_query(ctx);
                    return r;
                }
                _ => return EventResponse::IGNORED,
            }
        }
        match *e {
            Event::PointerMove(p) => {
                let h = self.trigger.contains_half_open(p);
                let changed = h != self.hover_trigger;
                self.hover_trigger = h;
                EventResponse {
                    needs_repaint: changed,
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.trigger.contains_half_open(pos) => {
                self.press_trigger = true;
                EventResponse {
                    request_focus: true,
                    ..repaint
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.press_trigger => {
                self.press_trigger = false;
                if self.trigger.contains_half_open(pos) {
                    self.open(ctx);
                }
                repaint
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' ') | Key::ArrowDown,
                ..
            } if ctx.is_focused(self.id) => {
                self.open(ctx);
                repaint
            }
            Event::FocusLost => {
                self.hover_trigger = false;
                self.press_trigger = false;
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            _ => EventResponse::IGNORED,
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(o) = self.option_ids.iter().position(|&i| i == target) {
            if matches!(action, AccessAction::Press) {
                self.changed |= self.selected != Some(o);
                self.selected = Some(o);
                self.close();
                return EventResponse::HANDLED_REPAINT;
            }
        }
        if target == self.id {
            match action {
                AccessAction::Expand if !self.pop.is_open() => {
                    self.open(ctx);
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                AccessAction::Collapse if self.pop.is_open() => {
                    self.close();
                    return EventResponse::HANDLED_REPAINT;
                }
                _ => {}
            }
        }
        keyboard_action(self, target, action, ctx)
    }
}

impl ModelSelector {
    #[doc(hidden)]
    #[must_use]
    pub fn pop_layer_id_for_tests(&self) -> WidgetId {
        self.pop.id()
    }
    #[doc(hidden)]
    #[must_use]
    pub fn option_id_for_tests(&self, index: usize) -> WidgetId {
        self.option_ids[index]
    }
    fn sync_query(&mut self, ctx: &UiContext<'_>) {
        if self.search.take_changed() {
            self.query = self.search.value().to_string();
            self.rebuild();
            self.place(ctx);
        }
    }
}
