//! Segmented reasoning-effort selector with a description of the chosen level.

use super::chat_kit::{child_ctx, text_in};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, Event, EventResponse, FontWeight, LayoutNode,
    OverlapPolicy, Rect, SegmentOption, SegmentedControl, Semantics, Size, UiContext, Widget,
    WidgetId, WidgetRole, font,
};

/// One selectable effort level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortLevel {
    /// Stable value reported by [`ReasoningEffort::selected`].
    pub value: String,
    /// Short label shown in the segment.
    pub label: String,
    /// One-line description shown under the control while selected.
    pub description: String,
}

impl EffortLevel {
    /// Creates a level.
    #[must_use]
    pub fn new(value: &str, label: &str, description: &str) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            description: description.into(),
        }
    }
}

/// Two to six effort levels on a segmented track, each with a description.
#[derive(Debug)]
pub struct ReasoningEffort {
    id: WidgetId,
    levels: Vec<EffortLevel>,
    control: SegmentedControl,
    bounds: Rect,
    seg: Rect,
    desc: Rect,
}

impl ReasoningEffort {
    /// Builds a selector from `levels` (clamped to 2–6; extra levels are ignored).
    #[must_use]
    pub fn new(levels: Vec<EffortLevel>) -> Self {
        let mut levels = levels;
        levels.truncate(6);
        while levels.len() < 2 {
            levels.push(EffortLevel::new("default", "Default", ""));
        }
        let control = SegmentedControl::new(
            levels
                .iter()
                .map(|l| SegmentOption::new(l.value.clone(), l.label.clone()))
                .collect(),
        );
        Self {
            id: WidgetId::next(),
            levels,
            control,
            bounds: Rect::ZERO,
            seg: Rect::ZERO,
            desc: Rect::ZERO,
        }
    }
    /// Low / Medium / High with descriptions.
    #[must_use]
    pub fn standard() -> Self {
        Self::new(vec![
            EffortLevel::new("low", "Low", "Fastest answers with minimal thinking"),
            EffortLevel::new("medium", "Medium", "Balanced speed and depth"),
            EffortLevel::new("high", "High", "Slowest, most thorough reasoning"),
        ])
        .with_selected("medium")
    }
    /// Selects `value` when it exists.
    #[must_use]
    pub fn with_selected(mut self, value: &str) -> Self {
        let levels = self.levels.clone();
        self.control = SegmentedControl::new(
            levels
                .iter()
                .map(|l| SegmentOption::new(l.value.clone(), l.label.clone()))
                .collect(),
        )
        .with_selected(value);
        self
    }
    /// The selected level's value.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.control.selected()
    }
    /// Consumes the change flag.
    pub fn take_changed(&mut self) -> bool {
        self.control.take_changed()
    }
    fn description(&self) -> &str {
        self.control
            .selected()
            .and_then(|v| self.levels.iter().find(|l| l.value == v))
            .map_or("", |l| l.description.as_str())
    }
}

impl Widget for ReasoningEffort {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let seg = self
            .control
            .measure(Constraints::loose(Size::new(f32::MAX, f32::MAX)), ctx);
        let line = font::line_height(ctx.theme.type_scale.label);
        c.constrain(Size::new(
            seg.width.max(ctx.theme.spacing.s8 * 8.),
            seg.height + ctx.theme.spacing.s2 + line,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let seg = self
            .control
            .measure(Constraints::loose(Size::new(r.width, f32::MAX)), ctx);
        self.seg = Rect::new(r.x, r.y, r.width.min(seg.width.max(r.width)), seg.height);
        let line = font::line_height(t.type_scale.label);
        self.desc = Rect::new(r.x, self.seg.bottom() + t.spacing.s2, r.width, line);
        let fc = child_ctx(ctx, self.id, Some(self.control.id()));
        let seg_node = self.control.layout(self.seg, &fc);
        let p = &t.palette;
        let desc = self.description().to_string();
        LayoutNode::new(self.id, "ReasoningEffort", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named("Reasoning effort")
                    .described(desc.clone()),
            )
            .with_overlap_policy(OverlapPolicy::Forbid)
            .with_children(vec![
                seg_node,
                LayoutNode::new(WidgetId::next(), desc.clone(), WidgetRole::Text, self.desc)
                    .with_semantics(Semantics::new(AccessRole::StaticText).named(desc))
                    .with_contrast(p.muted, p.bg, false),
            ])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let fc = child_ctx(ctx, self.id, Some(self.control.id()));
        self.control.paint(c, &fc);
        text_in(
            c,
            self.desc,
            self.description(),
            ctx.theme.type_scale.label,
            FontWeight::Regular,
            ctx.theme.palette.muted,
            false,
        );
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let fc = child_ctx(ctx, self.id, Some(self.control.id()));
        let mut r = self.control.handle_event(e, &fc);
        if r.request_focus {
            r.request_focus = true;
        }
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let fc = child_ctx(ctx, self.id, Some(self.control.id()));
        self.control
            .handle_accessibility_action(target, action, &fc)
    }
}
