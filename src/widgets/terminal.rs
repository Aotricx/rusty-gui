//! Interactive VT100/ANSI terminal widget backed by `crate::terminal`.
use crate::clipboard::{Clipboard, SystemClipboard};
use crate::font::{self, FontWeight};
use crate::input::CursorIcon;
use crate::terminal::{
    Cell, CursorStyle, Pty, TermColor, TerminalState, encode_key, grid::ordered,
};
use crate::theme_presets::data_color;
use crate::{
    AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, ImeEvent, Insets,
    Key, LayoutNode, Modifiers, MouseButton, Point, Rect, Semantics, Size, Theme, UiContext,
    Widget, WidgetId, WidgetRole,
};

const BLINK_MS: f32 = 530.;
type Pos = (usize, usize);

fn resolve(c: TermColor, default: Color, t: &Theme) -> Color {
    let p = &t.palette;
    match c {
        TermColor::Default => default,
        TermColor::Rgb(r, g, b) => Color::rgb(r, g, b),
        TermColor::Ansi(n) | TermColor::Indexed(n @ 0..=15) => {
            let color = match n % 8 {
                0 => p.neutral_scale.step(1),
                1 => p.danger,
                2 => p.success,
                3 => p.warning,
                4 => p.info,
                5 => data_color(t, 4),
                6 => data_color(t, 2),
                _ => p.text,
            };
            if n >= 8 {
                color.mix(p.text, 0.24)
            } else {
                color
            }
        }
        TermColor::Indexed(n @ 16..=231) => {
            let v = n - 16;
            let level = |i| if i == 0 { 0 } else { 55 + 40 * i };
            Color::rgb(level(v / 36), level((v / 6) % 6), level(v % 6))
        }
        TermColor::Indexed(n) => {
            let v = 8 + (n - 232) * 10;
            Color::rgb(v, v, v)
        }
    }
}

// Preserve the requested ink whenever possible. Search the shortest blend
// toward the higher-contrast endpoint, testing quantized colors.
fn readable(ink: Color, paper: Color) -> Color {
    if ink.contrast_ratio(paper) >= 4.5 {
        return ink;
    }
    let mut high = if Color::WHITE.contrast_ratio(paper) > Color::BLACK.contrast_ratio(paper) {
        Color::WHITE
    } else {
        Color::BLACK
    };
    let mut low = ink;
    for _ in 0..8 {
        let mid = high.mix(low, 0.5);
        if mid.contrast_ratio(paper) >= 4.5 {
            high = mid;
        } else {
            low = mid;
        }
    }
    high
}

/// Resolve ANSI/xterm/truecolor, inverse and faint attributes into an AA
/// foreground/background pair for this theme.
pub fn cell_colors(cell: &Cell, t: &Theme) -> (Color, Color) {
    let mut fg = resolve(cell.fg, t.palette.text, t);
    let mut bg = resolve(cell.bg, t.palette.surface_sunken, t);
    if cell.flags.inverse {
        std::mem::swap(&mut fg, &mut bg);
    }
    if cell.flags.dim {
        fg = fg.mix(bg, 0.35);
    }
    (readable(fg, bg), bg)
}

/// Terminal viewport with optional PTY. Without a PTY, collect encoded keyboard
/// input with [Self::take_input] and supply output with [Self::feed_bytes].
pub struct Terminal {
    id: WidgetId,
    state: TerminalState,
    pty: Option<Box<dyn Pty>>,
    clipboard: Box<dyn Clipboard>,
    input: Vec<u8>,
    error: Option<std::io::Error>,
    bounds: Rect,
    content: Rect,
    cell: Size,
    font_size: f32,
    offset: usize,
    wheel: f32,
    selection: Option<(Pos, Pos)>,
    drag: Option<Pos>,
    hovered: bool,
    disabled: bool,
    blink: f32,
}
impl Default for Terminal {
    fn default() -> Self {
        Self::new()
    }
}
impl Terminal {
    /// Blank 80×24 terminal. Layout adjusts the grid to the available space.
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            state: TerminalState::new(80, 24),
            pty: None,
            clipboard: Box::new(SystemClipboard::new()),
            input: Vec::new(),
            error: None,
            bounds: Rect::default(),
            content: Rect::default(),
            cell: Size::default(),
            font_size: 0.,
            offset: 0,
            wheel: 0.,
            selection: None,
            drag: None,
            hovered: false,
            disabled: false,
            blink: 0.,
        }
    }
    /// Attach an owned byte transport.
    pub fn with_pty(mut self, pty: impl Pty + 'static) -> Self {
        self.pty = Some(Box::new(pty));
        self.sync_size();
        self
    }

    fn sync_size(&mut self) {
        if let Some(pty) = &mut self.pty {
            if let Err(e) = pty.resize(self.state.cols(), self.state.rows()) {
                self.error = Some(e);
            }
        }
    }
    /// Override the system clipboard, for example for an isolated headless host.
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Box::new(clipboard);
        self
    }
    /// Current screen, modes and history.
    pub fn state(&self) -> &TerminalState {
        &self.state
    }
    /// Drain encoded keyboard input when operating without a transport.
    pub fn take_input(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.input)
    }
    /// Last transport write or resize error.
    pub fn take_error(&mut self) -> Option<std::io::Error> {
        self.error.take()
    }
    /// Whether a selection drag is active.
    pub fn is_pressed(&self) -> bool {
        self.drag.is_some()
    }
    /// Disable input while continuing to display process output.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        if disabled {
            self.drag = None;
            self.selection = None;
            self.hovered = false;
        }
    }
    /// Distance from the live screen, in rows.
    pub fn scroll_offset(&self) -> usize {
        self.offset
    }
    /// Current selection, including any rows in history.
    pub fn selected_text(&self) -> String {
        self.selection
            .map_or_else(String::new, |(a, b)| self.state.extract(a, b))
    }
    /// Logical bounds of a viewport cell after layout.
    pub fn cell_rect(&self, col: usize, row: usize) -> Rect {
        Rect::new(
            self.content.x + col as f32 * self.cell.width,
            self.content.y + row as f32 * self.cell.height,
            self.cell.width,
            self.cell.height,
        )
    }
    /// Feed output while keeping a scrolled viewport anchored to its content.
    pub fn feed_bytes(&mut self, bytes: &[u8]) {
        let old = self.state.scrolled;
        let alt = self.state.is_alternate();
        let history = self.state.scrollback_len();
        self.state.feed_bytes(bytes);
        let added = self.state.scrolled.wrapping_sub(old) as usize;
        let new = self.state.scrollback_len();
        if alt != self.state.is_alternate() || new < history {
            self.offset = 0;
            self.selection = None;
            self.drag = None;
        } else {
            if self.offset != 0 {
                self.offset = (self.offset + added).min(new);
            }
            let lost = (history + added).saturating_sub(new);
            if lost != 0 {
                let adjust = |(x, y): Pos| y.checked_sub(lost).map(|row| (x, row));
                self.selection = self
                    .selection
                    .and_then(|(a, b)| Some((adjust(a)?, adjust(b)?)));
                self.drag = self.drag.and_then(adjust);
            }
        }
    }
    fn hit(&self, p: Point) -> Pos {
        let x = ((p.x - self.content.x) / self.cell.width) as usize;
        let y = ((p.y - self.content.y) / self.cell.height) as usize;
        (
            x.min(self.state.cols() - 1),
            self.state.scrollback_len() - self.offset + y.min(self.state.rows() - 1),
        )
    }
    fn extend(&mut self, p: Point) {
        if let Some(a) = self.drag {
            let b = self.hit(p);
            self.selection = (a != b).then_some((a, b));
        }
    }
    fn send(&mut self, bytes: &[u8]) {
        self.selection = None;
        self.offset = 0;
        self.wheel = 0.;
        self.blink = 0.;
        if let Some(pty) = &mut self.pty {
            if let Err(e) = pty.write_all(bytes) {
                self.error = Some(e);
            }
        } else {
            self.input.extend_from_slice(bytes);
        }
    }

    fn key(&mut self, key: Key, m: Modifiers) -> bool {
        if let Key::Character(c) = key {
            if m.meta || m.ctrl {
                match c.to_ascii_lowercase() {
                    'c' if self.selection.is_some() => {
                        let _ = self.clipboard.write_text(&self.selected_text());
                        return true;
                    }
                    'v' => {
                        if let Ok(Some(text)) = self.clipboard.read_text() {
                            if self.state.bracketed_paste() {
                                // A pasted ESC must not terminate the paste early.
                                let text = text.replace(['\x1b', '\u{9b}'], "");
                                self.send(format!("\x1b[200~{text}\x1b[201~").as_bytes());
                            } else {
                                self.send(text.as_bytes());
                            }
                        }
                        return true;
                    }
                    _ => (),
                }
            }
            if !m.ctrl {
                return false;
            }
        }
        let history = self.state.scrollback_len();
        if m.shift {
            match key {
                Key::PageUp => self.offset = (self.offset + self.state.rows()).min(history),
                Key::PageDown => self.offset = self.offset.saturating_sub(self.state.rows()),
                Key::Home => self.offset = history,
                Key::End => self.offset = 0,
                Key::ArrowUp | Key::ArrowDown | Key::ArrowRight | Key::ArrowLeft => {
                    let (x, y) = self.state.cursor();
                    let start = (x, y + history - self.offset);
                    let (a, (x, y)) = self.selection.unwrap_or((start, start));
                    let b = match key {
                        Key::ArrowLeft => (x.saturating_sub(1), y),
                        Key::ArrowRight => ((x + 1).min(self.state.cols() - 1), y),
                        Key::ArrowUp => (x, y.saturating_sub(1)),
                        _ => (x, (y + 1).min(history + self.state.rows() - 1)),
                    };
                    self.offset = self.offset.clamp(
                        history.saturating_sub(b.1),
                        history + self.state.rows() - 1 - b.1,
                    );
                    self.selection = Some((a, b));
                }
                _ => return self.send_key(key, m),
            }
            return true;
        }
        self.send_key(key, m)
    }
    fn send_key(&mut self, key: Key, m: Modifiers) -> bool {
        if let Some(bytes) = encode_key(key, m) {
            self.send(&bytes);
            true
        } else {
            false
        }
    }

    fn interact(&mut self, event: &Event, focused: bool) -> EventResponse {
        let mut r = EventResponse::HANDLED_REPAINT;
        match event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if !self.bounds.contains(*pos) {
                    self.drag = None;
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                }
                self.drag = Some(self.hit(*pos));
                self.selection = None;
                self.blink = 0.;
                self.hovered = true;
                r.request_focus = true;
                r.cursor = Some(CursorIcon::Text);
            }
            Event::PointerMove(pos) => {
                let was = self.hovered;
                self.hovered = self.bounds.contains(*pos);
                self.extend(*pos);
                r.handled = self.is_pressed();
                r.needs_repaint = r.handled || was != self.hovered;
                r.cursor = self.hovered.then_some(CursorIcon::Text);
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.is_pressed() => {
                self.extend(*pos);
                self.drag = None;
                self.hovered = self.bounds.contains(*pos);
                r.cursor = self.hovered.then_some(CursorIcon::Text);
            }
            Event::Scroll { pos, delta_y, .. } if self.bounds.contains(*pos) => {
                self.wheel -= delta_y / self.cell.height;
                let lines = self.wheel.trunc() as isize;
                self.wheel -= lines as f32;
                self.offset = self
                    .offset
                    .saturating_add_signed(lines)
                    .min(self.state.scrollback_len());
                self.extend(*pos);
            }
            Event::KeyDown { key: Key::Tab, .. } if !focused => r.request_focus = true,
            Event::KeyDown { key, modifiers } if focused => {
                if !self.key(*key, *modifiers) {
                    return EventResponse::IGNORED;
                }
            }
            Event::TextInput(text) | Event::Ime(ImeEvent::Commit { text, .. }) if focused => {
                self.send(text.as_bytes())
            }
            Event::FocusLost => {
                self.hovered = false;
                self.drag = None;
                self.blink = 0.;
            }
            Event::FocusGained => self.blink = 0.,
            _ => return EventResponse::IGNORED,
        }
        r
    }

    fn paint_grid(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let top = self.state.scrollback_len() - self.offset;
        let show_cursor = ctx.is_focused(self.id)
            && !self.disabled
            && self.offset == 0
            && self.state.cursor_visible()
            && (t.motion.reduced || self.blink < BLINK_MS);
        let range = self.selection.map(|(a, b)| ordered(a, b));
        let stroke = t.focus_width;
        c.push_clip(self.content);
        for y in 0..self.state.rows() {
            let row = top + y;
            let line = self.state.line(row);
            for (x, cell) in line.iter().take(self.state.cols()).enumerate() {
                let cursor = show_cursor && self.state.cursor() == (x, y);
                let selected = range
                    .is_some_and(|((ax, ay), (bx, by))| ((ay, ax)..=(by, bx)).contains(&(row, x)));
                if !cursor
                    && !selected
                    && cell.ch == ' '
                    && !cell.flags.inverse
                    && !cell.flags.underline
                    && cell.bg == TermColor::Default
                {
                    continue;
                }
                // Snap shared edges, never the advance: fractional adjacent
                // fills would otherwise each blend against the surface.
                let logical = self.cell_rect(x, y);
                let snap = |v: f32| (v * ctx.scale_factor).round() / ctx.scale_factor;
                let left = snap(logical.x);
                let upper = snap(logical.y);
                let rect = Rect::new(
                    left,
                    upper,
                    snap(logical.right()) - left,
                    snap(logical.bottom()) - upper,
                );
                let (mut ink, mut paper) = cell_colors(cell, t);
                if selected {
                    paper = p.accent;
                    ink = readable(p.accent_text, paper);
                }
                if cursor && self.state.cursor_style() == CursorStyle::Block {
                    std::mem::swap(&mut ink, &mut paper);
                }
                if paper != p.surface_sunken {
                    c.fill_rect(rect, paper);
                }
                if cell.ch != ' ' {
                    let weight = if cell.flags.bold {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Regular
                    };
                    let mut buf = [0; 4];
                    let text = cell.ch.encode_utf8(&mut buf);
                    let size = font::measure_text(text, self.font_size, weight);
                    let origin = Point::new(
                        logical.center().x - size.width / 2.,
                        logical.center().y - size.height / 2.,
                    );
                    c.draw_text(text, origin, self.font_size, weight, ink);
                }
                if cell.flags.underline
                    || (cursor && self.state.cursor_style() == CursorStyle::Underline)
                {
                    c.fill_rect(
                        Rect::new(rect.x, rect.bottom() - stroke, rect.width, stroke),
                        ink,
                    );
                }
                if cursor && self.state.cursor_style() == CursorStyle::Bar {
                    c.fill_rect(Rect::new(rect.x, rect.y, stroke, rect.height), ink);
                }
            }
        }
        c.pop_clip();
        let history = self.state.scrollback_len();
        if history > 0 {
            let h = self.content.height;
            let thumb = (h * self.state.rows() as f32 / (history + self.state.rows()) as f32)
                .max(t.control_heights.xs)
                .min(h);
            let y = self.content.y + (h - thumb) * (1. - self.offset as f32 / history as f32);
            let w = t.spacing.s1;
            c.fill_rounded_rect(
                Rect::new(self.content.right() + w, y, w, thumb),
                CornerRadii::all(t.radii.pill),
                p.muted,
            );
        }
    }
}

impl Widget for Terminal {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        let size = font::measure_text("M", super::copy_size(ctx), FontWeight::Regular);
        let pad = ctx.theme.spacing.s4 * 2.;
        constraints.constrain(Size::new(size.width * 80. + pad, size.height * 24. + pad))
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let padding = Insets::all(t.spacing.s4);
        self.bounds = bounds;
        self.content = bounds.inset(padding);
        self.font_size = super::copy_size(ctx);
        self.cell = font::measure_text("M", self.font_size, FontWeight::Regular);
        let cols = ((self.content.width / self.cell.width) as usize).max(1);
        let rows = ((self.content.height / self.cell.height) as usize).max(1);
        if (cols, rows) != (self.state.cols(), self.state.rows()) {
            self.selection = None;
            self.drag = None;
            self.state.resize(cols, rows);
            self.sync_size();
        }
        let screen = (0..self.state.rows())
            .map(|row| self.state.line_text(row).trim_end().to_owned())
            .collect::<Vec<_>>()
            .join("\n");
        LayoutNode::new(self.id, "Terminal", WidgetRole::Control, bounds)
            .with_semantics(
                Semantics::new(AccessRole::Terminal)
                    .named("Terminal")
                    .with_text_value(screen.trim_end().to_owned())
                    .disabled(self.disabled),
            )
            .with_padding(padding)
            .with_content_bounds(self.content)
            .with_interactive(!self.disabled)
            .with_contrast(t.palette.text, t.palette.surface_sunken, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let radii = CornerRadii::all(t.radii.md);
        let active = ctx.is_focused(self.id) && !self.disabled;
        let keyboard = active && ctx.is_focus_visible(self.id);
        if keyboard {
            c.draw_focus_ring(self.bounds, radii, t.focus_width, t.focus_offset, p.focus);
        }
        let (border, width) = if self.disabled {
            (p.border_subtle, t.border_width())
        } else if active && !keyboard {
            (p.focus, t.input_border_width())
        } else {
            (p.control_border(self.hovered), t.border_width())
        };
        c.fill_rounded_rect(self.bounds, radii, p.surface_sunken);
        c.stroke_rounded_rect(self.bounds, radii, width, border);
        self.paint_grid(c, ctx);
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if !ctx.is_focused(self.id) || self.disabled {
            return None;
        }
        // Terminal input is a byte stream. Keep the keyboard available in
        // scrollback and when a terminal application hides the cursor.
        let (x, y) = self.state.cursor();
        let row = y
            .saturating_add(self.offset)
            .min(self.state.rows().saturating_sub(1));
        self.cell_rect(x, row).intersection(&self.content)
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let focused = ctx.is_focused(self.id);
        let mut r = if self.disabled {
            EventResponse::IGNORED
        } else {
            self.interact(event, focused)
        };
        if let Some(pty) = &mut self.pty {
            r.request_tick = pty.needs_poll();
            let bytes = pty.try_read();
            if !bytes.is_empty() {
                self.feed_bytes(&bytes);
                r.needs_repaint = true;
            }
        }
        if (focused || r.request_focus)
            && !r.release_focus
            && !self.disabled
            && !ctx.theme.motion.reduced
            && self.state.cursor_visible()
            && self.offset == 0
            && !matches!(event, Event::FocusLost)
        {
            r.request_tick = true;
            if let Event::Tick { dt_ms } = event {
                let old = self.blink < BLINK_MS;
                self.blink = (self.blink + dt_ms) % (BLINK_MS * 2.);
                r.needs_repaint |= old != (self.blink < BLINK_MS);
            }
        }
        r
    }
}
