//! A collapsible tool-invocation card with parameters, result or error, and copy actions.
use super::common::{
    Chrome, Doc, FEEDBACK_MS, Model, Shell, Stop, metrics, model_widget, text_width,
};
use crate::{
    AccessRole, Event, EventResponse, IconName, Point, Rect, Semantics, UiContext,
    clipboard::{Clipboard, SystemClipboard},
    font,
    widgets::ActivityState,
};
use std::{cell::RefCell, rc::Rc};

/// Lifecycle of a tool invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolState {
    /// Requested but not started.
    Pending,
    /// Executing.
    Running,
    /// Waiting for the user to approve it.
    AwaitingApproval,
    /// Finished successfully.
    Completed,
    /// Finished with an error.
    Error,
}

impl ToolState {
    /// Concise wording shown in the header.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Running => "Running",
            Self::AwaitingApproval => "Awaiting approval",
            Self::Completed => "Completed",
            Self::Error => "Error",
        }
    }
    /// Matching shape-coded activity state.
    #[must_use]
    pub fn activity(self) -> ActivityState {
        match self {
            Self::Pending => ActivityState::Queued,
            Self::Running => ActivityState::Working,
            Self::AwaitingApproval => ActivityState::NeedsInput,
            Self::Completed => ActivityState::Done,
            Self::Error => ActivityState::Failed,
        }
    }
}

const HEADER: u64 = 0;
const COPY_INPUT: u64 = 1;
const COPY_OUTPUT: u64 = 2;

/// A tool invocation card.
pub struct ToolCall {
    shell: Shell,
    name: String,
    state: ToolState,
    duration: Option<String>,
    params: Vec<(String, String)>,
    code: Option<String>,
    output: Option<String>,
    error: Option<String>,
    open: bool,
    clipboard: Rc<RefCell<dyn Clipboard>>,
    copied: Option<(u64, f32)>,
    copy_failed: bool,
}

impl ToolCall {
    /// Creates a collapsed card.
    #[must_use]
    pub fn new(name: impl Into<String>, state: ToolState) -> Self {
        Self {
            shell: Shell::new(),
            name: name.into(),
            state,
            duration: None,
            params: Vec::new(),
            code: None,
            output: None,
            error: None,
            open: false,
            clipboard: Rc::new(RefCell::new(SystemClipboard::new())),
            copied: None,
            copy_failed: false,
        }
    }
    /// Shows the elapsed time, e.g. `1.2s`.
    #[must_use]
    pub fn with_duration(mut self, text: impl Into<String>) -> Self {
        self.duration = Some(text.into());
        self
    }
    /// Shows parameters as key/value rows.
    #[must_use]
    pub fn with_params<I, K, V>(mut self, params: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        self.params = params
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        self
    }
    /// Shows the input as a block of code (for example JSON) instead of key/value rows.
    #[must_use]
    pub fn with_input_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }
    /// Sets the result text.
    #[must_use]
    pub fn with_output(mut self, text: impl Into<String>) -> Self {
        self.output = Some(text.into());
        self
    }
    /// Sets the error text.
    #[must_use]
    pub fn with_error(mut self, text: impl Into<String>) -> Self {
        self.error = Some(text.into());
        self
    }
    /// Sets whether the body is visible.
    #[must_use]
    pub fn with_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// Uses an application-supplied clipboard.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Rc::new(RefCell::new(clipboard));
        self
    }
    /// Updates the lifecycle state.
    pub fn set_state(&mut self, state: ToolState) {
        self.state = state;
    }
    /// Current lifecycle state.
    #[must_use]
    pub fn state(&self) -> ToolState {
        self.state
    }
    /// Updates the elapsed time.
    pub fn set_duration(&mut self, text: impl Into<String>) {
        self.duration = Some(text.into());
    }
    /// Sets the result text.
    pub fn set_output(&mut self, text: impl Into<String>) {
        self.output = Some(text.into());
    }
    /// Sets the error text.
    pub fn set_error(&mut self, text: impl Into<String>) {
        self.error = Some(text.into());
    }
    /// Opens or closes the body.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }
    /// Whether the body is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Tool name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Whether a successful copy is being confirmed.
    #[must_use]
    pub fn copied(&self) -> bool {
        self.copied.is_some() && !self.copy_failed
    }
    /// Header hit rectangle after layout.
    #[must_use]
    pub fn header_bounds(&self) -> Rect {
        self.shell.nav.stop(HEADER).map_or(Rect::ZERO, |s| s.rect)
    }
    /// Copy-parameters button rectangle after layout.
    #[must_use]
    pub fn copy_input_bounds(&self) -> Option<Rect> {
        self.shell.nav.stop(COPY_INPUT).map(|s| s.rect)
    }
    /// Copy-result button rectangle after layout.
    #[must_use]
    pub fn copy_output_bounds(&self) -> Option<Rect> {
        self.shell.nav.stop(COPY_OUTPUT).map(|s| s.rect)
    }
    fn input_text(&self) -> Option<String> {
        if let Some(code) = &self.code {
            return Some(code.clone());
        }
        (!self.params.is_empty()).then(|| {
            self.params
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join("\n")
        })
    }
    fn copy_icon(&self, key: u64) -> IconName {
        if self.copied.is_some_and(|(k, _)| k == key) && !self.copy_failed {
            IconName::Check
        } else {
            IconName::Copy
        }
    }
}

impl Model for ToolCall {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let head = Rect::new(o.x + s.s1, o.y + s.s1, (w - s.s2).max(1.), m.row);
        let title = d.disclosure(
            head,
            HEADER,
            &format!("{}, {}", self.name, self.state.label()),
            self.open,
            ctx,
        );
        let state = self.state.label();
        let sw = text_width(state, m.label);
        let dw = self
            .duration
            .as_deref()
            .map_or(0., |x| text_width(x, m.label) + s.s3);
        let right = title.right();
        d.text(
            Rect::new(right - sw, title.y, sw, title.height),
            state,
            m.label,
            p.muted,
        );
        if let Some(dur) = &self.duration {
            d.text(
                Rect::new(right - sw - dw, title.y, dw - s.s3, title.height),
                dur,
                m.label,
                p.muted,
            );
        }
        d.status(
            Point::new(title.x + s.s2, title.center().y),
            self.state.activity(),
        );
        let nx = title.x + s.s2 + s.s3;
        d.text(
            Rect::new(
                nx,
                title.y,
                (right - sw - dw - s.s2 - nx).max(0.),
                title.height,
            ),
            &self.name,
            m.copy,
            p.text,
        );
        let mut y = head.bottom() + s.s1;
        if self.open {
            let ix = o.x + m.pad;
            let iw = (w - m.pad * 2.).max(1.);
            d.line(
                Point::new(o.x + m.pad, y),
                Point::new(o.x + w - m.pad, y),
                p.border_subtle,
            );
            y += m.gap + s.s1;
            let section =
                |d: &mut Doc, y: &mut f32, title: &str, ink, key: Option<(u64, String)>| {
                    let h = m.row.max(t.control_heights.xs);
                    d.text(Rect::new(ix, *y, iw - m.row, h), title, m.label, ink);
                    if let Some((k, name)) = key {
                        d.stop(
                            Stop::new(k, Rect::new(ix + iw - m.row, *y, m.row, h), name)
                                .chrome(Chrome::Icon(self.copy_icon(k))),
                        );
                    }
                    *y += h;
                };
            if let Some(code) = &self.code {
                section(
                    &mut d,
                    &mut y,
                    "Parameters",
                    p.muted,
                    Some((COPY_INPUT, "Copy parameters".into())),
                );
                let ph = super::common::para_height(code, m.label, iw - s.s4 * 2.);
                let r = Rect::new(ix, y, iw, ph + s.s3 * 2.);
                d.rect(r, t.radii.sm, Some(p.surface_sunken), None);
                d.para(
                    r.x + s.s4,
                    r.y + s.s3,
                    r.width - s.s4 * 2.,
                    code,
                    m.label,
                    p.text,
                );
                y = r.bottom() + s.s2;
            } else if !self.params.is_empty() {
                section(
                    &mut d,
                    &mut y,
                    "Parameters",
                    p.muted,
                    Some((COPY_INPUT, "Copy parameters".into())),
                );
                let kw = self
                    .params
                    .iter()
                    .map(|(k, _)| text_width(k, m.label))
                    .fold(0., f32::max)
                    .min(iw * 0.4);
                let vx = ix + kw + s.s3;
                let vw = (ix + iw - vx).max(1.);
                for (k, v) in &self.params {
                    let h = d
                        .para(vx, y + s.s0_5, vw, v, m.copy, p.text)
                        .max(font::line_height(m.copy));
                    d.text(
                        Rect::new(ix, y, kw, font::line_height(m.copy) + s.s1),
                        k,
                        m.label,
                        p.muted,
                    );
                    y += h + s.s2;
                }
                y += s.s1;
            }
            if let Some(out) = &self.output {
                section(
                    &mut d,
                    &mut y,
                    "Result",
                    p.muted,
                    Some((COPY_OUTPUT, "Copy result".into())),
                );
                let ph = super::common::para_height(out, m.label, iw - s.s4 * 2.);
                let r = Rect::new(ix, y, iw, ph + s.s3 * 2.);
                d.rect(r, t.radii.sm, Some(p.surface_sunken), None);
                d.para(
                    r.x + s.s4,
                    r.y + s.s3,
                    r.width - s.s4 * 2.,
                    out,
                    m.label,
                    p.text,
                );
                y = r.bottom() + s.s2;
            }
            if let Some(err) = &self.error {
                let ink = if p.danger.contrast_ratio(p.surface_sunken) >= 4.5 {
                    p.danger
                } else {
                    p.text
                };
                section(&mut d, &mut y, "Error", ink, None);
                let ph = super::common::para_height(err, m.label, iw - s.s4 * 2.);
                let r = Rect::new(ix, y, iw, ph + s.s3 * 2.);
                d.rect(
                    r,
                    t.radii.sm,
                    Some(p.surface_sunken),
                    Some((t.focus_width * 0.5, p.danger)),
                );
                d.para(
                    r.x + s.s4,
                    r.y + s.s3,
                    r.width - s.s4 * 2.,
                    err,
                    m.label,
                    ink,
                );
                y = r.bottom() + s.s2;
            }
            y += m.pad - s.s2;
        } else {
            y += s.s1;
        }
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named(format!("Tool call: {}", self.name))
            .described(self.state.label())
    }
    fn node_name(&self) -> &'static str {
        "ToolCall"
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        match key {
            HEADER => self.open = !self.open,
            COPY_INPUT | COPY_OUTPUT => {
                let text = if key == COPY_INPUT {
                    self.input_text()
                } else {
                    self.output.clone()
                };
                if let Some(text) = text {
                    self.copy_failed = self.clipboard.borrow_mut().write_text(&text).is_err();
                    self.copied = Some((key, FEEDBACK_MS));
                }
            }
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
    fn pre_event(&mut self, e: &Event, _ctx: &UiContext<'_>) -> Option<EventResponse> {
        if matches!(e, Event::FocusLost) {
            self.copied = None;
        }
        None
    }
    fn tick(&mut self, dt_ms: f32, _ctx: &UiContext<'_>) -> EventResponse {
        if let Some((k, left)) = self.copied {
            let left = left - dt_ms.max(0.);
            self.copied = (left > 0.).then_some((k, left));
            return EventResponse {
                needs_repaint: true,
                ..EventResponse::IGNORED
            };
        }
        EventResponse::IGNORED
    }
    fn animating(&self, _ctx: &UiContext<'_>) -> bool {
        self.copied.is_some()
    }
}
model_widget!(ToolCall);
