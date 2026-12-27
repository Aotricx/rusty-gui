//! Tool calls on a single elapsed-time axis.
use super::super::common::{Doc, Model, Shell, model_widget};
use super::{count, named, report::Report};
use crate::{
    AccessRole, EventResponse, IconName, Point, Rect, Semantics, ToolState, UiContext,
    theme_presets::data_color,
};

fn duration(ms: u64) -> String {
    super::duration(ms)
        .replace(" ms", "\u{a0}ms")
        .replace(" min", "\u{a0}min")
        .replace(" s", "\u{a0}s")
}

/// A timed invocation with an optional enclosing call.
#[derive(Clone, Debug)]
pub struct ToolSpan {
    wait: String,
    name: String,
    start: u64,
    elapsed: u64,
    state: ToolState,
    parent: Option<usize>,
}
impl ToolSpan {
    /// Start offset and observed duration in milliseconds.
    #[must_use]
    pub fn new(name: impl AsRef<str>, start: u64, elapsed: u64, state: ToolState) -> Self {
        Self {
            wait: String::new(),
            name: named(name.as_ref(), "Tool"),
            start,
            elapsed,
            state,
            parent: None,
        }
    }
    /// Nest under an earlier row by index. Invalid references become root calls.
    #[must_use]
    pub fn under(mut self, parent: usize) -> Self {
        self.parent = Some(parent);
        self
    }
}

/// An expandable timeline of overlapping calls. The host supplies elapsed time.
#[derive(Debug)]
pub struct ToolWaterfall {
    shell: Shell,
    spans: Vec<ToolSpan>,
    open: Option<usize>,
}
impl ToolWaterfall {
    /// Rows in display order, with parents before children.
    #[must_use]
    pub fn new(spans: Vec<ToolSpan>) -> Self {
        Self {
            shell: Shell::new(),
            spans,
            open: None,
        }
    }
    /// Append a call and return its index.
    pub fn push(&mut self, span: ToolSpan) -> usize {
        let i = self.spans.len();
        self.spans.push(span);
        i
    }
    /// Show what blocks a pending or running call. An update clears the wait.
    pub fn set_wait(&mut self, index: usize, reason: impl AsRef<str>) {
        if let Some(span) = self.spans.get_mut(index) {
            if matches!(span.state, ToolState::Running | ToolState::Pending) {
                span.wait = super::one_line(reason.as_ref());
            }
        }
    }
    /// Update an existing call while preserving the open detail.
    pub fn update(&mut self, index: usize, elapsed: u64, state: ToolState) {
        if let Some(span) = self.spans.get_mut(index) {
            span.wait.clear();
            span.elapsed = elapsed;
            span.state = state;
        }
    }
    /// End of the latest span, including any initial delay.
    #[must_use]
    pub fn elapsed_ms(&self) -> u64 {
        self.spans
            .iter()
            .map(|s| s.start.saturating_add(s.elapsed))
            .max()
            .unwrap_or_default()
    }
    /// Row whose timing details are visible.
    #[must_use]
    pub fn open(&self) -> Option<usize> {
        self.open
    }
}
impl Model for ToolWaterfall {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "ToolWaterfall"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named("Tool calls")
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        let i = (key / 2) as usize;
        self.open = (self.open != Some(i)).then_some(i);
        EventResponse::HANDLED_REPAINT
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let end = self.elapsed_ms();
        let mut summary = format!(
            "{} · {} elapsed",
            count(self.spans.len(), "call", "calls"),
            duration(end)
        );
        if let Some(blocked) = self.spans.iter().find(|s| !s.wait.is_empty()) {
            summary.push_str(&format!("\n{} · {}", blocked.name, blocked.wait));
        }
        let mut r = Report::new(o, w, ctx, "Tool calls", &summary);
        let mut depths = Vec::with_capacity(self.spans.len());
        for (i, span) in self.spans.iter().enumerate() {
            depths.push(
                span.parent
                    .filter(|&n| n < i)
                    .map_or(0usize, |n| depths[n] + 1),
            );
        }
        let mut branches = Vec::with_capacity(self.spans.len());
        let left = r.x;
        let full = r.w;
        let wide = full >= s.s8 * 15.;
        // Keep the narrow timeline clear of the branches, with a common origin for all bars.
        let gutter = (depths.iter().max().copied().unwrap_or(0) as f32 * s.s4).min(full * 0.2);
        for (i, span) in self.spans.iter().enumerate() {
            let parent = span.parent.filter(|&n| n < i);
            let depth = depths[i];
            let indent = (depth as f32 * s.s4).min(full * 0.2);
            r.x = left + indent;
            r.w = full * (if wide { 0.5 } else { 1. }) - indent;
            let relation = parent.map_or_else(
                || "Top level".to_owned(),
                |n| format!("Inside {}", self.spans[n].name),
            );
            let state = if span.wait.is_empty() {
                span.state.label()
            } else {
                "Waiting"
            };
            let meta = format!("{} · {}", state, duration(span.elapsed));
            let mut detail = format!(
                "{relation} · Start +{}\u{a0}ms · Duration {}\u{a0}ms",
                span.start, span.elapsed
            );
            if !span.wait.is_empty() {
                detail.push('\n');
                detail.push_str(&span.wait);
            }
            let row = r.row(i, self.open == Some(i), &span.name, &meta, &detail);
            branches.push(row.bottom());
            if let Some(n) = parent {
                let x = row.x - s.s2;
                r.doc.line(
                    Point::new(x, branches[n]),
                    Point::new(x, row.center().y),
                    p.muted,
                );
                branches[n] = row.center().y;
                r.doc.line(
                    Point::new(x, row.center().y),
                    Point::new(row.x, row.center().y),
                    p.muted,
                );
            }
            r.x = left;
            r.w = full;
            let track = if wide {
                Rect::new(row.right(), row.center().y - s.s1_5, full * 0.5, s.s3)
            } else {
                let bar = r.space(s.s2);
                Rect::new(bar.x + gutter, bar.y, bar.width - gutter, bar.height)
            };
            r.doc.rect(track, t.radii.xs, Some(p.surface_sunken), None);
            let scale = track.width / end.max(1) as f32;
            let width = (span.elapsed as f32 * scale).max(s.s0_5).min(track.width);
            let x = (track.x + span.start as f32 * scale).min(track.right() - width);
            let color = match span.state {
                ToolState::Error => p.danger,
                ToolState::Running => p.accent_ink,
                ToolState::Completed => data_color(t, 0),
                _ => p.muted,
            };
            if span.state == ToolState::Running {
                // The dot marks the last observation. No frame clock is needed.
                let dot = track.height.min(width);
                let body = width - dot - s.s1;
                if body > 0. {
                    r.doc.rect(
                        Rect::new(x, track.y, body, track.height),
                        t.radii.xs,
                        Some(color),
                        None,
                    );
                }
                r.doc.rect(
                    Rect::new(x + width - dot, track.center().y - dot * 0.5, dot, dot),
                    dot * 0.5,
                    Some(color),
                    None,
                );
            } else {
                r.doc.rect(
                    Rect::new(x, track.y, width, track.height),
                    t.radii.xs,
                    Some(color),
                    None,
                );
            }
            if span.state == ToolState::Error {
                let side = r.m.icon;
                let center = (x + width + side * 0.5 + s.s1).min(track.right() - side * 0.5);
                let icon = Rect::new(
                    center - side * 0.5,
                    track.center().y - side * 0.5,
                    side,
                    side,
                );
                r.doc.rect(icon, side * 0.5, Some(p.surface), None);
                r.doc.icon(icon, IconName::CrossCircle, p.danger);
            }
        }
        r.finish()
    }
}
model_widget!(ToolWaterfall);
