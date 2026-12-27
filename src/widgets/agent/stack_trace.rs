//! Parsed error stack trace with collapsible internal frames and file:line actions.
use super::kit::{Copier, RowList, StopLook, chevron, command, focus_ring, panel, row_focus};
use crate::clipboard::Clipboard;
use crate::{
    AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size, Theme,
    UiContext, Widget, WidgetId, WidgetRole, font,
    widgets::{IconName, draw_icon, label},
};

/// Node indices of the controls count down from the top, clear of any row index.
const MESSAGE_NODE: u32 = u32::MAX;
const COPY_NODE: u32 = u32::MAX - 1;

/// One call site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackFrame {
    /// Function or method name.
    pub function: String,
    /// Source file path.
    pub file: String,
    /// One-based line.
    pub line: Option<u32>,
    /// One-based column.
    pub column: Option<u32>,
    /// Framework, runtime or standard-library code that is collapsed by default.
    pub internal: bool,
}
impl StackFrame {
    /// Creates a frame; library and runtime paths are classified as internal automatically.
    #[must_use]
    pub fn new(
        function: impl Into<String>,
        file: impl Into<String>,
        line: Option<u32>,
        column: Option<u32>,
    ) -> Self {
        let function = function.into();
        let file = file.into();
        let internal = is_internal(&function, &file);
        Self {
            function,
            file,
            line,
            column,
            internal,
        }
    }
    /// Overrides the internal classification.
    #[must_use]
    pub fn with_internal(mut self, internal: bool) -> Self {
        self.internal = internal;
        self
    }
    /// `file:line:column` text, omitting unknown parts.
    #[must_use]
    pub fn location(&self) -> String {
        let mut s = self.file.clone();
        if let Some(l) = self.line {
            s.push_str(&format!(":{l}"));
            if let Some(c) = self.column {
                s.push_str(&format!(":{c}"));
            }
        }
        s
    }
}
fn is_internal(function: &str, file: &str) -> bool {
    const FILES: [&str; 6] = [
        "node_modules",
        "node:internal",
        "/rustc/",
        ".cargo/registry",
        "site-packages",
        "<frozen",
    ];
    FILES.iter().any(|p| file.contains(p))
        || ["std::", "core::", "alloc::"]
            .iter()
            .any(|p| function.starts_with(p))
}
fn split_location(text: &str) -> (String, Option<u32>, Option<u32>) {
    let mut parts: Vec<&str> = text.rsplitn(3, ':').collect();
    parts.reverse();
    let num = |s: &str| s.parse::<u32>().ok();
    match parts.as_slice() {
        [file, line, col] if num(line).is_some() && num(col).is_some() => {
            ((*file).to_owned(), num(line), num(col))
        }
        [a, b, line] if num(line).is_some() && num(b).is_none() => {
            (format!("{a}:{b}"), num(line), None)
        }
        [_, file_tail, line] if num(line).is_some() => (file_tail.to_string(), num(line), None),
        _ => (text.to_owned(), None, None),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Frame(usize),
    Summary(usize),
    Hide,
}

/// A stack trace with an error header, frames and copy support.
#[derive(Debug)]
pub struct StackTrace {
    id: WidgetId,
    error: String,
    message: String,
    frames: Vec<StackFrame>,
    show_internal: bool,
    rows: Vec<Row>,
    /// 0 is the copy button; `n > 0` is row `n - 1`.
    cursor: usize,
    hover: Option<usize>,
    pressed: Option<usize>,
    list: RowList,
    bounds: Rect,
    copy_rect: Rect,
    copier: Copier,
    opened: Option<StackFrame>,
}
impl StackTrace {
    /// Creates a trace from an error name, message and frames.
    #[must_use]
    pub fn new(
        error: impl Into<String>,
        message: impl Into<String>,
        frames: Vec<StackFrame>,
    ) -> Self {
        Self {
            id: WidgetId::next(),
            error: error.into(),
            message: message.into(),
            rows: Self::rows_for(&frames, false),
            frames,
            show_internal: false,
            cursor: 1,
            hover: None,
            pressed: None,
            list: RowList::default(),
            bounds: Rect::ZERO,
            copy_rect: Rect::ZERO,
            copier: Copier::new(),
            opened: None,
        }
    }
    /// Parses JavaScript (`at fn (file:1:2)`), Python (`File "x", line N, in fn`) and Rust
    /// backtrace (`N: path::fn` + `at file:line:col`) traces.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut lines = text
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.trim().is_empty());
        let head = lines.next().unwrap_or_default().trim();
        let (error, message) = match head.split_once(": ") {
            Some((e, m)) if !e.contains(' ') => (e.to_owned(), m.to_owned()),
            _ => ("Error".to_owned(), head.to_owned()),
        };
        let mut frames: Vec<StackFrame> = Vec::new();
        let mut pending: Option<String> = None;
        for line in lines {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("at ") {
                if let Some(func) = pending.take() {
                    let (file, l, c) = split_location(rest);
                    frames.push(StackFrame::new(func, file, l, c));
                } else if let Some((func, loc)) = rest.split_once(" (") {
                    let (file, l, c) = split_location(loc.trim_end_matches(')'));
                    frames.push(StackFrame::new(func, file, l, c));
                } else {
                    let (file, l, c) = split_location(rest);
                    frames.push(StackFrame::new("<anonymous>", file, l, c));
                }
            } else if let Some(rest) = t.strip_prefix("File \"") {
                if let Some((file, tail)) = rest.split_once("\", line ") {
                    let (num, func) = tail.split_once(", in ").unwrap_or((tail, "<module>"));
                    frames.push(StackFrame::new(func, file, num.trim().parse().ok(), None));
                }
            } else if let Some((idx, func)) = t.split_once(": ") {
                if idx.chars().all(|c| c.is_ascii_digit()) && !idx.is_empty() {
                    pending = Some(func.to_owned());
                }
            }
        }
        Self::new(error, message, frames)
    }
    /// Uses an application-supplied clipboard.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.copier.set(clipboard);
        self
    }
    /// Starts with internal frames expanded.
    #[must_use]
    pub fn with_internal_shown(mut self, shown: bool) -> Self {
        self.set_internal(shown);
        self
    }
    /// Error type, e.g. `TypeError`.
    #[must_use]
    pub fn error(&self) -> &str {
        &self.error
    }
    /// Error message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
    /// All frames, including collapsed internal ones.
    #[must_use]
    pub fn frames(&self) -> &[StackFrame] {
        &self.frames
    }
    /// Whether internal frames are currently shown.
    #[must_use]
    pub fn internal_shown(&self) -> bool {
        self.show_internal
    }
    /// Number of visible list rows (frames, summaries, and the hide control).
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }
    /// Plain-text rendering used by Copy.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = format!("{}: {}", self.error, self.message);
        for f in &self.frames {
            out.push_str(&format!("\n    at {} ({})", f.function, f.location()));
        }
        out
    }
    /// Whether the last copy is still being confirmed.
    #[must_use]
    pub fn copied(&self) -> bool {
        self.copier.copied()
    }
    /// Hit rectangle of the Copy command after layout.
    #[must_use]
    pub fn copy_bounds(&self) -> Rect {
        self.copy_rect
    }
    /// Takes the frame whose `file:line` link was activated.
    pub fn take_open_request(&mut self) -> Option<StackFrame> {
        self.opened.take()
    }
    fn set_internal(&mut self, shown: bool) {
        if self.show_internal != shown {
            self.show_internal = shown;
            self.rows = Self::rows_for(&self.frames, shown);
        }
    }
    fn rows_for(frames: &[StackFrame], show_internal: bool) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut run = 0;
        for (i, f) in frames.iter().enumerate() {
            if f.internal && !show_internal {
                run += 1;
                continue;
            }
            if run > 0 {
                rows.push(Row::Summary(run));
                run = 0;
            }
            rows.push(Row::Frame(i));
        }
        if run > 0 {
            rows.push(Row::Summary(run));
        }
        if show_internal && frames.iter().any(|f| f.internal) {
            rows.push(Row::Hide);
        }
        rows
    }
    fn header_h(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height() * 2. + ctx.theme.spacing.s2 * 2.
    }
    fn body(&self, ctx: &UiContext<'_>) -> Rect {
        let s = ctx.theme.spacing;
        let r = self.bounds.inset(Insets::all(s.s1));
        Rect::new(
            r.x,
            r.y + Self::header_h(ctx),
            r.width,
            (r.height - Self::header_h(ctx)).max(0.),
        )
    }
    fn activate_row(&mut self, row: Row) {
        match row {
            Row::Frame(i) => self.opened = self.frames.get(i).cloned(),
            Row::Summary(_) => self.set_internal(true),
            Row::Hide => self.set_internal(false),
        }
    }
    fn activate_cursor(&mut self) {
        if self.cursor == 0 {
            let text = self.to_text();
            self.copier.copy(&text);
        } else if let Some(row) = self.rows.get(self.cursor - 1).copied() {
            self.activate_row(row);
            self.cursor = self.cursor.min(self.rows.len());
            if self.cursor == 0 {
                self.cursor = 1;
            }
        }
    }
    fn row_text(&self, row: Row) -> String {
        match row {
            Row::Frame(i) => {
                let f = &self.frames[i];
                format!("{} at {}", f.function, f.location())
            }
            Row::Summary(n) => format!(
                "Show {n} internal {}",
                if n == 1 { "frame" } else { "frames" }
            ),
            Row::Hide => "Hide internal frames".to_owned(),
        }
    }
    fn hit(&self, p: Point, ctx: &UiContext<'_>) -> Option<usize> {
        if self.copy_rect.contains_half_open(p) {
            return Some(0);
        }
        let n = self.rows.len();
        self.list.hit(p, n, ctx.control_height()).map(|i| i + 1)
    }
    fn row_fill(&self, cursor: usize, t: &Theme) -> crate::Color {
        let p = &t.palette;
        if self.pressed == Some(cursor) && self.hover == Some(cursor) {
            p.press
        } else if self.hover == Some(cursor) {
            p.hover
        } else {
            p.surface
        }
    }
    fn reveal(&mut self, ctx: &UiContext<'_>) {
        if self.cursor > 0 {
            let n = self.rows.len();
            self.list.reveal(self.cursor - 1, n, ctx.control_height());
        }
    }
    fn draw_row(
        &self,
        c: &mut Canvas<'_>,
        i: usize,
        radii: CornerRadii,
        ctx: &UiContext<'_>,
        row: Row,
    ) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.list.row(i, ctx.control_height());
        let cur = i + 1;
        let fill = self.row_fill(cur, t);
        if fill != p.surface {
            c.fill_rounded_rect(r, radii, fill);
        }
        if self.cursor == cur && ctx.is_focus_visible(self.id) {
            row_focus(c, r, radii, t);
        }
        let size = t.type_scale.copy;
        match row {
            Row::Frame(idx) => {
                let f = &self.frames[idx];
                let ink = if f.internal { p.muted } else { p.text };
                let loc = f.location();
                let loc_w = font::measure_text(&loc, t.type_scale.label, FontWeight::Medium)
                    .width
                    .min(r.width * 0.55);
                let loc_r = Rect::new(r.right() - s.s3 - loc_w, r.y, loc_w, r.height);
                let name_r = Rect::new(
                    r.x + s.s3,
                    r.y,
                    (loc_r.x - r.x - s.s3 - s.s2).max(0.),
                    r.height,
                );
                label(c, name_r, &f.function, size, ink, false);
                label(c, loc_r, &loc, t.type_scale.label, p.muted, false);
                // Underline marks the location as an action without relying on color.
                let w = font::measure_text(&loc, t.type_scale.label, FontWeight::Medium)
                    .width
                    .min(loc_w);
                let y = r.center().y + t.type_scale.label * 0.5 + s.s0_5;
                c.draw_line(
                    Point::new(loc_r.x, y),
                    Point::new(loc_r.x + w, y),
                    t.focus_width * 0.5,
                    p.muted,
                );
            }
            Row::Summary(_) | Row::Hide => {
                let open = matches!(row, Row::Hide);
                chevron(c, Point::new(r.x + s.s4, r.center().y), open, p.muted, t);
                label(
                    c,
                    Rect::new(r.x + s.s8, r.y, r.width - s.s8 - s.s2, r.height),
                    &self.row_text(row),
                    t.type_scale.label,
                    p.muted,
                    false,
                );
            }
        }
    }
}
impl Widget for StackTrace {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        c.constrain(Size::new(
            s.s8 * 14.,
            Self::header_h(ctx)
                + RowList::height(
                    self.rows.len(),
                    ctx.control_height(),
                    super::chat_kit::gap(ctx),
                )
                + s.s2,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let ch = ctx.control_height();
        self.list.gap = super::chat_kit::gap(ctx);
        self.list.bounds = self.body(ctx);
        let rows = &self.rows;
        self.list.clamp(rows.len(), ch);
        self.cursor = self.cursor.min(rows.len());
        let inner = r.inset(Insets::all(s.s1));
        let cw = s.s8 * 3.;
        self.copy_rect = Rect::new(inner.right() - s.s3 - cw, inner.y + s.s2, cw, ch);
        let p = &t.palette;
        let mut node = LayoutNode::new(self.id, "StackTrace", WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::List)
                    .named(format!("Stack trace: {}", self.error))
                    .described(self.message.clone()),
            )
            .with_clip_policy(crate::ClipPolicy::ScrollViewport)
            .with_contrast(p.text, p.surface, false);
        let head = Rect::new(
            inner.x + s.s3,
            inner.y + s.s2 + ch,
            (inner.width - s.s6).max(0.),
            ch,
        );
        node.children.push(
            LayoutNode::new(
                self.id.derived(MESSAGE_NODE),
                self.message.clone(),
                WidgetRole::Text,
                head,
            )
            .with_contrast(p.text, p.surface, false),
        );
        node.children.push(
            LayoutNode::new(
                self.id.derived(COPY_NODE),
                "Copy stack trace",
                WidgetRole::Control,
                self.copy_rect,
            )
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named("Copy stack trace")
                    .with_actions(&[AccessActionKind::Press, AccessActionKind::Focus]),
            )
            .with_contrast(
                p.text,
                StopLook {
                    hover: self.hover == Some(0),
                    pressed: self.pressed == Some(0),
                    ..StopLook::default()
                }
                .fill(t),
                false,
            ),
        );
        for i in self.list.range(rows.len(), ch) {
            let role = if matches!(rows[i], Row::Frame(_)) {
                AccessRole::Link
            } else {
                AccessRole::Button
            };
            let mut sem = Semantics::new(role).named(self.row_text(rows[i]));
            if !matches!(rows[i], Row::Frame(_)) {
                sem = sem.expanded(matches!(rows[i], Row::Hide));
            }
            node.children.push(
                LayoutNode::new(
                    self.id.derived(i as u32),
                    self.row_text(rows[i]),
                    WidgetRole::Control,
                    self.list.row(i, ch),
                )
                .with_semantics(sem)
                .with_contrast(p.text, self.row_fill(i + 1, t), false),
            );
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let ch = ctx.control_height();
        focus_ring(c, self.bounds, t.radii.lg, ctx, self.id);
        let inner_radii = panel(c, self.bounds, t);
        let inner = self.bounds.inset(Insets::all(s.s1));
        let title = Rect::new(
            inner.x + s.s3,
            inner.y + s.s2,
            self.copy_rect.x - inner.x - s.s6,
            ch,
        );
        let icon_d = s.s4;
        draw_icon(
            c,
            Rect::new(title.x, title.center().y - icon_d * 0.5, icon_d, icon_d),
            IconName::AlertCircle,
            t.focus_width * 0.75,
            p.danger,
        );
        label(
            c,
            Rect::new(
                title.x + icon_d + s.s2,
                title.y,
                title.width - icon_d - s.s2,
                ch,
            ),
            &self.error,
            t.type_scale.copy_lg,
            p.text,
            false,
        );
        label(
            c,
            Rect::new(inner.x + s.s3, title.bottom(), inner.width - s.s6, ch),
            &self.message,
            t.type_scale.copy,
            p.text,
            false,
        );
        command(
            c,
            self.copy_rect,
            Some(if self.copier.copied() {
                IconName::Check
            } else if self.copier.failed() {
                IconName::Warning
            } else {
                IconName::Copy
            }),
            if self.copier.copied() {
                "Copied"
            } else if self.copier.failed() {
                "Copy failed"
            } else {
                "Copy"
            },
            StopLook {
                hover: self.hover == Some(0),
                pressed: self.pressed == Some(0),
                focus: self.cursor == 0 && ctx.is_focus_visible(self.id),
                active: self.copier.copied(),
            },
            ctx,
        );
        let sep_y = self.list.bounds.y - s.s1;
        c.draw_line(
            Point::new(inner.x, sep_y),
            Point::new(inner.right(), sep_y),
            t.focus_width * 0.5,
            p.border_subtle,
        );
        let rows = &self.rows;
        c.push_clip(self.list.bounds);
        for i in self.list.range(rows.len(), ch) {
            self.draw_row(c, i, inner_radii, ctx, rows[i]);
        }
        c.pop_clip();
        self.list.thumb(c, rows.len(), ch, t);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let old = self.hover;
        let ch = ctx.control_height();
        match e {
            Event::PointerMove(pos) => self.hover = self.hit(*pos, ctx),
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos, ctx);
                self.pressed = self.hover;
                if let Some(i) = self.hover {
                    self.cursor = i;
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos, ctx);
                if let Some(i) = self.pressed.take() {
                    if self.hover == Some(i) {
                        self.cursor = i;
                        self.activate_cursor();
                    }
                    return EventResponse {
                        request_tick: self.copier.pending(),
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
            Event::Scroll { pos, delta_y, .. } if self.list.bounds.contains(*pos) => {
                let n = self.rows.len();
                if self.list.scroll_by(*delta_y, n, ch) {
                    self.hover = self.hit(*pos, ctx);
                    return EventResponse::HANDLED_REPAINT;
                }
                return EventResponse::IGNORED;
            }
            Event::Tick { dt_ms } => {
                let repaint = self.copier.tick(*dt_ms);
                return EventResponse {
                    needs_repaint: repaint,
                    request_tick: self.copier.pending(),
                    ..EventResponse::IGNORED
                };
            }
            Event::FocusLost => {
                self.pressed = None;
                self.hover = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let last = self.rows.len();
                match key {
                    Key::ArrowDown => self.cursor = (self.cursor + 1).min(last),
                    Key::ArrowUp => self.cursor = self.cursor.saturating_sub(1),
                    Key::Home => self.cursor = 0,
                    Key::End => self.cursor = last,
                    Key::Enter | Key::Character(' ') => {
                        self.activate_cursor();
                        self.pressed = None;
                        self.reveal(ctx);
                        return EventResponse {
                            request_tick: self.copier.pending(),
                            ..EventResponse::HANDLED_REPAINT
                        };
                    }
                    _ => return EventResponse::IGNORED,
                }
                self.pressed = None;
                self.reveal(ctx);
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        EventResponse {
            needs_repaint: old != self.hover,
            ..EventResponse::IGNORED
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let n = self.rows.len();
        let cursor = if target == self.id.derived(COPY_NODE) {
            Some(0)
        } else {
            (0..n)
                .find(|&i| self.id.derived(i as u32) == target)
                .map(|i| i + 1)
        };
        let Some(cursor) = cursor else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        };
        self.cursor = cursor;
        match action {
            crate::AccessAction::Press => {
                self.activate_cursor();
                EventResponse {
                    request_tick: self.copier.pending(),
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            crate::AccessAction::Focus => EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            },
            _ => EventResponse::IGNORED,
        }
    }
}
