//! Calm "thinking" indicators: [`ThinkingState`] and the collapsible [`Reasoning`] panel.
use std::time::Instant;

use super::common::{
    Doc, Model, Shell, format_secs, metrics, model_widget, text_width, tick_phase,
};
use crate::{
    AccessRole, EventResponse, LivePoliteness, Point, Rect, Semantics, UiContext,
    widgets::ActivityState,
};

/// What the agent is doing while it is busy; supplies the status wording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThinkingKind {
    /// General reasoning.
    Thinking,
    /// Looking something up.
    Searching,
    /// Reading source files or documents.
    ReadingFiles,
    /// Producing the answer or editing files.
    Writing,
    /// Executing tools.
    RunningTools,
    /// Application-defined wording, without a trailing ellipsis.
    Custom(String),
}

impl ThinkingKind {
    /// Status wording without the trailing ellipsis.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Thinking => "Thinking".into(),
            Self::Searching => "Searching".into(),
            Self::ReadingFiles => "Reading files".into(),
            Self::Writing => "Writing".into(),
            Self::RunningTools => "Running tools".into(),
            Self::Custom(text) => text.clone(),
        }
    }
}

/// A status glyph plus a gently shimmering label such as "Searching…".
///
/// While active the label's highlight travels slowly across the text using demand-driven ticks;
/// with reduced motion the label is static, full-contrast text.
#[derive(Debug)]
pub struct ThinkingState {
    shell: Shell,
    kind: ThinkingKind,
    active: bool,
    phase: f32,
}

impl ThinkingState {
    /// Creates an active indicator.
    #[must_use]
    pub fn new(kind: ThinkingKind) -> Self {
        Self {
            shell: Shell::new(),
            kind,
            active: true,
            phase: 0.,
        }
    }
    /// Sets whether work is in progress.
    #[must_use]
    pub fn with_active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    /// Changes the status wording.
    pub fn set_kind(&mut self, kind: ThinkingKind) {
        self.kind = kind;
    }
    /// Starts or stops the animation.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }
    /// Whether work is in progress.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }
    /// Displayed text, e.g. `Searching…`.
    #[must_use]
    pub fn text(&self) -> String {
        match (&self.kind, self.active) {
            (ThinkingKind::Custom(t), _) => t.clone(),
            (k, true) => format!("{}…", k.label()),
            (k, false) => k.label(),
        }
    }
}

impl Model for ThinkingState {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let m = metrics(ctx);
        let h = t.control_heights.xs;
        let mut d = Doc::new();
        d.height = h;
        let state = if self.active {
            ActivityState::Working
        } else {
            ActivityState::Done
        };
        d.status(Point::new(o.x + t.spacing.s2, o.y + h * 0.5), state);
        let x = o.x + t.spacing.s2 + t.spacing.s3;
        let r = Rect::new(x, o.y, (o.x + w - x).max(0.), h);
        if self.active {
            d.shimmer(r, &self.text(), m.label, self.phase);
        } else {
            d.text(r, &self.text(), m.label, t.palette.muted);
        }
        d
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Status)
            .named(self.text())
            .live(LivePoliteness::Polite)
    }
    fn node_name(&self) -> &'static str {
        "ThinkingState"
    }
    fn activate(&mut self, _key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        tick_phase(&mut self.phase, dt_ms, self.active, ctx)
    }
    fn fit_width(&self, ctx: &UiContext<'_>) -> Option<f32> {
        let t = ctx.theme;
        Some(
            t.spacing.s2
                + t.spacing.s3
                + text_width(&self.text(), t.type_scale.label)
                + t.spacing.s2,
        )
    }
    fn animating(&self, ctx: &UiContext<'_>) -> bool {
        self.active && !ctx.theme.motion.reduced
    }
}
model_widget!(ThinkingState);

/// A collapsible reasoning panel.
///
/// It opens by itself while text streams in and folds away when streaming ends (unless the user
/// toggled it), leaving a "Thought for 12s" summary the user can reopen.
#[derive(Debug)]
pub struct Reasoning {
    shell: Shell,
    text: String,
    streaming: bool,
    open: bool,
    user_open: Option<bool>,
    secs: Option<u32>,
    elapsed_ms: f32,
    /// When streaming began: ticks stop under reduced motion, time does not.
    started: Option<Instant>,
    phase: f32,
    kind: ThinkingKind,
    toggled: bool,
}

impl Default for Reasoning {
    fn default() -> Self {
        Self::new()
    }
}

impl Reasoning {
    /// Creates a collapsed, finished panel.
    #[must_use]
    pub fn new() -> Self {
        Self {
            shell: Shell::new(),
            text: String::new(),
            streaming: false,
            open: false,
            user_open: None,
            secs: None,
            elapsed_ms: 0.,
            started: None,
            phase: 0.,
            kind: ThinkingKind::Thinking,
            toggled: false,
        }
    }
    /// Sets the reasoning text.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// Starts in the streaming state (open, shimmering header).
    #[must_use]
    pub fn with_streaming(mut self, streaming: bool) -> Self {
        self.set_streaming(streaming);
        self
    }
    /// Sets the final duration shown as "Thought for Ns".
    #[must_use]
    pub fn with_duration_secs(mut self, secs: u32) -> Self {
        self.secs = Some(secs);
        self
    }
    /// Sets the status wording while streaming.
    #[must_use]
    pub fn with_kind(mut self, kind: ThinkingKind) -> Self {
        self.kind = kind;
        self
    }
    /// Forces the open state.
    #[must_use]
    pub fn with_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// Replaces the reasoning text.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
    }
    /// Appends streamed text.
    pub fn append_text(&mut self, chunk: &str) {
        self.text.push_str(chunk);
    }
    /// Reasoning text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Switches streaming. Starting opens the panel; finishing collapses it unless the user chose.
    pub fn set_streaming(&mut self, streaming: bool) {
        if streaming && !self.streaming {
            self.open = true;
            self.user_open = None;
            self.elapsed_ms = 0.;
            self.started = Some(Instant::now());
            self.secs = None;
        }
        if !streaming && self.streaming {
            if self.secs.is_none() {
                let clock = self
                    .started
                    .map_or(0., |start| start.elapsed().as_secs_f32());
                self.secs = Some(clock.max(self.elapsed_ms / 1000.).round() as u32);
            }
            if self.user_open.is_none() {
                self.open = false;
            }
        }
        self.streaming = streaming;
    }
    /// Sets the final duration.
    pub fn set_duration_secs(&mut self, secs: u32) {
        self.secs = Some(secs);
    }
    /// Opens or closes the panel as if the user had chosen.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        self.user_open = Some(open);
    }
    /// Whether the body is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Whether text is still streaming.
    #[must_use]
    pub fn is_streaming(&self) -> bool {
        self.streaming
    }
    /// Header wording: "Thinking…" while streaming, otherwise "Thought for 12s".
    #[must_use]
    pub fn header_label(&self) -> String {
        if self.streaming {
            return format!("{}…", self.kind.label());
        }
        match self.secs {
            Some(n) if n > 0 => format!("Thought for {}", format_secs(n)),
            _ => "Thought for a few seconds".into(),
        }
    }
    /// Consumes a pending user toggle.
    pub fn take_toggled(&mut self) -> bool {
        std::mem::take(&mut self.toggled)
    }
    /// Hit rectangle of the header after layout.
    #[must_use]
    pub fn header_bounds(&self) -> Rect {
        self.shell.nav.stop(0).map_or(Rect::ZERO, |s| s.rect)
    }
}

impl Model for Reasoning {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let m = metrics(ctx);
        let p = &t.palette;
        let mut d = Doc::new();
        let row = Rect::new(o.x, o.y, w, m.row);
        let title = d.disclosure(row, 0, &self.header_label(), self.open, ctx);
        if self.streaming {
            d.shimmer(title, &self.header_label(), m.copy, self.phase);
        } else {
            d.text(title, &self.header_label(), m.copy, p.muted);
        }
        d.height = m.row;
        if self.open && !self.text.is_empty() {
            let y = o.y + m.row + m.gap;
            let indent = t.spacing.s2 + m.icon + t.spacing.s2;
            let tw = (w - indent - t.spacing.s2).max(1.);
            let h = d.para(o.x + indent, y, tw, &self.text, m.copy, p.muted);
            let rule_x = o.x + t.spacing.s2 + m.icon * 0.5;
            d.line(
                Point::new(rule_x, y),
                Point::new(rule_x, y + h),
                p.border_strong,
            );
            d.height = m.row + m.gap + h + t.spacing.s2;
        }
        d
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named("Reasoning")
            .described(self.header_label())
    }
    fn node_name(&self) -> &'static str {
        "Reasoning"
    }
    fn activate(&mut self, _key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        self.open = !self.open;
        self.user_open = Some(self.open);
        self.toggled = true;
        EventResponse::HANDLED_REPAINT
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        if self.streaming && dt_ms.is_finite() {
            self.elapsed_ms += dt_ms.max(0.);
        }
        tick_phase(&mut self.phase, dt_ms, self.streaming, ctx)
    }
    fn animating(&self, ctx: &UiContext<'_>) -> bool {
        self.streaming && !ctx.theme.motion.reduced
    }
}
model_widget!(Reasoning);

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn duration_is_real_time_even_without_ticks() {
        let mut r = Reasoning::new().with_streaming(true);
        r.started = Instant::now().checked_sub(Duration::from_secs(5));
        r.set_streaming(false);
        assert_eq!(r.header_label(), "Thought for 5s");
    }
}
