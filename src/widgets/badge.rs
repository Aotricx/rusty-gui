//! Status indicators, selectable filters and inline feedback.
use super::button::{animate_hover, fast_animation, sample};
use super::{
    Control,
    card::{child_ctx, focus, full, ink, text_node, width},
    copy_size, label, line_label, paragraph_line,
};
use crate::{
    AccessRole, Animated, Button, Canvas, Color, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, Insets, LayoutNode, LivePoliteness, Point, Rect, Semantics, Size, Theme, UiContext,
    Widget, WidgetId, WidgetRole, font, text::TextLayout, untrusted::display_text,
};

/// Semantic emphasis for status surfaces.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Ordinary information.
    #[default]
    Neutral,
    /// Active or live state.
    Accent,
    /// A successful outcome.
    Success,
    /// Something requires attention.
    Warning,
    /// Error or destructive state.
    Danger,
    /// Informational hint.
    Info,
}
impl Tone {
    /// Resolves the tone to its theme foreground colour (before any contrast fallback).
    pub fn color(self, t: &Theme) -> Color {
        let p = &t.palette;
        match self {
            Self::Neutral => p.muted,
            Self::Accent => p.accent_ink,
            Self::Success => p.success,
            Self::Warning => p.warning,
            Self::Danger => p.danger,
            Self::Info => p.info,
        }
    }
    fn colors(self, t: &Theme) -> (Color, Color) {
        let fg = self.color(t);
        let bg = match (self, t.mode) {
            (Self::Neutral, crate::ThemeMode::Light) => t.palette.surface_sunken,
            _ => t.palette.surface.mix(fg, 0.09),
        };
        (ink(fg, bg, t), bg)
    }
}
/// A noninteractive status pill.
#[derive(Debug)]
pub struct Badge {
    id: WidgetId,
    bounds: Rect,
    text: String,
    tone: Tone,
    dot: bool,
    live: LivePoliteness,
}
impl Badge {
    /// Creates a neutral label without a dot.
    pub fn new(s: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            text: s.into(),
            tone: Tone::Neutral,
            dot: false,
            live: LivePoliteness::Off,
        }
    }
    /// Announces text changes to assistive technology (`Polite` for sync or save state).
    ///
    /// Static labels stay silent; opt in for badges whose text reports changing status.
    #[must_use]
    pub fn with_live(mut self, politeness: LivePoliteness) -> Self {
        self.live = politeness;
        self
    }
    /// Sets semantic color.
    #[must_use]
    pub fn with_tone(mut self, v: Tone) -> Self {
        self.tone = v;
        self
    }
    /// Shows a leading status marker.
    #[must_use]
    pub fn with_dot(mut self, v: bool) -> Self {
        self.dot = v;
        self
    }
}
impl Widget for Badge {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let s = t.spacing;
        c.constrain(Size::new(
            width(&self.text, t.type_scale.label) + s.s2 * 2. + if self.dot { s.s3 } else { 0. },
            t.control_heights.xs,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let (fg, bg) = self.tone.colors(ctx.theme);
        let node = text_node(self.id, &self.text, r, fg, bg);
        if self.live == LivePoliteness::Off {
            node
        } else {
            node.with_semantics(
                Semantics::new(if self.live == LivePoliteness::Assertive {
                    AccessRole::Alert
                } else {
                    AccessRole::Status
                })
                .named(self.text.clone())
                .live(self.live),
            )
        }
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.bounds;
        let (fg, bg) = self.tone.colors(t);
        c.fill_rounded_rect(r, CornerRadii::all(t.radii.pill), bg);
        let mut slot = r.inset(Insets::symmetric(s.s2, 0.));
        if self.dot {
            let mark = self.tone.color(t);
            c.fill_circle(
                Point::new(slot.x + s.s1, slot.center().y),
                s.s1.min(slot.width * 0.5),
                if mark.contrast_ratio(bg) >= 3. {
                    mark
                } else {
                    fg
                },
            );
            slot.x += s.s3;
            slot.width = (slot.width - s.s3).max(0.);
        }
        label(c, slot, &self.text, t.type_scale.label, fg, true);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

/// Standalone marker for a labeled status.
#[derive(Debug)]
pub struct Dot {
    id: WidgetId,
    bounds: Rect,
    tone: Tone,
}
impl Dot {
    /// Creates a marker of the given tone.
    pub fn new(tone: Tone) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            tone,
        }
    }
    fn color(&self, t: &Theme) -> Color {
        let color = self.tone.color(t);
        if color.contrast_ratio(t.palette.bg) >= 3. {
            color
        } else {
            t.palette.text
        }
    }
}
impl Widget for Dot {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let d = ctx.theme.spacing.s2;
        c.constrain(Size::new(d, d))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        LayoutNode::new(self.id, "Dot", WidgetRole::Surface, r).with_contrast(
            self.color(ctx.theme),
            ctx.theme.palette.bg,
            true,
        )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let r = self.bounds;
        c.fill_circle(
            r.center(),
            r.width.min(r.height).min(ctx.theme.spacing.s2) * 0.5,
            self.color(ctx.theme),
        );
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

/// Toggleable filter with a persistent text color and optional count.
#[derive(Debug)]
pub struct Chip {
    control: Control,
    hover_anim: Animated<f32>,
    text: String,
    count: Option<usize>,
    selected: bool,
}
impl Chip {
    /// Creates an unchecked filter.
    pub fn new(s: impl Into<String>) -> Self {
        Self {
            control: Control::new(),
            hover_anim: fast_animation(0.),
            text: s.into(),
            count: None,
            selected: false,
        }
    }
    /// Includes a result count.
    #[must_use]
    pub fn with_count(mut self, v: usize) -> Self {
        self.count = Some(v);
        self
    }
    /// Sets the initial filter state.
    #[must_use]
    pub fn with_selected(mut self, v: bool) -> Self {
        self.selected = v;
        self
    }
    /// Updates the filter.
    pub fn set_selected(&mut self, v: bool) {
        self.selected = v;
    }
    /// Whether the filter is applied.
    pub fn is_selected(&self) -> bool {
        self.selected
    }
    control_accessors!();
    fn caption(&self) -> String {
        match self.count {
            Some(n) => format!("{}  {n}", self.text),
            None => self.text.clone(),
        }
    }
    fn colors(&self, t: &Theme) -> (Color, Color) {
        let p = &t.palette;
        if self.is_disabled() {
            return (p.muted, p.bg);
        }
        let hover = sample(&self.hover_anim, f32::from(self.is_hovered()), t);
        (
            p.text,
            if self.is_pressed() && self.is_hovered() {
                p.press
            } else if self.selected {
                p.selected.mix(p.hover, hover * 0.25)
            } else {
                p.surface.mix(p.hover, hover)
            },
        )
    }
}
impl Widget for Chip {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let h = ctx.control_height();
        c.constrain(Size::new(
            (width(&self.caption(), copy_size(ctx)) + 2. * ctx.theme.spacing.s3).max(h),
            h,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let (fg, bg) = self.colors(ctx.theme);
        LayoutNode::new(self.id(), self.caption(), WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(self.caption())
                    .pressed(self.selected)
                    .disabled(self.is_disabled()),
            )
            .with_interactive(!self.is_disabled())
            .with_contrast(fg, bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let (fg, bg) = self.colors(t);
        let r = self.control.visual(ctx);
        let radius = CornerRadii::all(t.radii.pill);
        if ctx.is_focus_visible(self.id()) && !self.is_disabled() {
            focus(c, r, radius, t);
        }
        c.fill_rounded_rect(r, radius, bg);
        let stroke = if self.selected {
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
            stroke,
        );
        label(
            c,
            r.inset(Insets::symmetric(t.spacing.s2, 0.)),
            &self.caption(),
            copy_size(ctx),
            fg,
            true,
        );
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (response, click) = self.control.interact(e, ctx);
        self.selected ^= click;
        response.merge(animate_hover(&self.control, &mut self.hover_anim, e, ctx))
    }
}

#[derive(Debug)]
struct Message {
    title: String,
    body: String,
    /// A banner between other rows speaks at their size. An empty screen has the room for more.
    banner: bool,
    title_lines: Option<TextLayout>,
    lines: Option<TextLayout>,
    title_rect: Rect,
    body_rect: Rect,
}
impl Message {
    fn banner(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            banner: true,
            ..Self::new(title, body)
        }
    }
    fn title_weight(&self) -> FontWeight {
        if self.banner {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        }
    }
    fn title_size(&self, t: &Theme) -> f32 {
        if self.banner {
            t.type_scale.copy
        } else {
            t.type_scale.copy_lg
        }
    }
    fn body_weight(&self) -> FontWeight {
        if self.banner {
            FontWeight::Regular
        } else {
            FontWeight::Medium
        }
    }
    fn gap(&self, t: &Theme) -> f32 {
        if self.banner {
            t.spacing.s0_5
        } else {
            t.spacing.s1_5
        }
    }
    fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            banner: false,
            title_lines: None,
            lines: None,
            title_rect: Rect::ZERO,
            body_rect: Rect::ZERO,
        }
    }
    fn wrap(&self, w: f32, t: &Theme) -> TextLayout {
        TextLayout::wrapped(
            &display_text(&self.body),
            t.type_scale.copy,
            self.body_weight(),
            w.max(t.spacing.s1),
        )
    }
    /// A title wider than its place goes on in the next line.
    fn wrap_title(&self, w: f32, t: &Theme) -> TextLayout {
        TextLayout::wrapped(
            &display_text(&self.title),
            self.title_size(t),
            self.title_weight(),
            w.max(t.spacing.s1),
        )
    }
    fn title_height(&self, title: &TextLayout, t: &Theme) -> f32 {
        font::line_height(self.title_size(t)) * title.lines.len().max(1) as f32
    }
    fn height(&self, w: f32, t: &Theme) -> f32 {
        let title = self.title_height(&self.wrap_title(w, t), t);
        title + self.gap(t) + self.wrap(w, t).size.height
    }
    fn layout(&mut self, n: &mut LayoutNode, r: Rect, bg: Color, t: &Theme) {
        let title = self.wrap_title(r.width, t);
        let high = self.title_height(&title, t).min(r.height);
        self.title_rect = Rect::new(r.x, r.y, r.width, high);
        self.title_lines = Some(title);
        let y = (self.title_rect.bottom() + self.gap(t)).min(r.bottom());
        self.body_rect = Rect::new(r.x, y, r.width, r.bottom() - y);
        self.lines = Some(self.wrap(r.width, t));
        n.children.push(text_node(
            n.id,
            &self.title,
            self.title_rect,
            t.palette.text,
            bg,
        ));
        n.children.push(text_node(
            n.id,
            &self.body,
            self.body_rect,
            ink(t.palette.muted, bg, t),
            bg,
        ));
    }
    fn paint(&self, c: &mut Canvas<'_>, t: &Theme, bg: Color, center: bool) {
        if let Some(title) = &self.title_lines {
            let (r, size) = (self.title_rect, self.title_size(t));
            let step = r.height / title.lines.len().max(1) as f32;
            for i in 0..title.lines.len() {
                let row = Rect::new(r.x, r.y + i as f32 * step, r.width, step);
                let line = title.line_text(i).trim_end();
                line_label(
                    c,
                    row,
                    line,
                    size,
                    self.title_weight(),
                    t.palette.text,
                    center,
                );
            }
        }
        if let Some(lines) = &self.lines {
            let r = self.body_rect;
            c.push_clip(r);
            for (i, line) in lines.lines.iter().enumerate() {
                let row = Rect::new(r.x, r.y + line.bounds.y, r.width, line.bounds.height);
                let (text, size) = (lines.line_text(i), lines.font_size);
                let ink = ink(t.palette.muted, bg, t);
                if center {
                    label(c, row, text, size, ink, true);
                } else {
                    let side = lines.line_direction(i);
                    paragraph_line(c, row, text, size, self.body_weight(), ink, side);
                }
            }
            c.pop_clip();
        }
    }
}

/// Inline banner with a leading status stripe.
#[derive(Debug)]
pub struct Notice {
    id: WidgetId,
    bounds: Rect,
    message: Message,
    tone: Tone,
}
impl Notice {
    /// Creates a neutral message.
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            message: Message::banner(title, message),
            tone: Tone::Neutral,
        }
    }
    /// Chooses the status stripe and tint.
    #[must_use]
    pub fn with_tone(mut self, v: Tone) -> Self {
        self.tone = v;
        self
    }
}
impl Widget for Notice {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let s = t.spacing;
        full(
            c,
            self.message.height(full(c, 0., t).width - s.s6 - s.s4, t) + s.s3 * 2.,
            t,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let (fg, bg) = self.tone.colors(t);
        let mut n =
            LayoutNode::new(self.id, "Notice", WidgetRole::Surface, r).with_contrast(fg, bg, true);
        // Danger interrupts; other toned notices are advisory; neutral ones are plain groups.
        let (role, live) = match self.tone {
            Tone::Danger => (AccessRole::Alert, LivePoliteness::Assertive),
            Tone::Neutral => (AccessRole::Group, LivePoliteness::Off),
            _ => (AccessRole::Status, LivePoliteness::Polite),
        };
        n = n.with_semantics(
            Semantics::new(role)
                .named(self.message.title.clone())
                .described(self.message.body.clone())
                .live(live),
        );
        self.message.layout(
            &mut n,
            r.inset(Insets {
                top: s.s3,
                right: s.s4,
                bottom: s.s3,
                left: s.s6,
            }),
            bg,
            t,
        );
        n
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.bounds;
        let (fg, bg) = self.tone.colors(t);
        c.fill_rounded_rect(r, CornerRadii::all(t.radii.lg), bg);
        let color = self.tone.color(t);
        let bar_y = s.s3;
        c.fill_rounded_rect(
            Rect::new(
                r.x + s.s2,
                r.y + bar_y,
                s.s1,
                (r.height - 2. * bar_y).max(0.),
            ),
            CornerRadii::all(t.radii.pill),
            if color.contrast_ratio(bg) >= 3. {
                color
            } else {
                fg
            },
        );
        self.message.paint(c, t, bg, false);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

/// Centered placeholder with a vector illustration and optional interactive action.
#[derive(Debug)]
pub struct EmptyState {
    id: WidgetId,
    bounds: Rect,
    message: Message,
    action: Option<Button>,
}
impl EmptyState {
    /// Creates an empty state.
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            message: Message::new(title, message),
            action: None,
        }
    }
    /// Adds a centered action.
    #[must_use]
    pub fn with_action(mut self, s: impl Into<String>) -> Self {
        self.action = Some(Button::new(s));
        self
    }
    /// Consumes a pending action.
    pub fn was_clicked(&mut self) -> bool {
        self.action.as_mut().is_some_and(Button::was_clicked)
    }
    fn height(&self, w: f32, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let s = t.spacing;
        s.s8 + s.s6
            + self.message.height(w, t)
            + if self.action.is_some() {
                s.s3 + ctx.control_height()
            } else {
                0.
            }
    }
}
impl Widget for EmptyState {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        full(c, self.height(full(c, 0., ctx.theme).width, ctx), ctx.theme)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let s = t.spacing;
        let h = self.height(r.width, ctx).min(r.height);
        let r = Rect::new(r.x, r.center().y - h * 0.5, r.width, h);
        self.bounds = r;
        let mut n = LayoutNode::new(self.id, "EmptyState", WidgetRole::Container, r);
        let mut bottom = r.bottom();
        if let Some(a) = &mut self.action {
            let size = a.measure(Constraints::loose(r.size()), ctx);
            let button = Rect::new(
                r.center().x - size.width * 0.5,
                bottom - size.height,
                size.width,
                size.height,
            );
            n.children.push(a.layout(button, ctx));
            bottom = button.y - s.s3;
        }
        let y = (r.y + s.s8 + s.s6).min(r.bottom());
        self.message.layout(
            &mut n,
            Rect::new(r.x, y, r.width, bottom - y),
            t.palette.bg,
            t,
        );
        n
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let r = self.bounds;
        c.push_clip(r);
        for inset in [s.s2, 0.] {
            let card = Rect::new(
                r.center().x - s.s6 - s.s1 + inset,
                r.y + s.s2 - inset,
                s.s6 * 2.,
                s.s8,
            );
            let radii = CornerRadii::all(t.radii.sm);
            c.fill_rounded_rect(card, radii, p.surface);
            c.stroke_rounded_rect(card, radii, t.border_width(), p.border);
            for (i, w) in [(s.s2, s.s6), (s.s4, s.s4)] {
                c.fill_rounded_rect(
                    Rect::new(card.x + s.s2, card.y + i, w, s.s1),
                    CornerRadii::all(t.radii.pill),
                    p.border,
                );
            }
        }
        self.message.paint(c, t, p.bg, true);
        c.pop_clip();
        if let Some(a) = &self.action {
            a.paint(c, &child_ctx(ctx, self.id, a.id()));
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.action.as_mut().map_or(EventResponse::IGNORED, |a| {
            a.handle_event(e, &child_ctx(ctx, self.id, a.id()))
        })
    }
}
