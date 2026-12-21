//! A nested agent run: an [`AgentCard`] header with a transcript summary and nested tool calls.
use super::{
    common::{para_height, paragraph},
    tool_call::ToolCall,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, Key, LayoutNode, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId,
    WidgetRole,
    widgets::{ActivityState, AgentCard},
};

/// An expandable sub-agent run with a summary and the tool calls it made.
///
/// The header is an [`AgentCard`] (status pill, elapsed clock, progress ring); activating it
/// reveals the transcript summary and nested [`ToolCall`] cards.
pub struct Subagent {
    id: WidgetId,
    name: String,
    role: String,
    summary: String,
    card: AgentCard,
    calls: Vec<ToolCall>,
    open: bool,
    focus: Option<usize>,
    capture: Option<usize>,
    bounds: Rect,
    summary_rect: Rect,
    rects: Vec<Rect>,
    summary_id: WidgetId,
}

impl Subagent {
    /// Creates a collapsed run.
    #[must_use]
    pub fn new(name: impl Into<String>, role: impl Into<String>, state: ActivityState) -> Self {
        let name = name.into();
        let role = role.into();
        Self {
            id: WidgetId::next(),
            card: AgentCard::new(name.clone(), state).with_activity(role.clone()),
            name,
            role,
            summary: String::new(),
            calls: Vec::new(),
            open: false,
            focus: None,
            capture: None,
            bounds: Rect::ZERO,
            summary_rect: Rect::ZERO,
            rects: Vec::new(),
            summary_id: WidgetId::next(),
        }
    }
    /// Sets the transcript summary shown when expanded.
    #[must_use]
    pub fn with_summary(mut self, text: impl Into<String>) -> Self {
        self.summary = text.into();
        self
    }
    /// Sets the elapsed clock.
    #[must_use]
    pub fn with_elapsed(mut self, text: impl Into<String>) -> Self {
        self.card.set_elapsed(text);
        self
    }
    /// Sets a completion percentage.
    #[must_use]
    pub fn with_progress(mut self, percent: u8) -> Self {
        self.card.set_progress(Some(percent));
        self
    }
    /// Replaces the activity line (defaults to the role).
    #[must_use]
    pub fn with_activity(mut self, text: impl Into<String>) -> Self {
        self.card.set_activity(text);
        self
    }
    /// Adds the nested tool calls.
    #[must_use]
    pub fn with_tool_calls(mut self, calls: Vec<ToolCall>) -> Self {
        self.calls = calls;
        self
    }
    /// Sets whether the transcript is visible.
    #[must_use]
    pub fn with_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// Appends a tool call.
    pub fn push_tool_call(&mut self, call: ToolCall) {
        self.calls.push(call);
    }
    /// Nested tool calls.
    #[must_use]
    pub fn tool_calls(&self) -> &[ToolCall] {
        &self.calls
    }
    /// Mutable access to the nested tool calls.
    pub fn tool_calls_mut(&mut self) -> &mut [ToolCall] {
        &mut self.calls
    }
    /// Updates the lifecycle state.
    pub fn set_state(&mut self, state: ActivityState) {
        self.card.set_state(state);
    }
    /// Updates the elapsed clock.
    pub fn set_elapsed(&mut self, text: impl Into<String>) {
        self.card.set_elapsed(text);
    }
    /// Opens or closes the transcript.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        self.drop_hidden_focus();
    }
    /// A closed transcript must not keep keys going to a tool call nobody can see.
    fn drop_hidden_focus(&mut self) {
        if !self.open && self.focus.is_some_and(|i| i > 0) {
            self.focus = None;
            self.capture = None;
        }
    }
    /// Whether the transcript is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Identifier of the header card, the node assistive technology expands.
    #[must_use]
    pub fn header_id(&self) -> WidgetId {
        self.card.id()
    }
    /// Header rectangle after layout.
    #[must_use]
    pub fn header_bounds(&self) -> Rect {
        self.rects.first().copied().unwrap_or(Rect::ZERO)
    }
    fn child_id(&self, i: usize) -> WidgetId {
        if i == 0 {
            self.card.id()
        } else {
            self.calls[i - 1].id()
        }
    }
    fn indent(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s4
    }
    fn gap(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s2
        }
    }
    fn summary_height(&self, w: f32, ctx: &UiContext<'_>) -> f32 {
        para_height(
            &self.summary,
            ctx.theme.type_scale.copy,
            w - Self::indent(ctx) - ctx.theme.spacing.s2,
        )
    }
    fn child_ctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: if ctx.is_focused(self.id) {
                Some(self.child_id(self.focus.unwrap_or(0).min(self.calls.len())))
            } else {
                None
            },
            ..*ctx
        }
    }
    fn hit(&self, pos: Point) -> Option<usize> {
        self.rects.iter().rposition(|r| r.contains_half_open(pos))
    }
    fn forward(&mut self, i: usize, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let cc = self.child_ctx(ctx);
        if i == 0 {
            let r = self.card.handle_event(e, &cc);
            if self.card.take_open_requested() {
                self.set_open(!self.open);
                return r.merge(EventResponse::HANDLED_REPAINT);
            }
            r
        } else {
            self.calls[i - 1].handle_event(e, &cc)
        }
    }
}

impl Widget for Subagent {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.wants_tick() || (self.open && self.calls.iter().any(Widget::wants_tick))
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let w = if c.max_width.is_finite() {
            c.max_width
        } else {
            ctx.theme.spacing.s8 * 12.
        };
        let loose = Constraints::loose(Size::new(w, c.max_height));
        let mut h = self.card.measure(loose, ctx).height;
        if self.open {
            let iw = w - Self::indent(ctx);
            let cl = Constraints::loose(Size::new(iw, c.max_height));
            if !self.summary.is_empty() {
                h += Self::gap(ctx) + self.summary_height(w, ctx);
            }
            for call in &self.calls {
                h += Self::gap(ctx) + call.measure(cl, ctx).height;
            }
        }
        c.constrain(Size::new(w, h))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.rects.clear();
        let loose = Constraints::loose(r.size());
        let card_h = self.card.measure(loose, ctx).height.min(r.height);
        let card_r = Rect::new(r.x, r.y, r.width, card_h);
        let cc = self.child_ctx(ctx);
        let mut head = self.card.layout(card_r, &cc);
        head.semantics = Some(
            Semantics::new(AccessRole::Button)
                .named(format!("{}, {}", self.name, self.card.state().label()))
                .described(self.role.clone())
                .expanded(self.open)
                .with_actions(&[
                    AccessActionKind::Press,
                    AccessActionKind::Focus,
                    AccessActionKind::Expand,
                    AccessActionKind::Collapse,
                ]),
        );
        let mut children = vec![head];
        self.rects.push(card_r);
        let mut y = card_r.bottom();
        self.summary_rect = Rect::ZERO;
        if self.open {
            let ind = Self::indent(ctx);
            let x = r.x + ind;
            let w = (r.width - ind).max(1.);
            if !self.summary.is_empty() {
                y += Self::gap(ctx);
                let h = self.summary_height(r.width, ctx);
                self.summary_rect = Rect::new(
                    x + ctx.theme.spacing.s2,
                    y,
                    (w - ctx.theme.spacing.s2).max(1.),
                    h,
                );
                children.push(
                    LayoutNode::new(
                        self.summary_id,
                        "Transcript summary",
                        WidgetRole::Text,
                        self.summary_rect,
                    )
                    .with_semantics(
                        Semantics::new(AccessRole::StaticText).named(self.summary.clone()),
                    ),
                );
                y += h;
            }
            let cl = Constraints::loose(Size::new(w, r.height));
            for i in 0..self.calls.len() {
                y += Self::gap(ctx);
                let h = self.calls[i].measure(cl, ctx).height;
                let cr = Rect::new(x, y, w, h);
                let cc = self.child_ctx(ctx);
                children.push(self.calls[i].layout(cr, &cc));
                self.rects.push(cr);
                y += h;
            }
        }
        LayoutNode::new(self.id, "Subagent", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Group).named(format!("Subagent: {}", self.name)),
            )
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let cc = self.child_ctx(ctx);
        self.card.paint(c, &cc);
        if !self.open {
            return;
        }
        let bottom = self.rects.last().map_or(self.bounds.y, |r| r.bottom());
        let top = self.rects[0].bottom();
        let x = self.bounds.x + t.spacing.s2;
        c.fill_rounded_rect(
            Rect::new(
                x - t.focus_width * 0.25,
                top,
                t.focus_width * 0.5,
                (bottom - top).max(0.),
            ),
            CornerRadii::all(t.radii.pill),
            t.palette.border_strong,
        );
        if !self.summary.is_empty() {
            paragraph(
                c,
                self.summary_rect,
                &self.summary,
                t.type_scale.copy,
                t.palette.muted,
            );
        }
        for call in &self.calls {
            call.paint(c, &cc);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match e {
            Event::Tick { .. } | Event::FocusLost | Event::FocusGained | Event::Resize(_) => {
                let mut r = EventResponse::IGNORED;
                for i in 0..=self.calls.len() {
                    r = r.merge(self.forward(i, e, ctx));
                }
                if matches!(e, Event::FocusLost) {
                    self.capture = None;
                }
                r
            }
            Event::PointerMove(_) => {
                let mut r = EventResponse::IGNORED;
                for i in 0..=self.calls.len() {
                    r = r.merge(self.forward(i, e, ctx));
                }
                r
            }
            Event::PointerDown { pos, .. } => {
                let Some(i) = self.hit(*pos) else {
                    let mut r = EventResponse::IGNORED;
                    r.release_focus = ctx.is_focused(self.id);
                    return r;
                };
                self.capture = Some(i);
                let mut r = self.forward(i, e, ctx);
                if r.request_focus {
                    self.focus = Some(i);
                }
                r.handled |= r.request_focus;
                r
            }
            Event::PointerUp { pos, .. } => {
                let i = self.capture.take().or_else(|| self.hit(*pos));
                match i {
                    Some(i) => {
                        let mut r = self.forward(i, e, ctx);
                        r.handled |= r.needs_repaint;
                        r
                    }
                    None => EventResponse::IGNORED,
                }
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                let cur = self.focus.unwrap_or(0).min(self.calls.len());
                let r = self.forward(cur, e, ctx);
                if r.handled || (r.needs_repaint && *key != Key::Tab) {
                    return r;
                }
                if *key == Key::Tab {
                    let last = if self.open { self.calls.len() } else { 0 };
                    let next = if modifiers.shift {
                        cur.checked_sub(1)
                    } else {
                        (cur < last).then_some(cur + 1)
                    };
                    return match next {
                        Some(n) => {
                            self.focus = Some(n);
                            EventResponse {
                                handled: true,
                                request_focus: true,
                                ..EventResponse::HANDLED_REPAINT
                            }
                        }
                        None => {
                            self.focus = None;
                            EventResponse {
                                needs_repaint: true,
                                ..EventResponse::IGNORED
                            }
                        }
                    };
                }
                r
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
        if target == self.card.id() {
            self.focus = Some(0);
            let focus = EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
            return match action {
                AccessAction::Focus => focus,
                AccessAction::Press => {
                    self.set_open(!self.open);
                    focus
                }
                AccessAction::Expand if !self.open => {
                    self.open = true;
                    focus
                }
                AccessAction::Collapse if self.open => {
                    self.set_open(false);
                    focus
                }
                _ => EventResponse::IGNORED,
            };
        }
        for i in 0..self.calls.len() {
            let cc = self.child_ctx(ctx);
            let r = self.calls[i].handle_accessibility_action(target, action, &cc);
            if r.handled || r.needs_repaint || r.request_focus {
                if r.request_focus {
                    self.focus = Some(i + 1);
                }
                return r;
            }
        }
        EventResponse::IGNORED
    }
}
