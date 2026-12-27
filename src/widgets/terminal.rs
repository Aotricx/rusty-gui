//! Interactive terminal widget backed by `crate::terminal`: selection, search, links, mouse
//! reporting, IME, scrollback and damage-driven repainting.
use super::blink::Blink;
use crate::clipboard::{Clipboard, SystemClipboard};
use crate::error::ClipboardError;
use crate::font::{self, FontRole, FontStyle, FontWeight};
use crate::input::{CursorIcon, StillPress};
use crate::platform::portable::{InputSource, input_source, without_gesture};
use crate::terminal::grid::clamp_size;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use crate::terminal::{
    Cell, ClipboardAccess, CursorStyle, Link, Match, MouseMode, MouseReport, Pty, Selection,
    SelectionKind, Snapshot, TermColor, TermEvent, TerminalState,
};
use crate::theme_presets::data_color;
use crate::{
    AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, ImeEvent, Insets,
    Key, LayoutNode, Modifiers, MouseButton, Point, Rect, Semantics, Size, Theme, UiContext,
    Widget, WidgetId, WidgetRole,
};

/// Seamless box-drawing and block-element painting shared with custom terminal renderers.
pub mod boxdraw;
mod order;
use order::RowOrder;

/// Output bytes consumed per event, bounding the time one frame spends parsing.
const READ_BUDGET: usize = 1 << 20;
/// Encoded input held for a host without a transport until it calls [`Terminal::take_input`].
const MAX_UNREAD_INPUT: usize = 8 << 20;
/// Link activations held until the host takes them.
const MAX_ACTIVATIONS: usize = 64;
type Pos = (usize, usize);

fn base_color(c: TermColor, default: Color, t: &Theme) -> Color {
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

/// The theme's 16 ANSI colors as the terminal paints them (black…white, then bright).
#[must_use]
pub fn ansi_palette(t: &Theme) -> [Color; 16] {
    std::array::from_fn(|i| base_color(TermColor::Ansi(i as u8), t.palette.text, t))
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

fn colors(cell: &Cell, t: &Theme, state: Option<&TerminalState>, reverse: bool) -> (Color, Color) {
    let over = |c: TermColor| match (c, state) {
        (TermColor::Ansi(n) | TermColor::Indexed(n), Some(s)) => s
            .palette_override(n)
            .map_or(c, |(r, g, b)| TermColor::Rgb(r, g, b)),
        _ => c,
    };
    let mut fg = base_color(over(cell.fg), t.palette.text, t);
    let mut bg = base_color(over(cell.bg), t.palette.surface_sunken, t);
    if cell.flags.inverse != reverse {
        std::mem::swap(&mut fg, &mut bg);
    }
    if cell.flags.dim {
        fg = fg.mix(bg, 0.35);
    }
    if cell.flags.hidden {
        fg = bg;
        return (fg, bg);
    }
    (readable(fg, bg), bg)
}

/// Resolve ANSI/xterm/truecolor, inverse and faint attributes into an AA
/// foreground/background pair for this theme.
pub fn cell_colors(cell: &Cell, t: &Theme) -> (Color, Color) {
    colors(cell, t, None, false)
}

fn srgb(c: Color) -> (u8, u8, u8) {
    (c.r, c.g, c.b)
}

/// The shell receiving file paths at the prompt. Defaults to PowerShell on
/// Windows and POSIX elsewhere. Choose the remote shell for a remote session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerminalShell {
    /// A POSIX-style shell such as sh or bash.
    #[cfg_attr(not(windows), default)]
    Posix,
    /// PowerShell on any platform.
    #[cfg_attr(windows, default)]
    PowerShell,
    /// The interactive Windows command prompt.
    Cmd,
}

impl TerminalShell {
    /// Format a file selection for a prompt, leaving a space after each argument.
    /// Use the same string with [Terminal::paste] for a file drop as the terminal
    /// uses for a clipboard paste. No command is submitted.
    ///
    /// Returns `None` for an empty selection, an empty or non-Unicode path,
    /// control characters, or a double quote in a cmd path. In cmd, environment
    /// references such as `%TEMP%` can still expand inside double quotes.
    #[must_use]
    pub fn quote_paths(self, paths: &[impl AsRef<Path>]) -> Option<String> {
        let mut text = String::new();
        for path in paths {
            let path = path.as_ref().to_str()?;
            if path.is_empty() || path.chars().any(char::is_control) {
                return None;
            }
            let plain = |c: char| c.is_alphanumeric() || "/._-+@%:,=".contains(c);
            // Literal PowerShell strings protect dollars and backticks. The
            // parser recognises typographic quotes as delimiters too.
            let (delimiter, escapes): (&str, &[(char, &str)]) = match self {
                Self::Posix if path.chars().all(plain) => ("", &[]),
                Self::Posix => ("'", &[('\'', r"'\''")]),
                Self::PowerShell if path.contains(['$', '`', '"', '“', '”', '„', '‟']) => (
                    "'",
                    &[
                        ('\'', "''"),
                        ('‘', "‘‘"),
                        ('’', "’’"),
                        ('‚', "‚‚"),
                        ('‛', "‛‛"),
                    ],
                ),
                Self::Cmd if path.contains('"') => return None,
                Self::PowerShell | Self::Cmd => ("\"", &[]),
            };
            text.push_str(delimiter);
            for ch in path.chars() {
                if let Some((_, replacement)) = escapes.iter().find(|(c, _)| *c == ch) {
                    text.push_str(replacement);
                } else {
                    text.push(ch);
                }
            }
            text.push_str(delimiter);
            text.push(' ');
        }
        (!text.is_empty()).then_some(text)
    }
}

/// Terminal viewport with optional PTY. Without a PTY, collect encoded keyboard
/// input with [Self::take_input] and supply output with [Self::feed_bytes].
pub struct Terminal {
    id: WidgetId,
    state: TerminalState,
    pty: Option<Box<dyn Pty>>,
    clipboard: Box<dyn Clipboard>,
    shell: TerminalShell,
    input: Vec<u8>,
    error: Option<std::io::Error>,
    bounds: Rect,
    content: Rect,
    cell: Size,
    font_size: f32,
    /// How large the person made the text, 1 for the size of other text.
    zoom: f32,
    offset: usize,
    wheel: f32,
    selection: Option<Selection>,
    drag: Option<Selection>,
    still: StillPress,
    drag_scroll: isize,
    hovered: bool,
    disabled: bool,
    blink: Blink,
    search: Option<Search>,
    preedit: Option<String>,
    hover_link: Option<Link>,
    /// The viewport cell and absolute row `hover_link` was looked up at.
    hover_at: Option<(Pos, usize)>,
    /// How many times the whole scrollback was searched.
    #[cfg(test)]
    searches: usize,
    activations: Vec<Link>,
    events: Vec<TermEvent>,
    button: Option<u8>,
    last_cell: Option<Pos>,
    /// The monospace family keeps every ASCII advance equal, so runs may be drawn at once.
    fixed_pitch: bool,
    advances: RefCell<Advances>,
}

/// Glyph advances for fonts that are not fixed-pitch, so each cell can center its glyph.
#[derive(Default)]
struct Advances {
    key: (u64, u32),
    widths: HashMap<(char, bool), f32>,
}

struct Search {
    query: String,
    case_sensitive: bool,
    matches: Vec<Match>,
    current: Option<usize>,
    /// Rows evicted from the scrollback since `matches` was found.
    lost: usize,
}

/// The matches touching absolute row `row`. `matches` are in reading order and apart.
fn row_matches(matches: &[Match], row: usize) -> &[Match] {
    let from = matches.partition_point(|m| m.end.1 < row);
    let to = from + matches[from..].partition_point(|m| m.start.1 <= row);
    &matches[from..to]
}

/// Whether one of the ordered `matches` covers the cell, by binary search.
fn in_matches(matches: &[Match], col: usize, row: usize) -> bool {
    let i = matches.partition_point(|m| (m.end.1, m.end.0) < (row, col));
    matches.get(i).is_some_and(|m| m.contains(col, row))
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
            shell: TerminalShell::default(),
            input: Vec::new(),
            error: None,
            bounds: Rect::default(),
            content: Rect::default(),
            cell: Size::default(),
            font_size: 0.,
            zoom: 1.,
            offset: 0,
            wheel: 0.,
            selection: None,
            drag: None,
            still: StillPress::default(),
            drag_scroll: 0,
            hovered: false,
            disabled: false,
            blink: Blink::default(),
            search: None,
            preedit: None,
            hover_link: None,
            hover_at: None,
            #[cfg(test)]
            searches: 0,
            activations: Vec::new(),
            events: Vec::new(),
            button: None,
            last_cell: None,
            fixed_pitch: true,
            advances: RefCell::new(Advances::default()),
        }
    }
    /// How large the text is, 1 for the size of other text.
    #[must_use]
    pub fn text_scale(&self) -> f32 {
        self.zoom
    }
    /// Makes the text larger or smaller, so that fewer or more columns fit. Two fingers do the same
    /// on a phone or a trackpad. It stays between a half and three times the size of other text.
    pub fn set_text_scale(&mut self, scale: f32) {
        if scale.is_finite() {
            self.zoom = scale.clamp(0.5, 3.);
        }
    }
    /// Attach an owned byte transport.
    pub fn with_pty(mut self, pty: impl Pty + 'static) -> Self {
        self.pty = Some(Box::new(pty));
        self.state.set_windows_console(cfg!(windows));
        self.sync_size();
        self
    }
    /// Choose how to quote pasted file paths for this session.
    pub fn with_shell(mut self, shell: TerminalShell) -> Self {
        self.set_shell(shell);
        self
    }
    /// Change the quoting rules when the session switches shells.
    pub fn set_shell(&mut self, shell: TerminalShell) {
        self.shell = shell;
    }
    /// The shell used for [Self::paste_clipboard] and [TerminalShell::quote_paths].
    #[must_use]
    pub fn shell(&self) -> TerminalShell {
        self.shell
    }
    /// Override the system clipboard, for example for an isolated headless host.
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Box::new(clipboard);
        self
    }
    /// Cap scrollback at `lines` rows.
    pub fn with_scrollback(mut self, lines: usize) -> Self {
        self.state.set_scrollback_limit(lines);
        self
    }
    /// Choose what programs may do to the clipboard with OSC 52. Denied by default.
    pub fn with_clipboard_access(mut self, access: ClipboardAccess) -> Self {
        self.state.set_clipboard_access(access);
        self
    }

    fn sync_size(&mut self) {
        if let Some(pty) = &mut self.pty {
            if let Err(e) = pty.resize(self.state.cols(), self.state.rows()) {
                self.error = Some(e);
            }
        }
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
    /// Title, working-directory and bell notifications since the last call, keeping only the
    /// latest of each kind. Clipboard requests are handled by the widget itself.
    pub fn take_events(&mut self) -> Vec<TermEvent> {
        std::mem::take(&mut self.events)
    }
    /// Links the user activated (Ctrl or Cmd click). The host decides how to open them: the
    /// targets come from program output, so check [`Link::is_safe_web_link`] before handing
    /// one to a browser.
    pub fn take_link_activations(&mut self) -> Vec<Link> {
        std::mem::take(&mut self.activations)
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
            self.forget_hover();
        }
    }
    fn forget_hover(&mut self) {
        self.hover_link = None;
        self.hover_at = None;
    }
    /// Distance from the live screen, in rows.
    pub fn scroll_offset(&self) -> usize {
        self.offset
    }
    /// Scroll to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        self.offset = 0;
    }
    /// Current selection, including any rows in history.
    pub fn selected_text(&self) -> String {
        self.selection
            .map_or_else(String::new, |s| s.text(&self.state))
    }
    /// The active selection.
    pub fn selection(&self) -> Option<Selection> {
        self.selection
    }
    /// Select scrollback and screen.
    pub fn select_all(&mut self) {
        let last = self.state.scrollback_len() + self.state.rows() - 1;
        self.selection = Some(Selection {
            anchor: (0, 0),
            head: (self.state.cols() - 1, last),
            kind: SelectionKind::Simple,
        });
    }
    /// Drop the selection.
    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.drag = None;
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
    /// The monospace family in use, or `None` for the built-in default.
    pub fn font_family(&self) -> Option<String> {
        font::family_name(FontRole::Mono)
    }
    /// Capture the full terminal state for reattach or transfer.
    pub fn serialize(&self) -> Snapshot {
        self.state.serialize()
    }
    /// Replace the terminal contents with `snapshot`, keeping the configured scrollback cap.
    pub fn restore(&mut self, snapshot: &Snapshot) {
        let limit = self.state.scrollback_limit();
        let access = self.state.clipboard;
        self.state = TerminalState::restore(snapshot, limit);
        self.state.set_clipboard_access(access);
        if self.pty.is_some() && cfg!(windows) {
            self.state.set_windows_console(true);
        }
        self.offset = 0;
        self.selection = None;
        self.drag = None;
        self.search = None;
        self.forget_hover();
        self.sync_size();
    }

    /// Highlight every occurrence of `query`, returning how many were found. An empty query
    /// clears the search.
    pub fn set_search(&mut self, query: &str, case_sensitive: bool) -> usize {
        if query.is_empty() {
            self.search = None;
            return 0;
        }
        #[cfg(test)]
        {
            self.searches += 1;
        }
        let matches = self.state.search(query, case_sensitive);
        let n = matches.len();
        self.search = Some(Search {
            query: query.to_string(),
            case_sensitive,
            matches,
            current: None,
            lost: 0,
        });
        if n > 0 {
            self.step_search(true);
        }
        n
    }
    /// Remove search highlights.
    pub fn clear_search(&mut self) {
        self.search = None;
    }
    /// Number of highlighted matches.
    pub fn search_count(&self) -> usize {
        self.search.as_ref().map_or(0, |s| s.matches.len())
    }
    /// The match the viewport is parked on.
    pub fn search_current(&self) -> Option<Match> {
        let s = self.search.as_ref()?;
        s.matches.get(s.current?).copied()
    }
    /// Move to the next match after the current one (the newest first), scrolling it into view.
    pub fn search_next(&mut self) {
        self.step_search(true);
    }
    /// Move to the previous match, scrolling it into view.
    pub fn search_prev(&mut self) {
        self.step_search(false);
    }
    fn step_search(&mut self, forward: bool) {
        let Some(s) = &mut self.search else { return };
        let n = s.matches.len();
        if n == 0 {
            return;
        }
        // Forward walks toward newer output; with no current match, start at the newest.
        s.current = Some(match (s.current, forward) {
            (None, _) => n - 1,
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
        });
        let row = s.matches[s.current.unwrap_or(0)].start.1;
        let history = self.state.scrollback_len();
        let rows = self.state.rows();
        if row < history.saturating_sub(self.offset) || row >= history - self.offset + rows {
            // Center the match.
            self.offset = (history + rows / 2).saturating_sub(row).min(history);
        }
    }
    fn refresh_search(&mut self) {
        if let Some(s) = &mut self.search {
            let lost = std::mem::take(&mut s.lost);
            // Eviction moved the current match up by the rows that were lost.
            let current = s
                .current
                .and_then(|i| s.matches.get(i))
                .copied()
                .and_then(|m| {
                    Some(Match {
                        start: (m.start.0, m.start.1.checked_sub(lost)?),
                        end: (m.end.0, m.end.1.checked_sub(lost)?),
                    })
                });
            #[cfg(test)]
            {
                self.searches += 1;
            }
            s.matches = self.state.search(&s.query, s.case_sensitive);
            s.current = current.and_then(|m| {
                s.matches
                    .binary_search_by_key(&(m.start.1, m.start.0), |x| (x.start.1, x.start.0))
                    .ok()
                    .filter(|&i| s.matches[i] == m)
            });
        }
    }

    /// Send `text` as a paste, bracketed when the program asked for it.
    pub fn paste(&mut self, text: &str) {
        let bytes = self.state.encode_paste(text);
        self.send(&bytes);
    }

    /// Paste what is on the clipboard. Files copied in a file manager arrive as one line of quoted
    /// paths, so a shell does not run the first of them as a command.
    ///
    /// # Errors
    /// Returns an error when the clipboard cannot be read or a file path
    /// cannot be represented on one line for the selected shell.
    pub fn paste_clipboard(&mut self) -> Result<(), ClipboardError> {
        let files = self.clipboard.read_files().unwrap_or_default();
        let text = if files.is_empty() {
            self.clipboard.read_text()?.unwrap_or_default()
        } else {
            self.shell.quote_paths(&files).ok_or_else(|| {
                ClipboardError::Failed("Cannot paste these file names on one line.".into())
            })?
        };
        if !text.is_empty() {
            self.paste(&text);
        }
        Ok(())
    }

    /// Feed output while keeping a scrolled viewport anchored to its content.
    pub fn feed_bytes(&mut self, bytes: &[u8]) {
        self.ingest(bytes);
        self.settle();
    }

    /// Bring what is derived from the contents up to date, once per batch of output.
    fn settle(&mut self) {
        self.refresh_search();
        if let Some(((col, row), _)) = self.hover_at {
            let at = self.state.scrollback_len().saturating_sub(self.offset) + row;
            self.hover_link = self.state.link_at(col, at);
            self.hover_at = Some(((col, row), at));
        }
    }

    fn ingest(&mut self, bytes: &[u8]) {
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
                let adjust = |s: Selection| {
                    Some(Selection {
                        anchor: (s.anchor.0, s.anchor.1.checked_sub(lost)?),
                        head: (s.head.0, s.head.1.checked_sub(lost)?),
                        ..s
                    })
                };
                self.selection = self.selection.and_then(adjust);
                self.drag = self.drag.and_then(adjust);
                if let Some(search) = &mut self.search {
                    search.lost = search.lost.saturating_add(lost);
                }
            }
        }
        self.serve_state();
    }

    /// Deliver the terminal's replies and handle its clipboard and notification events.
    fn serve_state(&mut self) {
        let replies = self.state.take_responses();
        if !replies.is_empty() {
            self.write(&replies);
        }
        for event in self.state.take_events() {
            match event {
                TermEvent::ClipboardWrite(text) => {
                    // A program asked, not the person, even if their keypress is in flight.
                    without_gesture(|| self.copy_out(&text));
                }
                TermEvent::ClipboardRead => {
                    let text = self
                        .clipboard
                        .read_text()
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    self.state.reply_clipboard(&text);
                    let replies = self.state.take_responses();
                    self.write(&replies);
                }
                other => {
                    // Only the latest of each kind matters, however long the host waits.
                    let kind = std::mem::discriminant(&other);
                    self.events.retain(|e| std::mem::discriminant(e) != kind);
                    self.events.push(other);
                }
            }
        }
    }
    /// Writes to the clipboard, leaving any failure for [`Self::take_error`].
    fn copy_out(&mut self, text: &str) {
        if let Err(e) = self.clipboard.write_text(text) {
            self.error = Some(std::io::Error::other(e.to_string()));
        }
    }
    fn write(&mut self, bytes: &[u8]) {
        if let Some(pty) = &mut self.pty {
            if let Err(e) = pty.write_all(bytes) {
                self.error = Some(e);
            }
        } else if self.input.len().saturating_add(bytes.len()) <= MAX_UNREAD_INPUT {
            self.input.extend_from_slice(bytes);
        } else {
            self.error = Some(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "terminal input is not being read",
            ));
        }
    }

    fn hit(&self, p: Point) -> Pos {
        let (col, row) = self.viewport_cell(p);
        (col, self.state.scrollback_len() - self.offset + row)
    }
    fn viewport_cell(&self, p: Point) -> Pos {
        let x = ((p.x - self.content.x) / self.cell.width).max(0.) as usize;
        let y = ((p.y - self.content.y) / self.cell.height).max(0.) as usize;
        let (x, y) = (x.min(self.state.cols() - 1), y.min(self.state.rows() - 1));
        let order = self.order(self.state.scrollback_len() - self.offset + y);
        (order.map_or(x, |o| o.cell_at(x)), y)
    }
    fn order(&self, row: usize) -> Option<RowOrder> {
        let cells = self.state.view_row(row);
        let cells = &cells[..self.state.cols().min(cells.len())];
        RowOrder::new(cells, |cell| self.state.cluster(cell))
    }
    /// Where a cell of the screen is seen.
    fn seen_rect(&self, col: usize, row: usize) -> Rect {
        let order = self.order(self.state.scrollback_len() - self.offset + row);
        self.cell_rect(order.map_or(col, |o| o.place_of(col)), row)
    }
    /// What a screen reader reads: the lines in view, and in bytes where the program's cursor is.
    /// While older lines are shown, that is the start of them.
    fn spoken(&self) -> (String, std::ops::Range<usize>) {
        let top = self.state.scrollback_len() - self.offset;
        let (x, y) = self.state.cursor();
        let (mut out, mut caret, mut end) = (String::new(), 0, 0);
        for row in 0..self.state.rows() {
            let cells = self.state.view_row(top + row);
            if row > 0 {
                out.push('\n');
            }
            let start = out.len();
            out.push_str(self.state.cells_text(cells, true).trim_end());
            if self.offset == 0 && row == y {
                let before = self.state.cells_text(&cells[..x.min(cells.len())], false);
                // The space behind a prompt is where the person types.
                if start + before.len() > out.len() {
                    out.truncate(start);
                    out.push_str(&before);
                }
                caret = start + before.len();
                end = out.len();
            } else if out.len() > start {
                end = out.len();
            }
        }
        out.truncate(end);
        (out, caret..caret)
    }
    fn extend(&mut self, p: Point) {
        if let Some(mut drag) = self.drag {
            drag.head = self.hit(p);
            let empty = drag.kind == SelectionKind::Simple && drag.anchor == drag.head;
            self.drag = Some(drag);
            self.selection = (!empty).then_some(drag);
        }
    }
    fn send(&mut self, bytes: &[u8]) {
        self.selection = None;
        self.offset = 0;
        self.wheel = 0.;
        self.blink.restart();
        self.write(bytes);
    }
    fn reporting(&self, m: Modifiers) -> bool {
        self.state.modes().mouse != MouseMode::None && !m.shift
    }
    fn report(&mut self, report: MouseReport) {
        if let Some(bytes) = self.state.encode_mouse(report) {
            self.write(&bytes);
        }
    }

    fn key(&mut self, key: Key, m: Modifiers, keypad: bool) -> bool {
        // A browser sends these two as clipboard events of its own.
        let native = !cfg!(target_os = "macos") && input_source() == InputSource::Other;
        if native && key == Key::INSERT && m.shift != m.ctrl && !m.alt && !m.meta {
            let c = if m.shift { 'v' } else { 'c' };
            let held = Modifiers {
                shift: true,
                ctrl: true,
                ..Modifiers::default()
            };
            return self.key(Key::Character(c), held, false);
        }
        if let Key::Character(c) = key {
            // On macOS Command copies and pastes. Control belongs to the program, which may do
            // something of its own with Ctrl+V.
            if m.meta || (m.ctrl && !cfg!(target_os = "macos")) {
                match c.to_ascii_lowercase() {
                    // The program gets the cut that follows, and the clipboard stays as it is.
                    'c' if input_source() == InputSource::BeforeCut => return false,
                    'c' if self.selection.is_some() => {
                        let text = self.selected_text();
                        self.copy_out(&text);
                        return true;
                    }
                    // A menu or Cmd copy with nothing to copy must not interrupt the program.
                    'c' | 'x' if input_source() == InputSource::Command => return false,
                    // Ctrl+Shift+C only ever copies. It must not end the program when there is
                    // nothing to copy.
                    'c' if m.shift && !m.meta => return true,
                    // Portable hosts send paste as its own event, so a typed Ctrl+V is ^V.
                    'v' if !m.meta && input_source() == InputSource::Key => (),
                    'v' => {
                        let _ = self.paste_clipboard();
                        return true;
                    }
                    'a' if m.meta && !m.ctrl => {
                        self.select_all();
                        return true;
                    }
                    _ => (),
                }
            }
        }
        let history = self.state.scrollback_len();
        if m.shift && !m.ctrl && !m.alt && !m.meta {
            match key {
                Key::PageUp => self.offset = (self.offset + self.state.rows()).min(history),
                Key::PageDown => self.offset = self.offset.saturating_sub(self.state.rows()),
                Key::Home => self.offset = history,
                Key::End => self.offset = 0,
                Key::ArrowUp | Key::ArrowDown | Key::ArrowRight | Key::ArrowLeft => {
                    let (x, y) = self.state.cursor();
                    let start = (x, y + history - self.offset);
                    let sel = self
                        .selection
                        .unwrap_or_else(|| Selection::new(start, SelectionKind::Simple));
                    let (x, y) = sel.head;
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
                    self.selection = Some(Selection { head: b, ..sel });
                }
                _ => return self.send_key(key, m, keypad),
            }
            return true;
        }
        self.send_key(key, m, keypad)
    }
    fn send_key(&mut self, key: Key, m: Modifiers, keypad: bool) -> bool {
        if let Some(bytes) = self.state.encode_key_at(key, m, keypad) {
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
                button,
                modifiers,
            } => {
                if !self.bounds.contains_half_open(*pos) {
                    self.drag = None;
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                }
                self.blink.restart();
                self.hovered = true;
                r.request_focus = true;
                r.cursor = Some(CursorIcon::Text);
                let code = match button {
                    MouseButton::Left => 0,
                    MouseButton::Middle => 1,
                    MouseButton::Right => 2,
                };
                if self.reporting(*modifiers) {
                    let (col, row) = self.viewport_cell(*pos);
                    self.button = Some(code);
                    self.last_cell = Some((col, row));
                    self.report(MouseReport {
                        button: Some(code),
                        col,
                        row,
                        modifiers: *modifiers,
                        motion: false,
                        release: false,
                    });
                    return r;
                }
                if *button == MouseButton::Middle {
                    if let Some(text) = self.clipboard.read_selection() {
                        self.paste(&text);
                    }
                }
                if *button != MouseButton::Left {
                    return r;
                }
                let at = self.hit(*pos);
                if modifiers.ctrl || modifiers.meta {
                    if let Some(link) = self.state.link_at(at.0, at.1) {
                        if self.activations.len() < MAX_ACTIVATIONS {
                            self.activations.push(link);
                        }
                        return r;
                    }
                }
                let kind = if modifiers.alt {
                    SelectionKind::Block
                } else {
                    SelectionKind::Simple
                };
                self.drag = Some(Selection::new(at, kind));
                self.still = StillPress::at(*pos);
                self.selection = None;
            }
            Event::Magnify { pos, delta } if self.bounds.contains_half_open(*pos) => {
                self.set_text_scale(self.zoom * (1. + delta));
            }
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count,
                modifiers,
            } if self.bounds.contains_half_open(*pos) && !self.reporting(*modifiers) => {
                let kind = if *count == 2 {
                    SelectionKind::Word
                } else {
                    SelectionKind::Line
                };
                let at = self.hit(*pos);
                let sel = Selection::new(at, kind);
                self.drag = Some(sel);
                self.still = StillPress::at(*pos);
                self.selection = Some(sel);
                r.request_focus = true;
            }
            Event::PointerMove(pos) => {
                let was = self.hovered;
                self.hovered = self.bounds.contains_half_open(*pos);
                let mode = self.state.modes().mouse;
                let cell = self.viewport_cell(*pos);
                if mode != MouseMode::None
                    && self.hovered
                    && (mode == MouseMode::Motion
                        || (mode == MouseMode::Drag && self.button.is_some()))
                    && (self.button.is_some() || self.focus_report_ok())
                    && self.last_cell != Some(cell)
                {
                    self.last_cell = Some(cell);
                    self.report(MouseReport {
                        button: self.button,
                        col: cell.0,
                        row: cell.1,
                        modifiers: Modifiers::default(),
                        motion: true,
                        release: false,
                    });
                    r.handled = self.button.is_some();
                    r.needs_repaint = false;
                    r.cursor = Some(CursorIcon::Default);
                    return r;
                }
                let moved = self.still.moved(*pos);
                if moved {
                    self.extend(*pos);
                }
                self.drag_scroll = if self.drag.is_none() || !moved {
                    0
                } else if pos.y < self.content.y {
                    1
                } else if pos.y >= self.content.bottom() {
                    -1
                } else {
                    0
                };
                let at = (self.hovered && self.drag.is_none() && self.button.is_none())
                    .then(|| (self.viewport_cell(*pos), self.hit(*pos).1));
                // Looking up a link reads the whole line: only do it for a new cell.
                let link = if at == self.hover_at {
                    self.hover_link.clone()
                } else {
                    at.and_then(|((col, _), row)| self.state.link_at(col, row))
                };
                self.hover_at = at;
                let link_changed = link != self.hover_link;
                self.hover_link = link;
                r.handled = self.is_pressed();
                r.needs_repaint = r.handled || was != self.hovered || link_changed;
                r.cursor = self.hovered.then_some(if self.hover_link.is_some() {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Text
                });
                r.request_tick = self.drag_scroll != 0;
            }
            Event::PointerUp {
                pos,
                button,
                modifiers,
            } if self.button.is_some() || (*button == MouseButton::Left && self.is_pressed()) => {
                if let Some(code) = self.button.take() {
                    let (col, row) = self.viewport_cell(*pos);
                    self.report(MouseReport {
                        button: Some(code),
                        col,
                        row,
                        modifiers: *modifiers,
                        motion: false,
                        release: true,
                    });
                    return r;
                }
                if self.still.moved(*pos) {
                    self.extend(*pos);
                }
                self.drag = None;
                self.drag_scroll = 0;
                if self.selection.is_some() {
                    let text = self.selected_text();
                    self.clipboard.offer_selection(&text);
                }
                self.hovered = self.bounds.contains_half_open(*pos);
                r.cursor = self.hovered.then_some(CursorIcon::Text);
            }
            Event::Scroll {
                pos,
                delta_y,
                modifiers,
                ..
            } if self.bounds.contains_half_open(*pos) => {
                self.wheel -= delta_y / self.cell.height;
                let lines = self.wheel.trunc() as isize;
                self.wheel -= lines as f32;
                let up = lines > 0;
                let n = lines.unsigned_abs();
                if n == 0 {
                    return r;
                }
                if self.reporting(*modifiers) {
                    let (col, row) = self.viewport_cell(*pos);
                    for _ in 0..n {
                        self.report(MouseReport {
                            button: Some(if up { 64 } else { 65 }),
                            col,
                            row,
                            modifiers: *modifiers,
                            motion: false,
                            release: false,
                        });
                    }
                } else if let Some(keys) = self.state.encode_wheel_as_keys(up, n) {
                    self.write(&keys);
                } else {
                    self.offset = self
                        .offset
                        .saturating_add_signed(lines)
                        .min(self.state.scrollback_len());
                    self.extend(*pos);
                }
            }
            Event::KeyDown { key: Key::Tab, .. } if !focused => r.request_focus = true,
            Event::KeyDown {
                key,
                modifiers,
                keypad,
            } if focused => {
                if !self.key(*key, *modifiers, *keypad) {
                    return EventResponse::IGNORED;
                }
            }
            Event::TextInput(text) if focused => {
                self.preedit = None;
                self.send(text.as_bytes());
            }
            Event::Ime(ime) if focused => match ime {
                ImeEvent::Preedit { text, .. } => {
                    self.preedit = (!text.is_empty()).then(|| text.clone());
                }
                ImeEvent::Commit { text, .. } => {
                    self.preedit = None;
                    self.send(text.as_bytes());
                }
                ImeEvent::Start => (),
                ImeEvent::End | ImeEvent::Cancel => self.preedit = None,
            },
            Event::FocusLost => {
                self.hovered = false;
                self.drag = None;
                self.drag_scroll = 0;
                self.button = None;
                self.blink.restart();
                self.preedit = None;
                self.forget_hover();
                if let Some(b) = self.state.encode_focus(false) {
                    self.write(&b);
                }
            }
            Event::FocusGained => {
                self.blink.restart();
                if let Some(b) = self.state.encode_focus(true) {
                    self.write(&b);
                }
            }
            _ => return EventResponse::IGNORED,
        }
        r
    }
    fn focus_report_ok(&self) -> bool {
        self.state.modes().mouse == MouseMode::Motion
    }

    /// Width of `text` in the current font; single characters are cached per font and size.
    fn advance(&self, ch: char, text: &str, bold: bool, weight: FontWeight) -> f32 {
        if text.chars().count() != 1 {
            return font::measure_text(text, self.font_size, weight).width;
        }
        let key = (font::generation(), self.font_size.to_bits());
        let mut cache = self.advances.borrow_mut();
        if cache.key != key {
            cache.key = key;
            cache.widths.clear();
        }
        *cache
            .widths
            .entry((ch, bold))
            .or_insert_with(|| font::measure_text(text, self.font_size, weight).width)
    }

    fn paint_grid(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let scale = ctx.scale_factor;
        let px = 1. / scale;
        let snap = |v: f32| (v * scale).round() / scale;
        let history = self.state.scrollback_len();
        let top = history - self.offset;
        let ((cx, cy), cursor_on) = self.state.view_cursor();
        let show_cursor = ctx.is_focused(self.id)
            && !self.disabled
            && self.offset == 0
            && cursor_on
            && (t.motion.reduced || !self.state.cursor_blink() || self.blink.shown());
        let cursor_style = self.state.cursor_style();
        let reverse = self.state.modes().reverse_video;
        let stroke = t.focus_width;
        let light = boxdraw::light_stroke(self.font_size, scale);
        let current = self.search_current();
        let link = self.hover_link.as_ref();
        // Resolved once: a word or line selection reads its whole line.
        let selection = self.selection.map(|s| (s, s.range(&self.state)));
        let matches = self.search.as_ref().map_or(&[][..], |s| &s.matches);
        c.push_clip(self.content);
        if let Some((_, (from, to))) = selection.filter(|_| ctx.is_focused(self.id)) {
            let at = |(col, row): (usize, usize), end: f32| {
                Rect::new(
                    self.content.x + (col as f32 + end) * self.cell.width,
                    self.content.y + (row as f32 - top as f32) * self.cell.height,
                    0.,
                    self.cell.height,
                )
            };
            crate::input::marks::report(crate::input::marks::Marks {
                anchor: at(from, 0.),
                head: at(to, 1.),
                clip: self.content,
                editable: true,
            });
        }
        let mut run = String::new();
        for y in 0..self.state.rows() {
            let row = top + y;
            let cells = self.state.view_row(row);
            let row_top = snap(self.content.y + y as f32 * self.cell.height);
            let row_bottom = snap(self.content.y + (y + 1) as f32 * self.cell.height);
            let edge = |x: usize| snap(self.content.x + x as f32 * self.cell.width);
            let cols = self.state.cols().min(cells.len());
            let found_here = row_matches(matches, row);
            let order = self.order(row);
            let at = |place: usize| order.as_ref().map_or(place, |o| o.cell_at(place));
            // Resolve colors per cell once.
            let look = |x: usize, cell: &Cell| {
                let cursor = show_cursor && (cx, cy) == (x, y);
                let selected = selection.is_some_and(|(s, range)| s.covers(range, x, row));
                let found = in_matches(found_here, x, row);
                let is_current = current.is_some_and(|m| m.contains(x, row));
                let (mut ink, mut paper) = colors(cell, t, Some(&self.state), reverse);
                if found {
                    paper = if is_current { p.accent } else { p.selected };
                    ink = readable(if is_current { p.accent_text } else { p.text }, paper);
                }
                if selected {
                    paper = p.accent;
                    ink = readable(p.accent_text, paper);
                }
                if cursor && cursor_style == CursorStyle::Block {
                    std::mem::swap(&mut ink, &mut paper);
                    ink = readable(ink, paper);
                }
                (ink, paper, cursor)
            };
            // Backgrounds, merged into runs of equal paper.
            let mut x = 0;
            while x < cols {
                let (_, paper, _) = look(at(x), &cells[at(x)]);
                let mut end = x + 1;
                while end < cols && look(at(end), &cells[at(end)]).1 == paper {
                    end += 1;
                }
                if paper != p.surface_sunken {
                    let (l, r) = (edge(x), edge(end));
                    c.fill_rect(Rect::new(l, row_top, r - l, row_bottom - row_top), paper);
                }
                x = end;
            }
            // Glyphs: runs of plain ASCII share one draw call; the rest are placed per cell.
            let mut x = 0;
            while x < cols {
                let mut cell = cells[at(x)];
                if cell.width == 0 || (cell.ch == ' ' && cell.cluster == 0) {
                    x += 1;
                    continue;
                }
                let (ink, paper, _) = look(at(x), &cell);
                let weight = if cell.flags.bold {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Regular
                };
                let italic = cell.flags.italic;
                if let Some(order) = &order {
                    let same = |c: &Cell| {
                        c.flags.bold == cell.flags.bold && c.flags.italic == cell.flags.italic
                    };
                    if let Some((places, word)) = order.word(x, cells, same) {
                        // Joined letters are drawn as one word in the middle of its cells, once
                        // for every color, so that a selection does not take it apart.
                        let slant = if italic {
                            FontStyle::Italic
                        } else {
                            FontStyle::Normal
                        };
                        let role = (FontRole::Mono, slant);
                        let size = self.font_size;
                        let wide = font::measure_text_styled(&word, size, weight, role.0, role.1);
                        let middle = (edge(places.start) + edge(places.end)) * 0.5;
                        let top = self.content.y + y as f32 * self.cell.height;
                        let origin = Point::new(middle - wide.width * 0.5, top);
                        let ink_at = |place: usize| look(at(place), &cells[at(place)]).0;
                        let mut from = places.start;
                        while from < places.end {
                            let ink = ink_at(from);
                            let to = (from + 1..places.end).find(|&p| ink_at(p) != ink);
                            let to = to.unwrap_or(places.end);
                            let left = if from == places.start {
                                origin.x.min(edge(from))
                            } else {
                                edge(from)
                            };
                            let right = if to == places.end {
                                (origin.x + wide.width).max(edge(to))
                            } else {
                                edge(to)
                            };
                            let high = row_bottom - row_top;
                            c.push_clip(Rect::new(left, row_top, right - left, high));
                            c.draw_text_styled(&word, origin, size, weight, ink, role);
                            c.pop_clip();
                            from = to;
                        }
                        x = places.end;
                        continue;
                    }
                    cell.ch = order.shown(at(x), cell.ch);
                }
                let fixed = self.fixed_pitch;
                let plain =
                    |c: &Cell| fixed && c.ch.is_ascii_graphic() && c.cluster == 0 && c.width == 1;
                if plain(&cell) {
                    run.clear();
                    let mut end = x;
                    while end < cols {
                        let n = &cells[at(end)];
                        let (nink, _, _) = look(at(end), n);
                        let same = n.flags.bold == cell.flags.bold
                            && n.flags.italic == italic
                            && nink == ink;
                        let next = (end + 1 < cols).then(|| at(end + 1));
                        let next = next.filter(|&i| n.ch == ' ' && end > x && plain(&cells[i]));
                        if let Some(next) = next {
                            // Interior blanks keep the run together when styled alike.
                            let (a, _, _) = look(next, &cells[next]);
                            if a == ink
                                && cells[next].flags.bold == cell.flags.bold
                                && cells[next].flags.italic == italic
                                && same
                            {
                                run.push(' ');
                                end += 1;
                                continue;
                            }
                        }
                        if !plain(n) || !same {
                            break;
                        }
                        run.push(match &order {
                            Some(order) => order.shown(at(end), n.ch),
                            None => n.ch,
                        });
                        end += 1;
                    }
                    let origin = Point::new(edge(x), self.content.y + y as f32 * self.cell.height);
                    if italic {
                        c.draw_text_styled(
                            &run,
                            origin,
                            self.font_size,
                            weight,
                            ink,
                            (FontRole::Mono, FontStyle::Italic),
                        );
                    } else {
                        c.draw_text(&run, origin, self.font_size, weight, ink);
                    }
                    x = end;
                    continue;
                }
                let w = usize::from(cell.width).max(1);
                let rect = Rect::new(
                    edge(x),
                    row_top,
                    edge(x + w) - edge(x),
                    row_bottom - row_top,
                );
                if boxdraw::draw(c, cell.ch, rect, ink, paper, px, light) {
                    x += w;
                    continue;
                }
                let mut text = String::new();
                text.push(cell.ch);
                text.push_str(self.state.cluster(&cell));
                let width = self.advance(cell.ch, &text, cell.flags.bold, weight);
                let logical = self.cell_rect(x, y);
                let origin = Point::new(
                    logical.x + (self.cell.width * w as f32 - width) / 2.,
                    logical.y,
                );
                if italic {
                    c.draw_text_styled(
                        &text,
                        origin,
                        self.font_size,
                        weight,
                        ink,
                        (FontRole::Mono, FontStyle::Italic),
                    );
                } else {
                    c.draw_text(&text, origin, self.font_size, weight, ink);
                }
                x += w;
            }
            // Decorations and cursor shapes.
            for (x, cell) in cells.iter().enumerate().take(cols) {
                if cell.width == 0 {
                    continue;
                }
                let (ink, _, cursor) = look(x, cell);
                let w = usize::from(cell.width).max(1);
                let place = order.as_ref().map_or(x, |o| o.place_of(x));
                let rect = Rect::new(
                    edge(place),
                    row_top,
                    edge(place + w) - edge(place),
                    row_bottom - row_top,
                );
                let linked = link.is_some_and(|l| {
                    ((l.start.1, l.start.0)..=(l.end.1, l.end.0)).contains(&(row, x))
                });
                if cell.flags.underline
                    || linked
                    || (cursor && cursor_style == CursorStyle::Underline)
                {
                    c.fill_rect(
                        Rect::new(rect.x, rect.bottom() - stroke, rect.width, stroke),
                        ink,
                    );
                }
                if cell.flags.strike {
                    c.fill_rect(
                        Rect::new(
                            rect.x,
                            snap(rect.center().y),
                            rect.width,
                            px.max(stroke / 2.),
                        ),
                        ink,
                    );
                }
                if cursor && cursor_style == CursorStyle::Bar {
                    c.fill_rect(Rect::new(rect.x, rect.y, stroke, rect.height), ink);
                }
            }
        }
        // Cursor on an empty or hidden cell still needs its shape.
        if show_cursor && cy < self.state.rows() && cx < self.state.cols() {
            let cell = self
                .state
                .view_row(history + cy)
                .get(cx)
                .copied()
                .unwrap_or_default();
            if cell.ch == ' ' && cell.cluster == 0 && cursor_style == CursorStyle::Block {
                // Already filled by the background pass (paper swapped); nothing more to do.
            }
        }
        if let Some(text) = &self.preedit {
            let rect = self.seen_rect(cx, cy);
            let size = font::measure_text(text, self.font_size, FontWeight::Regular);
            let w = size.width.min(self.content.right() - rect.x);
            c.fill_rect(Rect::new(rect.x, rect.y, w, rect.height), p.surface_raised);
            c.draw_text(
                text,
                Point::new(rect.x, rect.y),
                self.font_size,
                FontWeight::Regular,
                readable(p.text, p.surface_raised),
            );
            c.fill_rect(
                Rect::new(rect.x, rect.bottom() - stroke, w, stroke),
                p.accent_ink,
            );
        }
        c.pop_clip();
        let ink = crate::input::marks::thumb(p.muted).filter(|_| history > 0);
        if let Some(ink) = ink {
            let h = self.content.height;
            let thumb = (h * self.state.rows() as f32 / (history + self.state.rows()) as f32)
                .max(t.control_heights.xs)
                .min(h);
            let y = self.content.y + (h - thumb) * (1. - self.offset as f32 / history as f32);
            let w = t.spacing.s1;
            c.fill_rounded_rect(
                Rect::new(self.content.right() + w, y, w, thumb),
                CornerRadii::all(t.radii.pill),
                ink,
            );
        }
    }
}

impl Widget for Terminal {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        font::with_text_style(FontRole::Mono, FontStyle::Normal, || {
            let size = font::measure_text("M", super::copy_size(ctx), FontWeight::Regular);
            let pad = ctx.theme.spacing.s4 * 2.;
            constraints.constrain(Size::new(size.width * 80. + pad, size.height * 24. + pad))
        })
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        font::with_text_style(FontRole::Mono, FontStyle::Normal, || {
            let t = ctx.theme;
            // Every column counts on a phone.
            let padding = Insets::all(if ctx.compact {
                t.spacing.s2
            } else {
                t.spacing.s4
            });
            self.bounds = bounds;
            self.content = bounds.inset(padding);
            // In steps of half a point, as every step can change the size of the program's screen.
            self.font_size = (super::copy_size(ctx) * self.zoom * 2.).round() * 0.5;
            self.cell = font::measure_text("M", self.font_size, FontWeight::Regular);
            let narrow = font::measure_text("iiiiiiii", self.font_size, FontWeight::Regular).width;
            let wide = font::measure_text("MMMMMMMM", self.font_size, FontWeight::Regular).width;
            self.fixed_pitch = (narrow - wide).abs() < 0.05;
            let cols = ((self.content.width / self.cell.width) as usize).max(1);
            let rows = ((self.content.height / self.cell.height) as usize).max(1);
            let ansi = ansi_palette(t).map(srgb);
            self.state
                .set_theme_colors(ansi, srgb(t.palette.text), srgb(t.palette.surface_sunken));
            let (cols, rows) = clamp_size(cols, rows);
            if (cols, rows) != (self.state.cols(), self.state.rows()) {
                self.forget_hover();
                self.selection = None;
                self.drag = None;
                self.offset = self.offset.min(self.state.scrollback_len());
                self.state.resize(cols, rows);
                self.offset = self.offset.min(self.state.scrollback_len());
                self.sync_size();
                self.refresh_search();
            }
            let (screen, caret) = self.spoken();
            LayoutNode::new(self.id, "Terminal", WidgetRole::Control, bounds)
                .with_semantics(
                    Semantics::new(AccessRole::Terminal)
                        .named("Terminal")
                        .with_text_value(screen)
                        .with_text_selection(caret)
                        .disabled(self.disabled),
                )
                .with_padding(padding)
                .with_content_bounds(self.content)
                .with_interactive(!self.disabled)
                .with_contrast(t.palette.text, t.palette.surface_sunken, false)
        })
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        font::with_text_style(FontRole::Mono, FontStyle::Normal, || {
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
            let reverse = self.state.modes().reverse_video;
            let surface = if reverse { p.text } else { p.surface_sunken };
            c.fill_rounded_rect(self.bounds, radii, surface);
            c.stroke_rounded_rect(self.bounds, radii, width, border);
            self.paint_grid(c, ctx);
        });
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if !ctx.is_focused(self.id) || self.disabled {
            return None;
        }
        // Terminal input is a byte stream. Keep the keyboard available in
        // scrollback and when a terminal application hides the cursor.
        crate::input::set_ime_kind(crate::input::TextKind::Code);
        let (x, y) = self.state.cursor();
        let row = y
            .saturating_add(self.offset)
            .min(self.state.rows().saturating_sub(1));
        self.seen_rect(x, row).intersection(&self.content)
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let focused = ctx.is_focused(self.id);
        let mut r = if self.disabled {
            EventResponse::IGNORED
        } else {
            self.interact(event, focused)
        };
        if let Event::Tick { dt_ms } = event {
            if self.state.tick(*dt_ms) {
                r.needs_repaint = true;
            }
            if self.drag_scroll != 0 && self.drag.is_some() {
                let history = self.state.scrollback_len();
                self.offset = self
                    .offset
                    .saturating_add_signed(self.drag_scroll)
                    .min(history);
                if let Some(mut d) = self.drag {
                    let row = if self.drag_scroll > 0 {
                        history - self.offset
                    } else {
                        history - self.offset + self.state.rows() - 1
                    };
                    d.head = (d.head.0, row);
                    self.drag = Some(d);
                    self.selection = Some(d);
                }
                r.needs_repaint = true;
                r.request_tick = true;
            }
        }
        if self.pty.is_some() {
            let generation = self.state.view_generation();
            let mut fed = 0;
            while fed < READ_BUDGET {
                let bytes = self.pty.as_mut().map(|p| p.try_read()).unwrap_or_default();
                if bytes.is_empty() {
                    break;
                }
                fed += bytes.len();
                self.ingest(&bytes);
            }
            if fed > 0 {
                self.settle();
            }
            let polling = self.pty.as_mut().is_some_and(|p| p.needs_poll());
            r.request_tick |= polling || fed >= READ_BUDGET;
            // A frame finished within the batch is shown even if the next one has begun.
            let shown = self.state.view_generation() != generation;
            if fed > 0 && (shown || !self.state.is_synchronized()) {
                self.state.take_damage();
                r.needs_repaint = true;
            }
        }
        if self.state.is_synchronized() {
            // The frame is held back; the watchdog needs ticks to release it.
            r.request_tick = true;
        }
        if (focused || r.request_focus)
            && !r.release_focus
            && !self.disabled
            && !ctx.theme.motion.reduced
            && self.state.cursor_visible()
            && self.state.cursor_blink()
            && self.offset == 0
            && !matches!(event, Event::FocusLost)
        {
            r.request_tick = true;
            if let Event::Tick { dt_ms } = event {
                r.needs_repaint |= self.blink.advance(*dt_ms);
            }
        }
        r
    }
    fn wants_tick(&self) -> bool {
        self.state.is_synchronized() || self.drag_scroll != 0 && self.drag.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::MemoryPty;

    fn hit(start: (usize, usize), end: (usize, usize)) -> Match {
        Match { start, end }
    }

    #[test]
    fn match_lookup_is_a_binary_search_over_ordered_matches() {
        let matches = [
            hit((0, 0), (1, 0)),
            hit((78, 0), (1, 1)),
            hit((4, 3), (5, 3)),
        ];
        assert_eq!(row_matches(&matches, 0), &matches[..2]);
        assert_eq!(row_matches(&matches, 1), &matches[1..2]);
        assert!(row_matches(&matches, 2).is_empty());
        for row in 0..5 {
            for col in 0..80 {
                assert_eq!(
                    in_matches(row_matches(&matches, row), col, row),
                    matches.iter().any(|m| m.contains(col, row))
                );
            }
        }
    }

    #[test]
    fn a_batch_of_output_searches_the_scrollback_once() {
        let mut pty = MemoryPty::default();
        let _ = pty.write_all(b"needle\r\n");
        let mut term = Terminal::new().with_pty(pty);
        term.set_search("needle", true);
        let before = term.searches;
        term.ingest(b"needle\r\n");
        term.ingest(b"needle\r\n");
        assert_eq!(term.searches, before, "ingesting does not search");
        term.settle();
        assert_eq!(term.searches, before + 1);
    }

    #[test]
    fn the_current_match_follows_eviction() {
        let mut term = Terminal::new().with_scrollback(2);
        term.feed_bytes(b"one\r\nneedle\r\n");
        term.feed_bytes("\r\n".repeat(22).as_bytes());
        assert_eq!(term.set_search("needle", true), 1);
        let before = term.search_current();
        term.feed_bytes(b"\r\n\r\n");
        let after = term.search_current();
        assert_eq!(
            after.map(|m| m.start.1 + 1),
            before.map(|m| m.start.1),
            "same text, one row higher"
        );
    }
}
