//! A collapsible tool-invocation card with parameters, result or error, and copy actions.
use super::common::{
    Chrome, Doc, Model, Shell, Stop, metrics, model_widget, para_height, text_width,
};
use super::kit::Copier;
use crate::{
    AccessRole, Event, EventResponse, IconName, Point, Rect, Semantics, UiContext,
    clipboard::Clipboard, font, widgets::ActivityState, widgets::ButtonVariant,
};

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
/// "Show more" stops of the parameters, result and error sections.
const MORE: [u64; 3] = [3, 4, 5];
/// Text shown before "Show more": enough to read, cheap to shape.
const PREVIEW_LINES: usize = 40;
const PREVIEW_BYTES: usize = 4_000;

/// The start of `text` that shows while its section is collapsed.
fn preview(text: &str, full: bool) -> &str {
    if full {
        return text;
    }
    let mut end = text.len().min(PREVIEW_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    if let Some((i, _)) = text[..end].match_indices('\n').nth(PREVIEW_LINES - 1) {
        end = i;
    }
    &text[..end]
}

/// A tool invocation card.
pub struct ToolCall {
    shell: Shell,
    name: String,
    state: ToolState,
    summary: String,
    not_run: Option<String>,
    icon: Option<IconName>,
    duration: Option<String>,
    params: Vec<(String, String)>,
    code: Option<String>,
    output: Option<String>,
    error: Option<String>,
    open: bool,
    copier: Copier,
    /// The copy stop the confirmation belongs to.
    copy_key: u64,
    /// Which long sections are shown whole.
    full: [bool; 3],
}

impl ToolCall {
    /// Creates a collapsed card.
    #[must_use]
    pub fn new(name: impl Into<String>, state: ToolState) -> Self {
        Self {
            shell: Shell::new(),
            name: name.into(),
            state,
            summary: String::new(),
            not_run: None,
            icon: None,
            duration: None,
            params: Vec::new(),
            code: None,
            output: None,
            error: None,
            open: false,
            copier: Copier::new(),
            copy_key: COPY_INPUT,
            full: [false; 3],
        }
    }
    /// A target or short description, separate from the tool name. Expanding wraps it in full.
    #[must_use]
    pub fn with_summary(mut self, text: impl Into<String>) -> Self {
        self.summary = text.into();
        self
    }
    /// Show this icon beside the name in place of the default activity glyph.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    /// Present the call as skipped until the next `set_state`, preserving the last lifecycle state.
    pub fn set_not_run(&mut self, reason: impl Into<String>) {
        let reason = reason.into();
        self.not_run = Some(if reason.trim().is_empty() {
            "No reason supplied".into()
        } else {
            reason
        });
    }
    /// Why this call was skipped, if applicable.
    #[must_use]
    pub fn not_run_reason(&self) -> Option<&str> {
        self.not_run.as_deref()
    }
    fn status(&self) -> &'static str {
        if self.not_run.is_some() {
            "Not run"
        } else {
            self.state.label()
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
        self.copier.set(clipboard);
        self
    }
    /// Updates the lifecycle state.
    pub fn set_state(&mut self, state: ToolState) {
        self.not_run = None;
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
        self.copier.copied()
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
        if self.copy_key == key && self.copier.copied() {
            IconName::Check
        } else if self.copy_key == key && self.copier.failed() {
            IconName::Warning
        } else {
            IconName::Copy
        }
    }
    fn copy_name(&self, key: u64, name: &str) -> String {
        if self.copy_key == key && self.copier.failed() {
            format!("{name}: copy failed")
        } else {
            name.to_owned()
        }
    }
    /// The expander under a section too long to show at once.
    fn more(&self, d: &mut Doc, y: &mut f32, which: usize, x: f32, ctx: &UiContext<'_>) {
        let m = metrics(ctx);
        let name = if self.full[which] {
            "Show less"
        } else {
            "Show more"
        };
        let w = text_width(name, m.copy) + ctx.theme.spacing.s3 * 2.;
        d.stop(
            Stop::new(MORE[which], Rect::new(x, *y, w.max(m.row), m.row), name)
                .chrome(Chrome::Button(ButtonVariant::Ghost))
                .expanded(self.full[which]),
        );
        *y += m.row + ctx.theme.spacing.s2;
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
        let state = self.status();
        let mut label = format!("{}, {state}", self.name);
        if !self.summary.is_empty() {
            label.push_str(", ");
            label.push_str(&self.summary);
        }
        let title = d.disclosure(head, HEADER, &label, self.open, ctx);
        let sw = text_width(state, m.label);
        let dw = self
            .duration
            .as_deref()
            .map_or(0., |x| text_width(x, m.label) + s.s3)
            .min((title.width - sw - s.s8 * 3.).max(0.));
        let right = title.right();
        d.text(
            Rect::new(right - sw, title.y, sw, title.height),
            state,
            m.label,
            p.muted,
        );
        if let Some(dur) = self.duration.as_ref().filter(|_| dw > s.s3) {
            d.text(
                Rect::new(right - sw - dw, title.y, dw - s.s3, title.height),
                dur,
                m.label,
                p.muted,
            );
        }
        let nx = if let Some(icon) = self
            .icon
            .or_else(|| self.not_run.as_ref().map(|_| IconName::Minus))
        {
            d.icon(
                Rect::new(title.x, title.center().y - m.icon * 0.5, m.icon, m.icon),
                icon,
                p.muted,
            );
            title.x + m.icon + s.s2
        } else {
            d.status(
                Point::new(title.x + s.s2, title.center().y),
                self.state.activity(),
            );
            title.x + s.s2 + s.s3
        };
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
        let ix = o.x + m.pad;
        let iw = (w - m.pad * 2.).max(1.);
        if !self.summary.is_empty() {
            if self.open {
                y += d.para(ix, y, iw, &self.summary, m.copy, p.text);
            } else {
                let h = font::line_height(m.copy);
                d.text(Rect::new(ix, y, iw, h), &self.summary, m.copy, p.text);
                y += h;
            }
            y += s.s2;
        }
        if let Some(reason) = &self.not_run {
            y += d.para(ix, y, iw, reason, m.label, p.muted) + s.s2;
        }
        if self.open
            && (self.code.is_some()
                || !self.params.is_empty()
                || self.output.is_some()
                || self.error.is_some())
        {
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
                    Some((COPY_INPUT, self.copy_name(COPY_INPUT, "Copy parameters"))),
                );
                let shown = preview(code, self.full[0]);
                let ph = para_height(shown, m.label, iw - s.s4 * 2.);
                let r = Rect::new(ix, y, iw, ph + s.s3 * 2.);
                d.rect(r, t.radii.sm, Some(p.surface_sunken), None);
                d.para(
                    r.x + s.s4,
                    r.y + s.s3,
                    r.width - s.s4 * 2.,
                    shown,
                    m.label,
                    p.text,
                );
                y = r.bottom() + s.s2;
                if preview(code, false).len() < code.len() {
                    self.more(&mut d, &mut y, 0, ix, ctx);
                }
            } else if !self.params.is_empty() {
                section(
                    &mut d,
                    &mut y,
                    "Parameters",
                    p.muted,
                    Some((COPY_INPUT, self.copy_name(COPY_INPUT, "Copy parameters"))),
                );
                let rows = if self.full[0] {
                    self.params.len()
                } else {
                    self.params.len().min(PREVIEW_LINES)
                };
                let long = self.params.len() > PREVIEW_LINES
                    || self
                        .params
                        .iter()
                        .take(rows)
                        .any(|(_, v)| preview(v, false).len() < v.len());
                let kw = self.params[..rows]
                    .iter()
                    .map(|(k, _)| text_width(k, m.label))
                    .fold(0., f32::max)
                    .min(iw * 0.4);
                let vx = ix + kw + s.s3;
                let vw = (ix + iw - vx).max(1.);
                for (k, v) in &self.params[..rows] {
                    let h = d
                        .para(vx, y + s.s0_5, vw, preview(v, self.full[0]), m.copy, p.text)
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
                if long {
                    self.more(&mut d, &mut y, 0, ix, ctx);
                }
            }
            if let Some(out) = &self.output {
                section(
                    &mut d,
                    &mut y,
                    "Result",
                    p.muted,
                    Some((COPY_OUTPUT, self.copy_name(COPY_OUTPUT, "Copy result"))),
                );
                let shown = preview(out, self.full[1]);
                let ph = para_height(shown, m.label, iw - s.s4 * 2.);
                let r = Rect::new(ix, y, iw, ph + s.s3 * 2.);
                d.rect(r, t.radii.sm, Some(p.surface_sunken), None);
                d.para(
                    r.x + s.s4,
                    r.y + s.s3,
                    r.width - s.s4 * 2.,
                    shown,
                    m.label,
                    p.text,
                );
                y = r.bottom() + s.s2;
                if preview(out, false).len() < out.len() {
                    self.more(&mut d, &mut y, 1, ix, ctx);
                }
            }
            if let Some(err) = &self.error {
                let ink = if p.danger.contrast_ratio(p.surface_sunken) >= 4.5 {
                    p.danger
                } else {
                    p.text
                };
                section(&mut d, &mut y, "Error", ink, None);
                let shown = preview(err, self.full[2]);
                let ph = para_height(shown, m.label, iw - s.s4 * 2.);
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
                    shown,
                    m.label,
                    ink,
                );
                y = r.bottom() + s.s2;
                if preview(err, false).len() < err.len() {
                    self.more(&mut d, &mut y, 2, ix, ctx);
                }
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
        let mut description = self.status().to_owned();
        for detail in [Some(self.summary.as_str()), self.not_run_reason()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
        {
            description.push_str(". ");
            description.push_str(detail);
        }
        Semantics::new(AccessRole::Group)
            .named(format!("Tool call: {}", self.name))
            .described(description)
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
                    self.copier.copy(&text);
                    self.copy_key = key;
                }
            }
            _ if MORE.contains(&key) => {
                for (full, more) in self.full.iter_mut().zip(MORE) {
                    *full ^= key == more;
                }
            }
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
    fn pre_event(&mut self, e: &Event, _ctx: &UiContext<'_>) -> Option<EventResponse> {
        if matches!(e, Event::FocusLost) {
            self.copier.clear();
        }
        None
    }
    fn tick(&mut self, dt_ms: f32, _ctx: &UiContext<'_>) -> EventResponse {
        EventResponse {
            needs_repaint: self.copier.tick(dt_ms),
            ..EventResponse::IGNORED
        }
    }
    fn animating(&self, _ctx: &UiContext<'_>) -> bool {
        self.copier.pending()
    }
}
model_widget!(ToolCall);
