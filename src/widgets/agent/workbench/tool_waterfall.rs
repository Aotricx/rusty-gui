//! Tool calls on a single elapsed-time axis.
use super::super::common::{Chrome, Doc, Model, Shell, Stop, model_widget};
use super::{count, named, report::Report};
use crate::{
    AccessRole, ButtonVariant, EventResponse, IconName, Point, Rect, Semantics, ToolState,
    UiContext, theme_presets::data_color,
};

// A page fits alongside the controls on a phone. All indices remain absolute.
const PAGE: usize = 6;
const EARLIER: u64 = u64::MAX;
const LATER: u64 = EARLIER - 1;
const FILTER: u64 = EARLIER - 2;

fn duration(ms: u64) -> String {
    super::duration(ms)
        .replace(" ms", "\u{a0}ms")
        .replace(" min", "\u{a0}min")
        .replace(" s", "\u{a0}s")
}

/// A timed invocation with an optional enclosing call.
#[derive(Clone, Debug)]
pub struct ToolSpan {
    note: String,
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
            note: String::new(),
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
    stopped: Option<String>,
    failures: bool,
    // None follows the newest call. Reading an older page freezes its end.
    page_end: Option<usize>,
}
impl ToolWaterfall {
    /// Rows in display order, with parents before children.
    #[must_use]
    pub fn new(spans: Vec<ToolSpan>) -> Self {
        Self {
            shell: Shell::new(),
            spans,
            open: None,
            stopped: None,
            failures: false,
            page_end: None,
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
                span.note = super::one_line(reason.as_ref());
            }
        }
    }
    /// Mark a call as failed. Use a short public explanation, never a raw tool response.
    /// The next update replaces the error.
    pub fn set_error(&mut self, index: usize, reason: impl AsRef<str>) {
        if let Some(span) = self.spans.get_mut(index) {
            span.state = ToolState::Error;
            span.note = super::one_line(reason.as_ref());
        }
    }

    /// Show a host-confirmed interruption, preserving recorded times and results.
    /// Pass None to show live states again. This never cancels a tool.
    pub fn set_stopped(&mut self, reason: Option<&str>) {
        self.stopped = reason.map(super::one_line);
    }

    /// Update an existing call while preserving the open detail.
    pub fn update(&mut self, index: usize, elapsed: u64, state: ToolState) {
        if let Some(span) = self.spans.get_mut(index) {
            span.note.clear();
            span.elapsed = elapsed;
            span.state = state;
            if self.failures && state != ToolState::Error {
                if self.open == Some(index) {
                    self.open = None;
                }
                if !self.spans.iter().any(|s| s.state == ToolState::Error) {
                    self.failures = false;
                    self.page_end = None;
                }
            }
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
    fn visible(&self) -> Vec<usize> {
        self.spans
            .iter()
            .enumerate()
            .filter(|(_, s)| !self.failures || s.state == ToolState::Error)
            .map(|(i, _)| i)
            .collect()
    }

    fn range(&self, rows: &[usize]) -> std::ops::Range<usize> {
        let mut end = self.page_end.unwrap_or(rows.len()).min(rows.len());
        if let Some(pos) = self.open.and_then(|i| rows.iter().position(|n| *n == i)) {
            // A new arrival must not pull the expanded call off screen.
            end = end.min(pos + PAGE);
        }
        end.saturating_sub(PAGE)..end
    }

    /// Arrows to the other pages, then the way to the failures. One row on a narrow phone.
    fn controls(
        &self,
        r: &mut Report<'_, '_>,
        ctx: &UiContext<'_>,
        range: std::ops::Range<usize>,
        total: usize,
    ) {
        let failures = self
            .spans
            .iter()
            .filter(|s| s.state == ToolState::Error)
            .count();
        // A short list shows every failure as it is.
        if self.spans.len() <= PAGE {
            return;
        }
        let row = r.space(r.m.row);
        if total > PAGE {
            let arrows = [
                (EARLIER, "Earlier", IconName::ChevronLeft, range.start == 0),
                (LATER, "Later", IconName::ChevronRight, range.end == total),
            ];
            let mut x = row.x;
            for (key, name, icon, end) in arrows {
                let rect = Rect::new(x, row.y, r.m.row, r.m.row);
                r.doc.stop(
                    Stop::new(key, rect, name)
                        .chrome(Chrome::Icon(icon))
                        .disabled(end),
                );
                x = rect.right() + r.m.gap;
            }
        }
        if failures > 0 {
            let name = if self.failures {
                "All calls".to_owned()
            } else {
                format!("Failed {failures}")
            };
            let width = super::button_width(&name, &r.m, ctx).min(row.width);
            let x = if total > PAGE {
                row.right() - width
            } else {
                row.x
            };
            r.doc.stop(
                Stop::new(FILTER, Rect::new(x, row.y, width, r.m.row), name)
                    .chrome(Chrome::Button(ButtonVariant::Secondary)),
            );
        }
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
        match key {
            EARLIER | LATER => {
                let rows = self.visible();
                let range = self.range(&rows);
                let end = if key == EARLIER {
                    range.start
                } else {
                    range.end + PAGE
                };
                self.page_end = (end < rows.len()).then_some(end);
                self.open = None;
            }
            FILTER => {
                self.failures = !self.failures;
                self.page_end = None;
                self.open = None;
            }
            _ => {
                let i = (key / 2) as usize;
                self.open = (self.open != Some(i)).then_some(i);
            }
        }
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
        let rows = self.visible();
        let range = self.range(&rows);
        let shown = &rows[range.clone()];
        let paged = self.spans.len() > PAGE;
        if let Some(reason) = &self.stopped {
            summary.push_str("\nRun stopped");
            if !reason.trim().is_empty() {
                summary.push_str(&format!(" · {reason}"));
            }
        } else if let Some(blocked) = self
            .spans
            .iter()
            .find(|s| s.state != ToolState::Error && !s.note.is_empty())
        {
            summary.push_str(&format!("\n{} · {}", blocked.name, blocked.note));
        }
        if paged {
            let label = if self.failures { "Failures" } else { "Calls" };
            summary.push_str(&format!(
                "\n{label} {}–{} of {}",
                range.start + 1,
                range.end,
                rows.len()
            ));
        }
        let mut r = Report::new(o, w, ctx, "Tool calls", &summary);
        self.controls(&mut r, ctx, range, rows.len());
        // Zoom the shared axis to this page. Expanded timestamps stay run-relative.
        let zoom = paged && !self.failures;
        let origin = if zoom {
            shown
                .iter()
                .map(|&i| self.spans[i].start)
                .min()
                .unwrap_or(0)
        } else {
            0
        };
        let until = if zoom {
            let ends = shown.iter().map(|&i| {
                let span = &self.spans[i];
                span.start.saturating_add(span.elapsed)
            });
            ends.max().unwrap_or(0)
        } else {
            end
        };
        let mut depths = Vec::new();
        let parents: Vec<_> = shown
            .iter()
            .enumerate()
            .map(|(row, &i)| {
                let parent = self.spans[i]
                    .parent
                    .and_then(|n| shown[..row].iter().position(|k| *k == n));
                depths.push(parent.map_or(0usize, |n| depths[n] + 1));
                parent
            })
            .collect();
        let mut branches = Vec::new();
        let left = r.x;
        let full = r.w;
        let wide = full >= s.s8 * 15.;
        // Keep the narrow timeline clear of the branches, with a common origin for all bars.
        let gutter = (depths.iter().max().copied().unwrap_or(0) as f32 * s.s4).min(full * 0.2);
        for (slot, &i) in shown.iter().enumerate() {
            let span = &self.spans[i];
            let parent = span.parent.filter(|&n| n < i);
            let depth = depths[slot];
            let indent = (depth as f32 * s.s4).min(full * 0.2);
            r.x = left + indent;
            r.w = full * (if wide { 0.5 } else { 1. }) - indent;
            let stopped = self.stopped.is_some();
            let state = match span.state {
                ToolState::Completed | ToolState::Error => span.state.label(),
                ToolState::Running if stopped => "Stopped",
                _ if stopped => "Not started",
                _ if !span.note.is_empty() => "Waiting",
                _ => span.state.label(),
            };
            let mut meta = format!("{} · {}", state, duration(span.elapsed));
            let mut detail = String::new();
            if !span.note.is_empty() {
                if span.state == ToolState::Error {
                    meta.push('\n');
                    meta.push_str(&span.note);
                } else if !stopped {
                    detail.push_str(&span.note);
                    detail.push('\n');
                }
            }
            if let Some(n) = parent {
                detail.push_str(&format!("Inside {}\n", self.spans[n].name));
            }
            let began = if span.start == 0 {
                "Started at once".to_owned()
            } else {
                format!("Started after {}", duration(span.start))
            };
            let lasted = duration(span.elapsed);
            detail.push_str(&match span.state {
                ToolState::Completed | ToolState::Error => format!("{began} · took {lasted}"),
                ToolState::Running if stopped => format!("{began} · ran {lasted}"),
                ToolState::Running => format!("{began} · {lasted} so far"),
                _ => "Not started".to_owned(),
            });
            let row = r.row(i, self.open == Some(i), &span.name, &meta, &detail);
            branches.push(row.bottom());
            if let Some(n) = parents[slot] {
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
            let scale = track.width / (until - origin).max(1) as f32;
            let width = (span.elapsed as f32 * scale).max(s.s1_5).min(track.width);
            let x = (track.x + (span.start - origin) as f32 * scale).min(track.right() - width);
            let color = match span.state {
                ToolState::Error => p.danger,
                ToolState::Running if !stopped => p.accent_ink,
                ToolState::Completed => data_color(t, 0),
                _ => p.muted,
            };
            if span.state == ToolState::Running && !stopped {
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
                let mut center = (x + width + side * 0.5 + s.s1).min(track.right() - side * 0.5);
                // A short bar at the end of the track stays visible beside its mark.
                if center - side * 0.5 < x + width && width < side {
                    center = x - side * 0.5 - s.s1;
                }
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
