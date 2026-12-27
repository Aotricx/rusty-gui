//! Page headings, action bars, responsive detail grids and master/detail navigation.
use super::{
    card::{child_ctx, full, navigate, text_node, width},
    copy_size, label,
    list::{List, ListRowItem, ListVariant},
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, BackPhase, Button, Canvas, Constraints,
    CornerRadii, Event, EventResponse, Insets, Key, LayoutNode, Rect, Semantics, Size, Theme,
    UiContext, Widget, WidgetId, WidgetRole, font,
};

macro_rules! heading {
    ($name:ident,$doc:literal,$size:ident,$color:ident,$format:expr) => {
        #[doc=$doc]
        #[derive(Debug)]
        pub struct $name {
            id: WidgetId,
            bounds: Rect,
            text: String,
        }
        impl $name {
            /// Creates a heading from plain text.
            pub fn new(s: impl Into<String>) -> Self {
                Self {
                    id: WidgetId::next(),
                    bounds: Rect::ZERO,
                    text: ($format)(s.into()),
                }
            }
        }
        impl Widget for $name {
            fn id(&self) -> WidgetId {
                self.id
            }
            fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
                let size = ctx.theme.type_scale.$size;
                c.constrain(Size::new(width(&self.text, size), font::line_height(size)))
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
                self.bounds = r;
                let p = &ctx.theme.palette;
                text_node(self.id, &self.text, r, p.$color, p.bg)
            }
            fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                label(
                    c,
                    self.bounds,
                    &self.text,
                    ctx.theme.type_scale.$size,
                    ctx.theme.palette.$color,
                    false,
                );
            }
            fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
                EventResponse::IGNORED
            }
        }
    };
}
heading!(
    Eyebrow,
    "Small, spaced uppercase section label.",
    label,
    muted,
    |s: String| s
        .to_uppercase()
        .chars()
        .map(|c| c.to_string())
        .collect::<Vec<_>>()
        .join(" ")
);
heading!(
    SectionTitle,
    "A section heading.",
    heading,
    text,
    |s: String| s
);

/// Page heading with an optional subtitle and trailing action.
#[derive(Debug)]
pub struct PageHeader {
    id: WidgetId,
    title: String,
    subtitle: Option<String>,
    action: Option<Button>,
    title_rect: Rect,
    subtitle_rect: Rect,
}
impl PageHeader {
    /// Creates a heading.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            title: title.into(),
            subtitle: None,
            action: None,
            title_rect: Rect::ZERO,
            subtitle_rect: Rect::ZERO,
        }
    }
    /// Adds a subtitle.
    #[must_use]
    pub fn with_subtitle(mut self, s: impl Into<String>) -> Self {
        self.subtitle = Some(s.into());
        self
    }
    /// Adds an interactive trailing button.
    #[must_use]
    pub fn with_action(mut self, s: impl Into<String>) -> Self {
        self.action = Some(Button::new(s));
        self
    }
    /// Consumes a pending action.
    pub fn was_clicked(&mut self) -> bool {
        self.action.as_mut().is_some_and(Button::was_clicked)
    }
    fn height(&self, t: &Theme) -> f32 {
        font::line_height(t.type_scale.display)
            + if self.subtitle.is_some() {
                t.spacing.s1 + font::line_height(t.type_scale.copy)
            } else {
                0.
            }
    }
}
impl Widget for PageHeader {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        full(
            c,
            self.height(ctx.theme).max(if self.action.is_some() {
                ctx.control_height()
            } else {
                0.
            }),
            ctx.theme,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let p = &t.palette;
        let mut root = LayoutNode::new(self.id, "PageHeader", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Heading(1)).named(&self.title));
        let mut w = r.width;
        if let Some(action) = &mut self.action {
            let size = action.measure(
                Constraints::loose(Size::new(
                    (w * 0.5).max(ctx.control_height()).min(w),
                    r.height,
                )),
                ctx,
            );
            let b = Rect::new(
                r.right() - size.width,
                r.center().y - size.height * 0.5,
                size.width,
                size.height,
            );
            root.children.push(action.layout(b, ctx));
            w -= size.width + t.spacing.s3;
        }
        let y = r.center().y - self.height(t).min(r.height) * 0.5;
        self.title_rect = Rect::new(
            r.x,
            y,
            w,
            font::line_height(t.type_scale.display).min(r.height),
        );
        root.children.push(text_node(
            self.id,
            &self.title,
            self.title_rect,
            p.text,
            p.bg,
        ));
        if let Some(s) = &self.subtitle {
            let y = (self.title_rect.bottom() + t.spacing.s1).min(r.bottom());
            self.subtitle_rect = Rect::new(
                r.x,
                y,
                w,
                font::line_height(t.type_scale.copy).min(r.bottom() - y),
            );
            root.children
                .push(text_node(self.id, s, self.subtitle_rect, p.muted, p.bg));
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        label(
            c,
            self.title_rect,
            &self.title,
            t.type_scale.display,
            p.text,
            false,
        );
        if let Some(s) = &self.subtitle {
            label(c, self.subtitle_rect, s, t.type_scale.copy, p.muted, false);
        }
        if let Some(a) = &self.action {
            a.paint(c, &child_ctx(ctx, self.id, a.id()));
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.id {
            return crate::widget::keyboard_action(self, target, action, ctx);
        }
        let id = self.id;
        self.action.as_mut().map_or(EventResponse::IGNORED, |a| {
            let sub = child_ctx(ctx, id, a.id());
            a.handle_accessibility_action(target, action, &sub)
        })
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.action.as_mut().map_or(EventResponse::IGNORED, |a| {
            a.handle_event(e, &child_ctx(ctx, self.id, a.id()))
        })
    }
}

/// Horizontally arranged actions, wrapping at narrow widths.
#[derive(Debug)]
pub struct Toolbar {
    id: WidgetId,
    buttons: Vec<Button>,
    spacer: Option<usize>,
    cursor: usize,
    action: Option<usize>,
    label: Option<String>,
}
impl Toolbar {
    /// Creates actions in left-to-right order.
    pub fn new(labels: Vec<String>) -> Self {
        Self {
            id: WidgetId::next(),
            buttons: labels.into_iter().map(Button::new).collect(),
            spacer: None,
            cursor: 0,
            action: None,
            label: None,
        }
    }
    /// Sets the accessible name of the toolbar (`"Document actions"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Inserts flexible space before this zero-based action.
    #[must_use]
    pub fn with_spacer(mut self, index: usize) -> Self {
        self.spacer = Some(index);
        self
    }
    pub(super) fn buttons_mut(&mut self) -> &mut [Button] {
        &mut self.buttons
    }
    /// Takes the index of the last activated action.
    pub fn take_action(&mut self) -> Option<usize> {
        self.action.take()
    }
    fn slots(&self, r: Rect, ctx: &UiContext<'_>) -> Vec<Rect> {
        let gap = ctx.theme.spacing.touch_gap;
        let mut slots = Vec::new();
        let mut x = r.x;
        let mut y = r.y;
        for button in &self.buttons {
            let size = button.measure(
                Constraints::loose(Size::new(r.width, ctx.control_height())),
                ctx,
            );
            if x > r.x && x + size.width > r.right() {
                x = r.x;
                y += size.height + gap;
            }
            slots.push(Rect::new(x, y, size.width, size.height));
            x += size.width + gap;
        }
        if let Some(start) = self.spacer.filter(|i| *i < slots.len()) {
            let y = slots[start].y;
            let end = start + slots[start..].iter().take_while(|s| s.y == y).count();
            let shift = r.right() - slots[end - 1].right();
            for s in &mut slots[start..end] {
                s.x += shift;
            }
        }
        slots
    }
}
impl Widget for Toolbar {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let r = Rect::new(0., 0., full(c, 0., ctx.theme).width, 0.);
        full(
            c,
            self.slots(r, ctx).last().map_or(0., Rect::bottom),
            ctx.theme,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let slots = self.slots(r, ctx);
        LayoutNode::new(self.id, "Toolbar", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Toolbar)
                    .named(self.label.as_deref().unwrap_or("Actions")),
            )
            .with_children(
                self.buttons
                    .iter_mut()
                    .zip(slots)
                    .map(|(b, r)| b.layout(r, ctx))
                    .collect(),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for (i, b) in self.buttons.iter().enumerate() {
            let sub = child_ctx(ctx, self.id, b.id());
            b.paint(c, if self.cursor == i { &sub } else { ctx });
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.id {
            return crate::widget::keyboard_action(self, target, action, ctx);
        }
        for (i, b) in self.buttons.iter_mut().enumerate() {
            let response = b.handle_accessibility_action(target, action, ctx);
            if super::claimed(&response) {
                if response.request_focus {
                    self.cursor = i;
                }
                if b.was_clicked() {
                    self.action = Some(i);
                }
                return response;
            }
        }
        EventResponse::IGNORED
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::KeyDown {
            key: key @ (Key::Home | Key::End | Key::ArrowLeft | Key::ArrowRight),
            ..
        } = e
        {
            if ctx.is_focused(self.id) && !self.buttons.is_empty() {
                self.cursor =
                    navigate(Some(self.cursor), self.buttons.len(), *key, |_| true).unwrap_or(0);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        let mut result = EventResponse::IGNORED;
        for (i, b) in self.buttons.iter_mut().enumerate() {
            let sub = child_ctx(ctx, self.id, b.id());
            let response = b.handle_event(e, if self.cursor == i { &sub } else { ctx });
            if response.request_focus {
                self.cursor = i;
            }
            if b.was_clicked() {
                self.action = Some(i);
            }
            result = result.merge(response);
        }
        result.release_focus &= !result.request_focus;
        result
    }
}

/// A label and its display value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyValueItem {
    /// Field name.
    pub label: String,
    /// Formatted value.
    pub value: String,
}
impl KeyValueItem {
    /// Creates a field.
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
        }
    }
}
/// Short name for a field in a details grid.
pub type KeyValue = KeyValueItem;
/// Responsive label/value grid with at most three columns.
#[derive(Debug)]
pub struct Details {
    id: WidgetId,
    bounds: Rect,
    items: Vec<KeyValueItem>,
}
impl Details {
    /// Creates a grid in reading order.
    pub fn new(items: Vec<KeyValueItem>) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            items,
        }
    }
    fn columns(&self, w: f32, ctx: &UiContext<'_>) -> usize {
        if ctx.compact {
            1
        } else {
            ((w / (ctx.theme.control_heights.md * 5.)) as usize)
                .clamp(1, 3)
                .min(self.items.len().max(1))
        }
    }
    fn stride(ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        font::line_height(t.type_scale.label)
            + t.spacing.s1
            + font::line_height(copy_size(ctx))
            + t.spacing.s4
    }
    fn slots(&self, i: usize, ctx: &UiContext<'_>) -> [Rect; 3] {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.bounds;
        let n = self.columns(r.width, ctx);
        let stride = Self::stride(ctx);
        let w = (r.width + s.s4) / n as f32;
        let x = r.x + (i % n) as f32 * w;
        let y = r.y + (i / n) as f32 * stride;
        let field = Rect::new(x, y, w - s.s4, stride - s.s4);
        let label = Rect::new(x, y, field.width, font::line_height(t.type_scale.label));
        [
            field,
            label,
            Rect::new(
                x,
                label.bottom() + s.s1,
                field.width,
                font::line_height(copy_size(ctx)),
            ),
        ]
    }
}
impl Widget for Details {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let rows = self
            .items
            .len()
            .div_ceil(self.columns(full(c, 0., ctx.theme).width, ctx));
        full(
            c,
            (rows as f32 * Self::stride(ctx) - ctx.theme.spacing.s4).max(0.),
            ctx.theme,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let p = &ctx.theme.palette;
        let mut n = LayoutNode::new(self.id, "Details", WidgetRole::Container, r);
        for (i, item) in self.items.iter().enumerate() {
            let [field, key, value] = self.slots(i, ctx);
            n.children.push(
                LayoutNode::new(self.id, &item.label, WidgetRole::Container, field).with_children(
                    vec![
                        text_node(self.id, &item.label, key, p.muted, p.bg),
                        text_node(self.id, &item.value, value, p.text, p.bg),
                    ],
                ),
            );
        }
        n
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        c.push_clip(self.bounds);
        for (i, item) in self.items.iter().enumerate() {
            let [_, key, value] = self.slots(i, ctx);
            label(
                c,
                key,
                &item.label,
                t.type_scale.label,
                t.palette.muted,
                false,
            );
            label(c, value, &item.value, copy_size(ctx), t.palette.text, false);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

/// Sidebar and selected item detail. Compact layouts push a detail page on activation.
#[derive(Debug)]
pub struct SplitView {
    id: WidgetId,
    list: List,
    back: Button,
    detail: bool,
    bounds: Rect,
    pane: Rect,
}
impl SplitView {
    /// Creates a sidebar with title and description detail.
    pub fn new(items: Vec<ListRowItem>) -> Self {
        Self {
            id: WidgetId::next(),
            list: List::new(items).with_variant(ListVariant::Inset),
            back: Button::new("Back"),
            detail: false,
            bounds: Rect::ZERO,
            pane: Rect::ZERO,
        }
    }
    /// Sets the accessible name of the sidebar list (`"Projects"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.list = self.list.with_label(label);
        self
    }
    /// Shows other rows, see [`List::set_items`].
    pub fn set_items(&mut self, items: Vec<ListRowItem>) {
        self.list.set_items(items);
        self.detail &= self.list.selected_index().is_some();
    }
    /// Whether the compact detail page is open.
    pub fn showing_detail(&self) -> bool {
        self.detail
    }
    /// Current sidebar selection.
    pub fn selected_index(&self) -> Option<usize> {
        self.list.selected_index()
    }
    /// Back to the list.
    fn leave(&mut self, ctx: &UiContext<'_>) {
        self.detail = false;
        self.back.handle_event(&Event::FocusLost, ctx);
        self.layout(self.bounds, ctx);
    }
    fn slots(&self, t: &Theme) -> [Rect; 2] {
        let r = self.pane.inset(Insets::all(t.spacing.s4));
        let title = Rect::new(
            r.x,
            r.y,
            r.width,
            font::line_height(t.type_scale.heading).min(r.height),
        );
        let y = (title.bottom() + t.spacing.s1).min(r.bottom());
        [
            title,
            Rect::new(
                r.x,
                y,
                r.width,
                font::line_height(t.type_scale.copy).min(r.bottom() - y),
            ),
        ]
    }
}
impl Widget for SplitView {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let size = self.list.measure(c, ctx);
        let t = ctx.theme;
        full(
            c,
            size.height.max(
                t.control_heights.touch
                    + t.spacing.touch_gap
                    + t.spacing.s8
                    + font::line_height(t.type_scale.heading)
                    + t.spacing.s1
                    + font::line_height(t.type_scale.copy),
            ),
            t,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let p = &t.palette;
        let mut n = LayoutNode::new(self.id, "SplitView", WidgetRole::Container, r);
        self.detail &= ctx.compact;
        if self.detail {
            let title = self.list.current().map_or("Details", |item| &item.title);
            let goes = Semantics::new(AccessRole::Group).named(title);
            n = n.with_semantics(goes.with_actions(&[AccessActionKind::Back]));
            let size = self.back.measure(Constraints::loose(r.size()), ctx);
            let b = Rect::new(r.x, r.y, size.width, size.height);
            n.children.push(self.back.layout(b, ctx));
            let y = (b.bottom() + t.spacing.touch_gap).min(r.bottom());
            self.pane = Rect::new(r.x, y, r.width, r.bottom() - y);
        } else {
            // Reserve room for a short description and metadata on medium windows.
            let w = if ctx.compact {
                r.width
            } else {
                (r.width / 3.)
                    .max(t.control_heights.md * 7.)
                    .min(r.width * 0.5)
            };
            n.children
                .push(self.list.layout(Rect::new(r.x, r.y, w, r.height), ctx));
            if ctx.compact {
                return n;
            }
            let x = r.x + w + t.spacing.s4;
            self.pane = Rect::new(x, r.y, r.right() - x, r.height);
        }
        let mut pane = LayoutNode::new(self.id, "Detail", WidgetRole::Surface, self.pane);
        if let Some(item) = self.list.current() {
            let [title, desc] = self.slots(t);
            pane.children
                .push(text_node(self.id, &item.title, title, p.text, p.surface));
            if let Some(s) = &item.description {
                pane.children
                    .push(text_node(self.id, s, desc, p.muted, p.surface));
            }
        }
        n.children.push(pane);
        n
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.detail {
            self.back.paint(c, &child_ctx(ctx, self.id, self.back.id()));
        } else {
            self.list.paint(c, &child_ctx(ctx, self.id, self.list.id()));
            if ctx.compact {
                return;
            }
        }
        let t = ctx.theme;
        let p = &t.palette;
        c.fill_rounded_rect(self.pane, CornerRadii::all(t.radii.lg), p.surface);
        if let Some(item) = self.list.current() {
            let [title, desc] = self.slots(t);
            label(c, title, &item.title, t.type_scale.heading, p.text, false);
            if let Some(s) = &item.description {
                label(c, desc, s, t.type_scale.copy, p.muted, false);
            }
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let (AccessAction::Back(phase), true) = (action, target == self.id && self.detail) {
            if *phase == BackPhase::Done {
                self.leave(ctx);
            }
            return EventResponse::HANDLED_REPAINT;
        }
        if target == self.id {
            return crate::widget::keyboard_action(self, target, action, ctx);
        }
        if self.detail {
            let sub = child_ctx(ctx, self.id, self.back.id());
            let response = self.back.handle_accessibility_action(target, action, &sub);
            if self.back.was_clicked() {
                self.leave(ctx);
            }
            return response;
        }
        let sub = child_ctx(ctx, self.id, self.list.id());
        let response = self.list.handle_accessibility_action(target, action, &sub);
        if self.list.was_activated() && ctx.compact {
            self.detail = true;
            self.list.handle_event(&Event::FocusLost, ctx);
            self.layout(self.bounds, ctx);
        }
        response
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.detail {
            let response = self
                .back
                .handle_event(e, &child_ctx(ctx, self.id, self.back.id()));
            if self.back.was_clicked()
                || (ctx.is_focused(self.id)
                    && matches!(
                        e,
                        Event::KeyDown {
                            key: Key::Escape,
                            ..
                        }
                    ))
            {
                self.leave(ctx);
                return EventResponse::HANDLED_REPAINT;
            }
            return response;
        }
        let response = self
            .list
            .handle_event(e, &child_ctx(ctx, self.id, self.list.id()));
        if self.list.was_activated() && ctx.compact {
            self.detail = true;
            self.list.handle_event(&Event::FocusLost, ctx);
            self.layout(self.bounds, ctx);
        }
        response
    }
}
