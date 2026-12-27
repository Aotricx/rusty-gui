use super::*;
use crate::{
    IconName, LivePoliteness, text::TextLayout, untrusted::display_text, widgets::icon::symbol,
};

/// What a series chart shows while the application fetches or filters data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SeriesState {
    /// Use the supplied measurements. An empty input shows “No data”.
    #[default]
    Ready,
    /// Waiting for measurements, without an animation or timer.
    Loading,
    /// No matching rows, with an optional explanation.
    Empty(String),
    /// The request failed. Supply a user-facing explanation or recovery step.
    Failed(String),
}

impl SeriesChart {
    /// Sets the initial data state, keeping the supplied rows for a return to ready.
    #[must_use]
    pub fn with_state(mut self, state: SeriesState) -> Self {
        self.set_state(state);
        self
    }

    /// Replaces the chart body and clears pending input. Layout again before painting.
    /// Returning to ready keeps the current page and legend settings.
    pub fn set_state(&mut self, state: SeriesState) {
        if state == self.state {
            return;
        }
        self.state = state;
        self.control.reset();
        self.down = None;
        self.hover = None;
        self.pressed = None;
        self.chosen = false;
        self.visible.clear();
        self.pages = [Rect::ZERO; 2];
        self.details.clear();
        if let Some(cursor) = &self.cursor {
            cursor.reset();
        }
    }

    pub(super) fn ready(&self) -> bool {
        self.state == SeriesState::Ready && !self.rows.is_empty()
    }

    fn message(&self) -> (IconName, &'static str, &str) {
        match &self.state {
            SeriesState::Loading => (IconName::Clock, "Loading…", ""),
            SeriesState::Failed(reason) => (IconName::AlertCircle, "Couldn’t load data", reason),
            SeriesState::Empty(reason) => (IconName::Inbox, "No data", reason),
            SeriesState::Ready => (IconName::Inbox, "No data", ""),
        }
    }

    pub(super) fn state_node(&self, r: Rect, t: &Theme) -> LayoutNode {
        let (_, heading, reason) = self.message();
        let (role, live) = if matches!(self.state, SeriesState::Failed(_)) {
            (AccessRole::Alert, LivePoliteness::Assertive)
        } else {
            (AccessRole::Status, LivePoliteness::Polite)
        };
        let name = [&*self.title, heading, reason]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        LayoutNode::new(self.id(), "SeriesChart", WidgetRole::Container, r)
            .with_semantics(Semantics::new(role).named(name).live(live))
            .with_contrast(t.palette.muted, t.palette.bg, false)
    }

    fn lines(&self, width: f32, t: &Theme) -> TextLayout {
        TextLayout::wrapped(
            &display_text(self.message().2),
            t.type_scale.copy,
            FontWeight::Medium,
            (width - t.spacing.s6).max(t.spacing.s1),
        )
    }

    fn body_height(&self, lines: &TextLayout, t: &Theme) -> f32 {
        font::line_height(t.type_scale.copy_lg)
            + if self.message().2.is_empty() {
                0.
            } else {
                t.spacing.s1 + lines.size.height
            }
    }

    pub(super) fn state_height(&self, width: f32, t: &Theme) -> f32 {
        font::line_height(t.type_scale.heading)
            + t.spacing.s8 * 2.
            + t.control_heights.touch
            + t.spacing.s3
            + self.body_height(&self.lines(width, t), t)
    }

    pub(super) fn paint_state(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, title_height: f32) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.control.bounds;
        let (icon, heading, detail) = self.message();
        let lines = self.lines(r.width, t);
        let text_height = self.body_height(&lines, t);
        let side = t.control_heights.touch;
        let room = (r.height - title_height).max(0.);
        let show_icon = room >= side + s.s3 + text_height + s.s4;
        let height = text_height + if show_icon { side + s.s3 } else { 0. };
        let mut y = r.y + title_height + ((room - height) / 2.).max(0.);
        if show_icon {
            let badge = Rect::new(r.center().x - side / 2., y, side, side);
            c.fill_circle(badge.center(), side / 2., p.surface_sunken);
            symbol(
                c,
                badge.inset(Insets::all((side - s.s6) / 2.)),
                icon,
                p.muted,
                ctx,
            );
            y += side + s.s3;
        }
        let h = font::line_height(t.type_scale.copy_lg);
        line_label(
            c,
            Rect::new(r.x, y, r.width, h),
            heading,
            t.type_scale.copy_lg,
            FontWeight::SemiBold,
            p.text,
            true,
        );
        if !detail.is_empty() {
            y += h + s.s1;
            for (i, line) in lines.lines.iter().enumerate() {
                label(
                    c,
                    Rect::new(r.x, y + line.bounds.y, r.width, line.bounds.height),
                    lines.line_text(i),
                    t.type_scale.copy,
                    p.muted,
                    true,
                );
            }
        }
    }
}
