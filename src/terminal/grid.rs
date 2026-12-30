//! Terminal screen model: cells, rows, scrollback with reflow, modes and damage tracking.
use super::modes::{ClipboardAccess, Modes};
use super::parser::Parser;
use super::width::{char_width, takes_emoji_presentation};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// A terminal color, independent of the rendering theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TermColor {
    /// Theme foreground or surface.
    #[default]
    Default,
    /// Standard or bright ANSI slot, 0–15.
    Ansi(u8),
    /// xterm 256-color slot.
    Indexed(u8),
    /// Explicit sRGB channels.
    Rgb(u8, u8, u8),
}

/// Active graphic rendition attributes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellFlags {
    /// Increased weight.
    pub bold: bool,
    /// Reduced intensity.
    pub dim: bool,
    /// Italic rendition requested.
    pub italic: bool,
    /// Underline this cell.
    pub underline: bool,
    /// Swap ink and paper.
    pub inverse: bool,
    /// Strike through this cell.
    pub strike: bool,
    /// Slow blink requested.
    pub blink: bool,
    /// Conceal the character (ink painted as paper).
    pub hidden: bool,
}

/// A single terminal column.
///
/// A wide character occupies two cells: the first has `width == 2`, the second is a spacer
/// with `width == 0`. Combining marks and joined emoji parts live in `cluster`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Base character or space.
    pub ch: char,
    /// Foreground ink.
    pub fg: TermColor,
    /// Background fill.
    pub bg: TermColor,
    /// Text attributes.
    pub flags: CellFlags,
    /// Columns covered by this cell: 1, 2 for the head of a wide character, 0 for its spacer.
    pub width: u8,
    /// 1-based index of the OSC 8 hyperlink covering this cell, or 0.
    pub link: u32,
    /// 1-based index of the combining marks attached to `ch`, or 0.
    pub cluster: u32,
}
impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: TermColor::Default,
            bg: TermColor::Default,
            flags: CellFlags::default(),
            width: 1,
            link: 0,
            cluster: 0,
        }
    }
}

/// Shape requested by DECSCUSR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorStyle {
    /// Filled character cell.
    #[default]
    Block,
    /// Vertical stroke on the leading edge.
    Bar,
    /// Horizontal stroke at the bottom.
    Underline,
}

/// Something the host must act on after feeding output.
#[derive(Clone, PartialEq, Eq)]
pub enum TermEvent {
    /// The program rang the bell.
    Bell,
    /// The title changed (OSC 0 or 2).
    Title(String),
    /// The working directory changed (OSC 7), as a filesystem path.
    Cwd(String),
    /// The program asked to place `text` on the clipboard (OSC 52, when permitted).
    ClipboardWrite(String),
    /// The program asked to read the clipboard (OSC 52, when permitted); answer with
    /// [`TerminalState::reply_clipboard`].
    ClipboardRead,
}

/// Clipboard contents may be secret, so only their length is printed.
impl std::fmt::Debug for TermEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bell => f.write_str("Bell"),
            Self::Title(title) => f.debug_tuple("Title").field(title).finish(),
            Self::Cwd(path) => f.debug_tuple("Cwd").field(path).finish(),
            Self::ClipboardWrite(text) => write!(f, "ClipboardWrite({} bytes)", text.len()),
            Self::ClipboardRead => f.write_str("ClipboardRead"),
        }
    }
}

pub(crate) type Position = (usize, usize);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Row {
    pub cells: Vec<Cell>,
    /// This row continues on the next one (soft wrap).
    pub wrapped: bool,
    /// The last cell is padding left by a wide character that did not fit.
    pub pad: bool,
}
impl Row {
    fn blank(cols: usize, fill: Cell) -> Self {
        Self {
            cells: vec![fill; cols],
            wrapped: false,
            pad: false,
        }
    }

    /// Whether this is a whole line whose text fits into `cols` columns as it stands.
    fn fits(&self, cols: usize) -> bool {
        let fill = Cell::default();
        let text = self.cells.iter().rposition(|c| *c != fill);
        let text = &self.cells[..text.map_or(0, |last| last + 1)];
        // One column holds a wide character in a single cell, and half of one is dropped.
        let whole = |(n, c): (usize, &Cell)| match c.width {
            0 => n > 0 && text[n - 1].width == 2,
            2 => text.get(n + 1).is_some_and(|c| c.width == 0),
            _ => true,
        };
        !self.wrapped && cols > 1 && text.len() <= cols && text.iter().enumerate().all(whole)
    }
}

/// What DECSC saved. The default is what a fresh screen restores to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Saved {
    pub x: usize,
    pub y: usize,
    pub pen: Cell,
    pub pending: bool,
    pub origin: bool,
    pub sets: [bool; 2],
    pub shift: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Screen {
    pub rows: VecDeque<Row>,
    pub x: usize,
    pub y: usize,
    pub cols: usize,
    pub top: usize,
    pub bottom: usize,
    pub saved: Saved,
    /// The cursor sits past the last column and the next glyph wraps.
    pub pending: bool,
    pub pen: Cell,
    pub tabs: Vec<bool>,
    /// DEC special graphics selected for G0 and G1.
    pub sets: [bool; 2],
    pub shift: usize,
}

fn default_tabs(cols: usize) -> Vec<bool> {
    (0..cols).map(|i| i % 8 == 0).collect()
}

impl Screen {
    fn new(cols: usize, rows: usize) -> Self {
        let pen = Cell::default();
        Self {
            rows: (0..rows).map(|_| Row::blank(cols, pen)).collect(),
            x: 0,
            y: 0,
            cols,
            top: 0,
            bottom: rows - 1,
            saved: Saved::default(),
            pending: false,
            pen,
            tabs: default_tabs(cols),
            sets: [false; 2],
            shift: 0,
        }
    }
    pub(crate) fn goto(&mut self, x: usize, y: usize) {
        self.x = x.min(self.cols - 1);
        self.y = y.min(self.rows.len() - 1);
        self.pending = false;
    }
    pub(crate) fn blank(&self) -> Cell {
        Cell {
            bg: self.pen.bg,
            ..Cell::default()
        }
    }
}

/// Lines in an active frozen frame while synchronized output (mode 2026) is pending.
#[derive(Clone, Debug)]
pub(crate) struct Frozen {
    /// Active screen as it was when the update began.
    pub(crate) screen: Screen,
    /// The primary screen behind an alternate one, as it was.
    pub(crate) primary: Option<Screen>,
    pub(crate) modes: Modes,
    pub(crate) style: CursorStyle,
    /// Scrollback length and `scrolled` counter at that moment, to rebuild the history.
    pub(crate) history_len: usize,
    pub(crate) scrolled: u64,
    /// The OSC 8 link that was open.
    pub(crate) link: u32,
}

/// Largest number of columns or rows a terminal can have.
pub const MAX_DIMENSION: usize = 4096;
/// Largest number of cells on one screen, bounding what a size from a peer can allocate.
pub const MAX_CELLS: usize = 1 << 21;
/// Bytes of combining marks and joined parts one cell can carry.
const MAX_CLUSTER_BYTES: usize = 64;
/// Bytes of interned cluster and hyperlink text kept before old entries are dropped.
const CLUSTER_TABLE_BYTES: usize = MAX_TABLE * MAX_CLUSTER_BYTES;
const LINK_TABLE_BYTES: usize = 4 << 20;

/// `cols`×`rows` brought within [`MAX_DIMENSION`] and [`MAX_CELLS`].
pub(crate) fn clamp_size(cols: usize, rows: usize) -> (usize, usize) {
    let cols = cols.clamp(1, MAX_DIMENSION);
    (cols, rows.clamp(1, MAX_DIMENSION.min(MAX_CELLS / cols)))
}

/// Interned strings that cells refer to by 1-based id. Each string is stored once.
#[derive(Debug, Default)]
pub(crate) struct Table {
    items: Vec<Arc<str>>,
    ids: HashMap<Arc<str>, u32>,
    bytes: usize,
}

impl Table {
    pub(crate) fn get(&self, id: u32) -> Option<&str> {
        let i = id.checked_sub(1)?;
        self.items.get(i as usize).map(|s| &**s)
    }
    fn find(&self, text: &str) -> Option<u32> {
        self.ids.get(text).copied()
    }
    fn is_full(&self, add: usize, max_bytes: usize) -> bool {
        self.items.len() >= MAX_TABLE || self.bytes + add > max_bytes
    }
    fn push(&mut self, text: &str) -> u32 {
        let shared: Arc<str> = Arc::from(text);
        self.items.push(shared.clone());
        let id = self.items.len() as u32;
        self.bytes += text.len();
        self.ids.insert(shared, id);
        id
    }
    fn clear(&mut self) {
        *self = Self::default();
    }
    /// Keep the newest `live` entries, up to half of each limit so that compaction stays
    /// rare. Returns the new id of every old one, 0 for those dropped.
    fn compact(&mut self, live: &[bool], max_bytes: usize) -> Vec<u32> {
        let old = std::mem::take(&mut self.items);
        let mut keep = vec![false; old.len()];
        let (mut count, mut bytes) = (0, 0);
        for i in (0..old.len()).rev() {
            if !live.get(i).copied().unwrap_or(false) {
                continue;
            }
            if count >= MAX_TABLE / 2 || bytes + old[i].len() > max_bytes / 2 {
                break;
            }
            keep[i] = true;
            count += 1;
            bytes += old[i].len();
        }
        self.clear();
        old.iter()
            .zip(keep)
            .map(|(text, keep)| if keep { self.push(text) } else { 0 })
            .collect()
    }
}

const MAX_RESPONSES: usize = 1 << 16;
const MAX_TABLE: usize = 1 << 16;
const SYNC_TIMEOUT_MS: f32 = 1000.;
/// Output kept to replay a held synchronized update; beyond this the frame is released.
const SYNC_LOG_LIMIT: usize = 1 << 20;

/// Complete emulator state: the active screen, scrollback, modes and host-facing queues.
pub struct TerminalState {
    pub(crate) screen: Screen,
    pub(crate) primary: Option<Screen>,
    pub(crate) history: VecDeque<Row>,
    limit: usize,
    pub(crate) scrolled: u64,
    pub(crate) modes: Modes,
    pub(crate) style: CursorStyle,
    title: Option<String>,
    cwd: Option<String>,
    cwd_host: Option<String>,
    bells: u64,
    parser: Parser,
    pub(crate) responses: Vec<u8>,
    events: Vec<TermEvent>,
    pub(crate) links: Table,
    pub(crate) link: u32,
    pub(crate) clusters: Table,
    /// Counts frames that became visible or were held back.
    view_generation: u64,
    /// Characters REP may still repeat for the current chunk.
    pub(crate) rep_budget: usize,
    dirty: Option<(usize, usize)>,
    pub(crate) palette: Vec<Option<(u8, u8, u8)>>,
    pub(crate) theme_ansi: [(u8, u8, u8); 16],
    pub(crate) theme_fg: (u8, u8, u8),
    pub(crate) theme_bg: (u8, u8, u8),
    pub(crate) clipboard: ClipboardAccess,
    pub(crate) frozen: Option<Box<Frozen>>,
    sync_ms: f32,
    /// Bytes fed since the held frame began (the pending update), for replay.
    pub(crate) sync_log: Vec<u8>,
    /// Offset in the current chunk where the held frame began.
    sync_from: Option<usize>,
    /// Offset of the byte being decoded in the current chunk.
    pub(crate) feed_pos: usize,
    pub(crate) join_next: bool,
    pub(crate) kitty: Vec<u8>,
    /// See [`TerminalState::set_windows_console`].
    pub(crate) windows_console: bool,
}

/// Compatibility name for the emulator state.
pub type TerminalGrid = TerminalState;

impl TerminalState {
    /// New blank screen of `cols`×`rows` cells with 2000 lines of scrollback.
    pub fn new(cols: usize, rows: usize) -> Self {
        let (cols, rows) = clamp_size(cols, rows);
        Self {
            screen: Screen::new(cols, rows),
            primary: None,
            history: VecDeque::new(),
            limit: 2000,
            scrolled: 0,
            modes: Modes::default(),
            style: CursorStyle::default(),
            title: None,
            cwd: None,
            cwd_host: None,
            bells: 0,
            parser: Parser::default(),
            responses: Vec::new(),
            events: Vec::new(),
            links: Table::default(),
            link: 0,
            clusters: Table::default(),
            view_generation: 0,
            rep_budget: 0,
            dirty: Some((0, rows - 1)),
            palette: vec![None; 256],
            theme_ansi: [(0, 0, 0); 16],
            theme_fg: (229, 229, 229),
            theme_bg: (0, 0, 0),
            clipboard: ClipboardAccess::Deny,
            frozen: None,
            sync_ms: 0.,
            sync_log: Vec::new(),
            sync_from: None,
            feed_pos: 0,
            join_next: false,
            kitty: Vec::new(),
            windows_console: false,
        }
    }

    /// Cap on retained scrollback lines. Excess history is dropped immediately.
    pub fn set_scrollback_limit(&mut self, lines: usize) {
        self.limit = lines;
        while self.history.len() > lines {
            self.history.pop_front();
        }
    }
    /// Configured scrollback cap in lines.
    pub fn scrollback_limit(&self) -> usize {
        self.limit
    }
    /// Decode and apply a chunk of program output. Sequences may be split anywhere.
    pub fn feed_bytes(&mut self, bytes: &[u8]) {
        let mut parser = std::mem::take(&mut self.parser);
        self.feed_pos = 0;
        self.sync_from = None;
        // Generous for real use of REP, but stops a few bytes from costing a screenful each.
        self.rep_budget = bytes.len().saturating_mul(32) + 4 * self.cols() * self.rows();
        parser.feed(bytes, self);
        self.parser = parser;
        if self.frozen.is_some() {
            // Set when a new frame began in this chunk, even if one was already held.
            let start = self.sync_from.unwrap_or(0);
            self.sync_log
                .extend_from_slice(&bytes[start.min(bytes.len())..]);
            if self.sync_log.len() > SYNC_LOG_LIMIT {
                // Too much pending output to replay: show it rather than hold it.
                self.release_sync();
            }
        } else {
            self.sync_log.clear();
        }
    }
    /// Stop holding the frame and show the live screen.
    fn release_sync(&mut self) {
        self.modes.sync_output = false;
        self.frozen = None;
        self.sync_log.clear();
        self.view_generation = self.view_generation.wrapping_add(1);
        self.mark_all();
    }
    /// Changes whenever a synchronized frame is shown or a finished one is held back, so a
    /// view knows to repaint even if a new update began in the same batch.
    pub(crate) fn view_generation(&self) -> u64 {
        self.view_generation
    }
    /// Bytes of a sequence the decoder has only seen part of.
    pub(crate) fn partial_input(&self) -> Vec<u8> {
        self.parser.pending()
    }
    /// Says that the program writes through a Windows console (`ConPTY`). That console knows nothing
    /// of the history and paints its own screen again after a new size. So a screen that grows gets
    /// blank rows below. It takes no rows back from the history, or they would be painted over and
    /// lost. A [`super::Snapshot`] keeps this, and a [`crate::Terminal`] with a pseudo-terminal of
    /// this computer sets it by itself.
    pub fn set_windows_console(&mut self, on: bool) {
        self.windows_console = on;
    }

    /// Resize the grid. Primary-screen content reflows to the new width; the alternate screen
    /// is cropped or padded.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = clamp_size(cols, rows);
        if (cols, rows) == (self.cols(), self.rows()) {
            return;
        }
        if let Some(primary) = self.primary.take() {
            let mut primary = primary;
            self.reflow(&mut primary, cols, rows, true);
            self.primary = Some(primary);
            let alt = &mut self.screen;
            Self::crop(alt, cols, rows);
        } else {
            let mut screen = std::mem::replace(&mut self.screen, Screen::new(1, 1));
            self.reflow(&mut screen, cols, rows, true);
            self.screen = screen;
        }
        self.frozen = None;
        self.sync_log.clear();
        self.mark_all();
    }

    fn crop(screen: &mut Screen, cols: usize, rows: usize) {
        let shift = (screen.y + 1).saturating_sub(rows);
        screen.rows.drain(..shift);
        let fill = Cell::default();
        screen.rows.resize_with(rows, || Row::blank(cols, fill));
        for row in &mut screen.rows {
            row.cells.resize(cols, fill);
            // A wide character cut in half at the new edge.
            if let Some(last) = row.cells.last_mut() {
                if last.width == 2 {
                    *last = fill;
                }
            }
            row.wrapped = false;
            row.pad = false;
        }
        screen.cols = cols;
        screen.tabs = default_tabs(cols);
        screen.top = 0;
        screen.bottom = rows - 1;
        screen.saved.y = screen.saved.y.saturating_sub(shift);
        let (x, y) = (screen.x, screen.y - shift);
        screen.goto(x, y);
    }

    /// Re-wrap history and screen of `screen` into `cols`×`rows`, keeping the cursor on its text.
    /// `keep` leaves lines alone that need no wrapping before or after, which most are.
    fn reflow(&mut self, screen: &mut Screen, cols: usize, rows: usize, keep: bool) {
        let fill = Cell::default();
        let hist_len = self.history.len();
        let mut src: Vec<Row> = self.history.drain(..).collect();
        let mut live: Vec<Row> = screen.rows.drain(..).collect();
        // Blank rows below the cursor are not content: they are re-padded afterwards.
        while live.len() > screen.y + 1
            && live
                .last()
                .is_some_and(|r| !r.wrapped && r.cells.iter().all(|c| *c == fill))
        {
            live.pop();
        }
        src.append(&mut live);
        let cursor_row = hist_len + screen.y;
        let mut out: Vec<Row> = Vec::new();
        let mut cursor = (0usize, 0usize);
        let mut pending = false;
        // Where the first row of the old screen went.
        let mut first_live = 0;
        let mut i = 0;
        while i < src.len() {
            if i == hist_len {
                first_live = out.len();
            }
            if keep && i != cursor_row && src[i].fits(cols) {
                let mut row = std::mem::take(&mut src[i]);
                row.cells.truncate(cols);
                row.pad = false;
                out.push(row);
                i += 1;
                continue;
            }
            // Gather one logical line.
            let mut cells: Vec<Cell> = Vec::new();
            let mut cursor_idx = None;
            loop {
                let row = &src[i];
                let mut n = row.cells.len();
                if row.pad && row.wrapped {
                    n = n.saturating_sub(1);
                }
                if i == cursor_row {
                    // At the right margin the cursor still sits on the last character,
                    // but the next output belongs just after it.
                    cursor_idx = Some(cells.len() + screen.x + usize::from(screen.pending));
                }
                if i == hist_len {
                    first_live = out.len() + cells.len() / cols;
                }
                cells.extend_from_slice(&row.cells[..n]);
                i += 1;
                if !row.wrapped || i >= src.len() {
                    break;
                }
            }
            // Trim trailing default blanks, but keep everything up to the cursor.
            let keep = cursor_idx.map_or(0, |c| c + 1);
            while cells.len() > keep && cells.last().is_some_and(|c| *c == fill) {
                cells.pop();
            }
            let mut row = Row::blank(0, fill);
            let mut col = 0;
            let mut placed_cursor = cursor_idx.is_none();
            let mut idx = 0;
            // A cursor past the last cell is placed below, after wrapping the text.
            while idx < cells.len() {
                if cursor_idx == Some(idx) && !placed_cursor {
                    // A wide unit under the cursor may still wrap; handled below.
                    placed_cursor = true;
                    let w = cells
                        .get(idx)
                        .map_or(1, |c| usize::from(c.width.max(1)).min(cols));
                    if col + w > cols && col > 0 {
                        // Cursor cell wraps first.
                        let pad = cols - col;
                        if pad > 0 {
                            row.cells.push(fill);
                            row.pad = true;
                        }
                        row.wrapped = true;
                        out.push(std::mem::replace(&mut row, Row::blank(0, fill)));
                        col = 0;
                    }
                    cursor = (col, out.len());
                    if col >= cols {
                        cursor = (cols - 1, out.len());
                        pending = true;
                    }
                }
                let mut cell = cells[idx];
                idx += 1;
                if cell.width == 0 {
                    continue;
                }
                // A one-column grid holds a wide character in a single cell.
                let w = usize::from(cell.width).min(cols);
                cell.width = w as u8;
                if col + w > cols {
                    if cols - col == 1 {
                        row.cells.push(fill);
                        row.pad = true;
                    }
                    row.wrapped = true;
                    row.cells.resize(cols.min(row.cells.len().max(col)), fill);
                    out.push(std::mem::replace(&mut row, Row::blank(0, fill)));
                    col = 0;
                    if cursor_idx == Some(idx - 1) && placed_cursor {
                        cursor = (0, out.len());
                    }
                }
                row.cells.push(cell);
                if w == 2 {
                    row.cells.push(Cell {
                        ch: ' ',
                        width: 0,
                        ..cell
                    });
                }
                col += w;
                // The second half of a wide character is no more text to come.
                if col == cols && cells[idx..].iter().any(|c| c.width != 0) {
                    row.wrapped = true;
                    out.push(std::mem::replace(&mut row, Row::blank(0, fill)));
                    col = 0;
                }
            }
            if cursor_idx.is_some() && !placed_cursor {
                cursor = (col.min(cols - 1), out.len());
            }
            if col == cols && cursor_idx == Some(cells.len()) {
                // Cursor just past a full row: stay on it with a pending wrap.
                cursor = (cols - 1, out.len());
                pending = true;
            }
            out.push(row);
        }
        for row in &mut out {
            row.cells.resize(cols, fill);
        }
        let mut top = out.len().saturating_sub(rows);
        if self.windows_console {
            top = top.max(first_live);
        }
        let top = top.min(cursor.1);
        let cursor_y = cursor.1 - top;
        let mut screen_rows: VecDeque<Row> = out.drain(top..).collect();
        screen_rows.truncate(rows);
        while screen_rows.len() < rows {
            screen_rows.push_back(Row::blank(cols, fill));
        }
        let lost = out.len().saturating_sub(self.limit);
        self.history = out.into_iter().skip(lost).collect();
        let (saved_x, saved_y) = (screen.saved.x, screen.saved.y);
        screen.rows = screen_rows;
        screen.cols = cols;
        screen.tabs = default_tabs(cols);
        screen.top = 0;
        screen.bottom = rows - 1;
        screen.saved.x = saved_x.min(cols - 1);
        screen.saved.y = saved_y.min(rows - 1);
        screen.goto(cursor.0, cursor_y);
        screen.pending = pending;
    }

    /// Number of columns.
    pub fn cols(&self) -> usize {
        self.screen.cols
    }
    /// Number of rows on the active screen.
    pub fn rows(&self) -> usize {
        self.screen.rows.len()
    }
    /// Cursor column and row on the active screen.
    pub fn cursor(&self) -> Position {
        (self.screen.x, self.screen.y)
    }
    /// Whether the program wants the cursor shown.
    pub fn cursor_visible(&self) -> bool {
        self.modes.cursor_visible
    }
    /// Cursor shape selected with DECSCUSR.
    pub fn cursor_style(&self) -> CursorStyle {
        self.style
    }
    /// Whether the cursor should blink (DECSCUSR odd values and mode 12).
    pub fn cursor_blink(&self) -> bool {
        self.modes.cursor_blink
    }
    /// Bracketed paste (mode 2004).
    pub fn bracketed_paste(&self) -> bool {
        self.modes.bracketed_paste
    }
    /// Current terminal modes.
    pub fn modes(&self) -> &Modes {
        &self.modes
    }
    /// Title set with OSC 0 or 2.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
    /// Working directory reported with OSC 7, as a path.
    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }
    /// Host named by the last OSC 7 report, when it was neither empty nor `localhost`.
    /// Shells send their own host name, so a host that is not this machine means
    /// [`Self::cwd`] is a path on another one.
    pub fn cwd_host(&self) -> Option<&str> {
        self.cwd_host.as_deref()
    }
    /// Number of bell characters received.
    pub fn bell_count(&self) -> u64 {
        self.bells
    }
    /// Whether the alternate screen is active.
    pub fn is_alternate(&self) -> bool {
        self.primary.is_some()
    }
    /// Lines of scrollback that can be viewed: none while the alternate screen is active.
    pub fn scrollback_len(&self) -> usize {
        if self.primary.is_some() {
            0
        } else {
            self.history.len()
        }
    }
    /// Kitty keyboard protocol flags currently in force.
    pub fn kitty_flags(&self) -> u8 {
        self.kitty.last().copied().unwrap_or(0)
    }
    /// Choose which OSC 52 operations the program may perform. Denied by default.
    pub fn set_clipboard_access(&mut self, access: ClipboardAccess) {
        self.clipboard = access;
    }
    /// Colors the terminal reports for OSC 4/10/11 queries: the 16 ANSI slots, foreground and
    /// background, in sRGB.
    pub fn set_theme_colors(
        &mut self,
        ansi: [(u8, u8, u8); 16],
        fg: (u8, u8, u8),
        bg: (u8, u8, u8),
    ) {
        self.theme_ansi = ansi;
        self.theme_fg = fg;
        self.theme_bg = bg;
    }
    /// Palette entry overridden by the program with OSC 4, if any.
    pub fn palette_override(&self, index: u8) -> Option<(u8, u8, u8)> {
        self.palette[usize::from(index)]
    }
    /// Take bytes the terminal must send back to the program (DA, DSR, mode reports, ...).
    pub fn take_responses(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.responses)
    }
    /// Take pending host events in the order they occurred.
    pub fn take_events(&mut self) -> Vec<TermEvent> {
        std::mem::take(&mut self.events)
    }
    /// Answer a [`TermEvent::ClipboardRead`] with the clipboard contents.
    ///
    /// Contents too large to send are answered with an empty reply, so the program does not
    /// wait forever.
    pub fn reply_clipboard(&mut self, text: &str) {
        // Base64 grows by a third; the framing takes a few bytes more.
        let fits = text.len() < MAX_RESPONSES
            && self.responses.len() + text.len().div_ceil(3) * 4 + 16 <= MAX_RESPONSES;
        let data = if fits {
            crate::ipc::base64_encode(text.as_bytes())
        } else {
            String::new()
        };
        self.reply(&format!("\x1b]52;c;{data}\x1b\\"));
    }
    /// Take the inclusive range of screen rows changed since the last call.
    pub fn take_damage(&mut self) -> Option<std::ops::RangeInclusive<usize>> {
        self.dirty.take().map(|(a, b)| a..=b.min(self.rows() - 1))
    }
    /// Whether any row changed since the last [`Self::take_damage`].
    pub fn has_damage(&self) -> bool {
        self.dirty.is_some()
    }
    /// Advance the synchronized-output watchdog by `dt_ms`. Returns whether the display changed.
    pub fn tick(&mut self, dt_ms: f32) -> bool {
        if self.frozen.is_none() {
            return false;
        }
        self.sync_ms += dt_ms;
        if self.sync_ms >= SYNC_TIMEOUT_MS {
            self.release_sync();
            return true;
        }
        false
    }
    /// Whether a synchronized-output frame is being held back.
    pub fn is_synchronized(&self) -> bool {
        self.frozen.is_some()
    }

    pub(crate) fn mark(&mut self, y: usize) {
        self.dirty = Some(match self.dirty {
            Some((a, b)) => (a.min(y), b.max(y)),
            None => (y, y),
        });
    }
    pub(crate) fn mark_all(&mut self) {
        self.dirty = Some((0, self.rows() - 1));
    }
    pub(crate) fn reply(&mut self, text: &str) {
        if self.responses.len() + text.len() <= MAX_RESPONSES {
            self.responses.extend_from_slice(text.as_bytes());
        }
    }
    pub(crate) fn push_event(&mut self, event: TermEvent) {
        // A full queue still has to deliver the latest title and directory.
        if self.events.len() >= 1024 && matches!(event, TermEvent::Title(_) | TermEvent::Cwd(_)) {
            let kind = std::mem::discriminant(&event);
            if let Some(i) = self
                .events
                .iter()
                .rposition(|e| std::mem::discriminant(e) == kind)
            {
                self.events.remove(i);
            }
        }
        if self.events.len() < 1024 {
            self.events.push(event);
        }
    }
    pub(crate) fn set_title(&mut self, title: String) {
        self.title = Some(title.clone());
        self.push_event(TermEvent::Title(title));
    }
    pub(crate) fn set_cwd(&mut self, host: String, path: String) {
        self.cwd_host = (!host.is_empty() && host != "localhost").then_some(host);
        self.cwd = Some(path.clone());
        self.push_event(TermEvent::Cwd(path));
    }

    /// Cell on the active screen.
    pub fn cell(&self, col: usize, row: usize) -> Option<&Cell> {
        self.screen.rows.get(row)?.cells.get(col)
    }
    /// Text of the combining marks and joined parts attached to `cell`.
    pub fn cluster(&self, cell: &Cell) -> &str {
        self.clusters.get(cell.cluster).unwrap_or("")
    }
    /// Target of the OSC 8 hyperlink covering `cell`.
    pub fn hyperlink(&self, cell: &Cell) -> Option<&str> {
        self.links.get(cell.link)
    }
    /// Active screen line with trailing blank cells removed.
    pub fn line_text(&self, row: usize) -> String {
        self.screen
            .rows
            .get(row)
            .map_or_else(String::new, |r| self.row_text(&r.cells))
    }
    /// Scrollback text, starting from the oldest row.
    pub fn history_line(&self, row: usize) -> Option<String> {
        if row >= self.scrollback_len() {
            return None;
        }
        self.history.get(row).map(|r| self.row_text(&r.cells))
    }
    /// Visible screen as text, one line per row, trailing blank rows removed.
    pub fn screen_text(&self) -> String {
        let mut lines: Vec<String> = (0..self.rows()).map(|r| self.line_text(r)).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }
    /// Scrollback as text, oldest first, with soft-wrapped rows joined.
    pub fn scrollback_text(&self) -> String {
        self.join_rows(0..self.scrollback_len())
    }
    /// Scrollback followed by the screen, with soft-wrapped rows joined.
    pub fn all_text(&self) -> String {
        let total = self.scrollback_len() + self.rows();
        let mut text = self.join_rows(0..total);
        while text.ends_with('\n') {
            text.pop();
        }
        text
    }
    fn join_rows(&self, range: std::ops::Range<usize>) -> String {
        let mut out = String::new();
        for y in range {
            let row = self.line(y);
            out.push_str(&self.row_text(&row.cells));
            if !row.wrapped {
                out.push('\n');
            }
        }
        out
    }
    /// Extract an inclusive range of active screen cells, in either direction.
    pub fn selected_text(&self, a: Position, b: Position) -> String {
        let translate = |(x, y): Position| (x, self.scrollback_len() + y.min(self.rows() - 1));
        self.extract(translate(a), translate(b))
    }
    /// Row `y` counting scrollback first.
    pub(crate) fn line(&self, y: usize) -> &Row {
        let h = self.scrollback_len();
        if y < h {
            &self.history[y]
        } else {
            &self.screen.rows[(y - h).min(self.screen.rows.len() - 1)]
        }
    }
    /// Cells of absolute row `y` (scrollback first). Returns the frozen frame while a
    /// synchronized update is pending and the row is on screen.
    pub fn view_row(&self, y: usize) -> &[Cell] {
        if let Some(f) = &self.frozen {
            let h = self.scrollback_len();
            if y >= h {
                let i = (y - h).min(f.screen.rows.len() - 1);
                return &f.screen.rows[i].cells;
            }
        }
        &self.line(y).cells
    }
    /// Whether absolute row `y` soft-wraps into the next row.
    pub fn row_wraps(&self, y: usize) -> bool {
        self.line(y).wrapped
    }
    /// Cursor position and visibility as last painted (the frozen frame during sync).
    pub fn view_cursor(&self) -> (Position, bool) {
        match &self.frozen {
            Some(f) => ((f.screen.x, f.screen.y), f.modes.cursor_visible),
            None => (self.cursor(), self.modes.cursor_visible),
        }
    }
    pub(crate) fn row_text(&self, cells: &[Cell]) -> String {
        self.cells_text(cells, true)
    }
    /// Text of `cells`; `trim` drops trailing blanks (not for rows that soft-wrap).
    pub(crate) fn cells_text(&self, cells: &[Cell], trim: bool) -> String {
        let end = if trim {
            cells
                .iter()
                .rposition(|c| c.width != 0 && (c.ch != ' ' || c.cluster != 0))
                .map_or(0, |i| i + 1)
        } else {
            cells.len()
        };
        let mut out = String::new();
        for c in &cells[..end] {
            if c.width != 0 {
                out.push(c.ch);
                out.push_str(self.cluster(c));
            }
        }
        out
    }
    /// Text between two absolute positions, inclusive, in reading order.
    pub(crate) fn extract(&self, a: Position, b: Position) -> String {
        let (a, b) = ordered(a, b);
        let last = self.scrollback_len() + self.rows() - 1;
        let mut out = String::new();
        for y in a.1.min(last)..=b.1.min(last) {
            let row = self.line(y);
            let n = row.cells.len();
            let from = if y == a.1 { a.0.min(n) } else { 0 };
            let to = if y == b.1 { (b.0 + 1).min(n) } else { n };
            let mut slice = &row.cells[from..to];
            if row.pad && row.wrapped && to == n {
                slice = &slice[..slice.len().saturating_sub(1)];
            }
            if y != b.1 && row.wrapped {
                out.push_str(&self.cells_text(slice, false));
            } else {
                out.push_str(&self.cells_text(slice, true));
                if y != b.1 {
                    out.push('\n');
                }
            }
        }
        out
    }

    // ---- printing -------------------------------------------------------------------------

    fn intern_cluster(&mut self, text: &str) -> u32 {
        if let Some(id) = self.clusters.find(text) {
            return id;
        }
        if self.clusters.is_full(text.len(), CLUSTER_TABLE_BYTES) {
            self.compact_clusters();
        }
        self.clusters.push(text)
    }
    pub(crate) fn intern_link(&mut self, uri: &str) -> u32 {
        if let Some(id) = self.links.find(uri) {
            return id;
        }
        if self.links.is_full(uri.len(), LINK_TABLE_BYTES) {
            self.compact_links();
        }
        self.links.push(uri)
    }

    /// Every cell anything can still show: history, both screens and a held frame.
    fn for_each_cell(&mut self, mut f: impl FnMut(&mut Cell)) {
        let mut visit = |row: &mut Row| row.cells.iter_mut().for_each(&mut f);
        self.history.iter_mut().for_each(&mut visit);
        self.screen.rows.iter_mut().for_each(&mut visit);
        if let Some(primary) = &mut self.primary {
            primary.rows.iter_mut().for_each(&mut visit);
        }
        if let Some(frozen) = &mut self.frozen {
            frozen.screen.rows.iter_mut().for_each(&mut visit);
            if let Some(primary) = &mut frozen.primary {
                primary.rows.iter_mut().for_each(&mut visit);
            }
        }
    }
    fn compact_clusters(&mut self) {
        let mut live = vec![false; self.clusters.items.len()];
        self.for_each_cell(|c| {
            if let Some(used) = live.get_mut((c.cluster as usize).wrapping_sub(1)) {
                *used = true;
            }
        });
        let map = self.clusters.compact(&live, CLUSTER_TABLE_BYTES);
        self.for_each_cell(|c| c.cluster = remap(&map, c.cluster));
    }
    fn compact_links(&mut self) {
        let mut live = vec![false; self.links.items.len()];
        let held = self.frozen.as_ref().map_or(0, |f| f.link);
        for id in [self.link, held] {
            if let Some(used) = live.get_mut((id as usize).wrapping_sub(1)) {
                *used = true;
            }
        }
        self.for_each_cell(|c| {
            if let Some(used) = live.get_mut((c.link as usize).wrapping_sub(1)) {
                *used = true;
            }
        });
        let map = self.links.compact(&live, LINK_TABLE_BYTES);
        self.for_each_cell(|c| c.link = remap(&map, c.link));
        self.link = remap(&map, self.link);
        if let Some(frozen) = &mut self.frozen {
            frozen.link = remap(&map, frozen.link);
        }
    }

    fn map_charset(&self, ch: char) -> char {
        let s = &self.screen;
        if s.sets[s.shift] && ('\x5f'..='\x7e').contains(&ch) {
            const GRAPHICS: [char; 32] = [
                '\u{a0}', '◆', '▒', '␉', '␌', '␍', '␊', '°', '±', '␤', '␋', '┘', '┐', '┌', '└',
                '┼', '⎺', '⎻', '─', '⎼', '⎽', '├', '┤', '┴', '┬', '│', '≤', '≥', 'π', '≠', '£',
                '·',
            ];
            return GRAPHICS[ch as usize - 0x5f];
        }
        ch
    }

    /// Attach a zero-width `mark` to the character left of the cursor.
    fn attach(&mut self, mark: char) {
        let s = &self.screen;
        let mut px = if s.pending {
            s.x
        } else if s.x > 0 {
            s.x - 1
        } else {
            return;
        };
        let y = s.y;
        if s.rows[y].cells[px].width == 0 && px > 0 {
            px -= 1;
        }
        let cell = s.rows[y].cells[px];
        if cell.ch == ' ' && cell.cluster == 0 && cell.width == 1 && mark != '\u{200d}' {
            return;
        }
        let mut text = self.cluster(&cell).to_string();
        if text.len() + mark.len_utf8() > MAX_CLUSTER_BYTES {
            self.join_next = mark == '\u{200d}';
            return;
        }
        text.push(mark);
        let id = self.intern_cluster(&text);
        let cols = self.screen.cols;
        let widen = mark == '\u{fe0f}' && cell.width == 1 && takes_emoji_presentation(cell.ch);
        let s = &mut self.screen;
        let row = &mut s.rows[y];
        row.cells[px].cluster = id;
        if widen && px + 1 < cols {
            row.cells[px].width = 2;
            row.cells[px + 1] = Cell {
                ch: ' ',
                width: 0,
                ..row.cells[px]
            };
            row.cells[px + 1].cluster = 0;
            if s.x == px + 1 && !s.pending {
                s.x = px + 2;
                if s.x >= cols {
                    s.x = cols - 1;
                    s.pending = true;
                }
            }
            // The cell taken over may have headed another wide character.
            self.fix_orphans_row(y);
        }
        self.join_next = mark == '\u{200d}';
        self.mark(y);
    }

    /// Print one character at the cursor.
    pub(crate) fn print(&mut self, ch: char) {
        // C1 controls are never text: a copy or snapshot could execute them elsewhere.
        if ('\u{80}'..='\u{9f}').contains(&ch) {
            return;
        }
        let ch = self.map_charset(ch);
        let mut w = char_width(ch);
        let regional = ('\u{1f1e6}'..='\u{1f1ff}').contains(&ch);
        if w == 0 {
            self.attach(ch);
            return;
        }
        if self.join_next {
            self.join_next = false;
            // Only emoji join; other text after a joiner is printed.
            if w == 2 || takes_emoji_presentation(ch) {
                self.attach(ch);
                return;
            }
        }
        if regional && self.try_join_flag(ch) {
            return;
        }
        let cols = self.screen.cols;
        if self.screen.pending {
            if self.modes.autowrap {
                self.wrap_line();
            }
            self.screen.pending = false;
        }
        if w == 2 && cols == 1 {
            w = 1;
        }
        if w == 2 && self.screen.x + 2 > cols {
            if self.modes.autowrap {
                let s = &mut self.screen;
                let y = s.y;
                if s.x < cols {
                    let blank = Cell::default();
                    s.rows[y].cells[s.x] = blank;
                    s.rows[y].pad = true;
                }
                self.wrap_line();
            } else {
                w = 1;
            }
        }
        let insert = self.modes.insert;
        let link = self.link;
        let s = &mut self.screen;
        let (x, y) = (s.x, s.y);
        let row = &mut s.rows[y];
        if insert {
            let cells = &mut row.cells[x..];
            let n = w.min(cells.len());
            cells.rotate_right(n);
        }
        // Overwriting half of a wide character blanks the other half.
        if row.cells[x].width == 0 && x > 0 {
            row.cells[x - 1] = Cell {
                bg: row.cells[x - 1].bg,
                ..Cell::default()
            };
        }
        if row.cells[x].width == 2 && x + 1 < cols {
            row.cells[x + 1] = Cell {
                bg: row.cells[x + 1].bg,
                ..Cell::default()
            };
        }
        let mut cell = Cell {
            ch,
            width: w as u8,
            link,
            cluster: 0,
            ..s.pen
        };
        cell.link = link;
        row.cells[x] = cell;
        if w == 2 {
            if x + 2 < cols && row.cells[x + 2].width == 0 {
                row.cells[x + 2] = Cell {
                    bg: row.cells[x + 2].bg,
                    ..Cell::default()
                };
            }
            row.cells[x + 1] = Cell {
                ch: ' ',
                width: 0,
                ..cell
            };
        }
        s.x = x + w;
        if s.x >= cols {
            s.x = cols - 1;
            s.pending = true;
        }
        if insert {
            // Shifting can split a wide character anywhere to the right.
            self.fix_orphans_row(y);
        }
        self.mark(y);
    }

    fn try_join_flag(&mut self, ch: char) -> bool {
        let s = &self.screen;
        let px = if s.pending {
            s.x
        } else {
            s.x.saturating_sub(1)
        };
        if !s.pending && s.x == 0 {
            return false;
        }
        let cell = s.rows[s.y].cells[px];
        let cell = if cell.width == 0 && px > 0 {
            s.rows[s.y].cells[px - 1]
        } else {
            cell
        };
        if !('\u{1f1e6}'..='\u{1f1ff}').contains(&cell.ch) || cell.cluster != 0 {
            return false;
        }
        // Only the second regional indicator of a pair joins.
        let y = s.y;
        let mut hx = px;
        if s.rows[y].cells[hx].width == 0 {
            hx -= 1;
        }
        if hx > 0 {
            let before = s.rows[y].cells[hx - 1];
            if ('\u{1f1e6}'..='\u{1f1ff}').contains(&before.ch) && before.cluster == 0 {
                return false;
            }
        }
        let id = self.intern_cluster(ch.encode_utf8(&mut [0; 4]));
        let cols = self.screen.cols;
        let s = &mut self.screen;
        let row = &mut s.rows[y];
        row.cells[hx].cluster = id;
        if row.cells[hx].width == 1 && hx + 1 < cols {
            row.cells[hx].width = 2;
            row.cells[hx + 1] = Cell {
                ch: ' ',
                width: 0,
                ..row.cells[hx]
            };
            row.cells[hx + 1].cluster = 0;
            if s.x == hx + 1 && !s.pending {
                s.x = hx + 2;
                if s.x >= cols {
                    s.x = cols - 1;
                    s.pending = true;
                }
            }
            self.fix_orphans_row(y);
        }
        self.mark(y);
        true
    }

    fn wrap_line(&mut self) {
        let y = self.screen.y;
        self.screen.rows[y].wrapped = true;
        self.screen.x = 0;
        self.screen.pending = false;
        self.index();
    }

    // ---- cursor movement and scrolling ------------------------------------------------------

    /// Bounds of the cursor's vertical movement: the margins in origin mode, else the screen.
    pub(crate) fn vertical_bounds(&self) -> (usize, usize) {
        if self.modes.origin {
            (self.screen.top, self.screen.bottom)
        } else {
            (0, self.rows() - 1)
        }
    }
    /// Absolute cursor positioning with 0-based `row`/`col`, relative to the margins in origin mode.
    pub(crate) fn goto_origin(&mut self, col: usize, row: usize) {
        let (lo, hi) = self.vertical_bounds();
        let y = (lo + row).min(hi);
        self.screen.goto(col, y);
    }
    pub(crate) fn index(&mut self) {
        let s = &mut self.screen;
        s.pending = false;
        if s.y == s.bottom {
            let top = s.top;
            self.scroll_up(top, 1, true);
        } else if s.y + 1 < s.rows.len() {
            s.y += 1;
        }
    }
    pub(crate) fn reverse_index(&mut self) {
        let s = &mut self.screen;
        s.pending = false;
        if s.y == s.top {
            let top = s.top;
            self.scroll_down(top, 1);
        } else {
            s.y = s.y.saturating_sub(1);
        }
    }

    /// Scroll rows `top..=bottom` up by `count`; rows leaving a full primary screen enter history.
    pub(crate) fn scroll_up(&mut self, top: usize, count: usize, record: bool) {
        let s = &mut self.screen;
        let bottom = s.bottom;
        let count = count.min(bottom + 1 - top);
        let save = record
            && self.primary.is_none()
            && top == 0
            && bottom + 1 == s.rows.len()
            && self.limit > 0;
        let blank = s.blank();
        let cols = s.cols;
        for _ in 0..count {
            let Some(mut row) = s.rows.remove(top) else {
                return;
            };
            if save {
                row.pad = row.pad && row.wrapped;
                self.scrolled = self.scrolled.wrapping_add(1);
                self.history.push_back(row);
                row = if self.history.len() > self.limit {
                    self.history.pop_front().unwrap_or_default()
                } else {
                    Row::default()
                };
            }
            row.cells.clear();
            row.cells.resize(cols, blank);
            row.wrapped = false;
            row.pad = false;
            s.rows.insert(bottom, row);
        }
        let (a, b) = (top, bottom);
        self.mark(a);
        self.mark(b);
    }
    pub(crate) fn scroll_down(&mut self, top: usize, count: usize) {
        let s = &mut self.screen;
        let bottom = s.bottom;
        let count = count.min(bottom + 1 - top);
        let blank = s.blank();
        let cols = s.cols;
        for _ in 0..count {
            let Some(mut row) = s.rows.remove(bottom) else {
                return;
            };
            row.cells.clear();
            row.cells.resize(cols, blank);
            row.wrapped = false;
            row.pad = false;
            s.rows.insert(top, row);
        }
        self.mark(top);
        self.mark(bottom);
    }

    // ---- screens ---------------------------------------------------------------------------

    pub(crate) fn enter_alternate(&mut self, save_cursor: bool) {
        if self.primary.is_some() {
            return;
        }
        if save_cursor {
            self.save_cursor();
        }
        let (cols, rows) = (self.cols(), self.rows());
        let mut alt = Screen::new(cols, rows);
        alt.pen = self.screen.pen;
        self.primary = Some(std::mem::replace(&mut self.screen, alt));
        self.mark_all();
    }
    pub(crate) fn leave_alternate(&mut self, restore_cursor: bool) {
        if let Some(primary) = self.primary.take() {
            self.screen = primary;
            if restore_cursor {
                self.restore_cursor();
            }
            self.mark_all();
        }
    }
    pub(crate) fn save_cursor(&mut self) {
        let s = &mut self.screen;
        s.saved = Saved {
            x: s.x,
            y: s.y,
            pen: s.pen,
            pending: s.pending,
            origin: self.modes.origin,
            sets: s.sets,
            shift: s.shift,
        };
    }
    pub(crate) fn restore_cursor(&mut self) {
        let s = &mut self.screen;
        let v = s.saved;
        s.pen = v.pen;
        s.sets = v.sets;
        s.shift = v.shift;
        self.modes.origin = v.origin;
        let s = &mut self.screen;
        let y = if v.origin {
            v.y.clamp(s.top, s.bottom)
        } else {
            v.y
        };
        s.goto(v.x, y);
        s.pending = v.pending && s.x == s.cols - 1;
    }
    pub(crate) fn begin_sync(&mut self, on: bool) {
        self.modes.sync_output = on;
        if on {
            if self.frozen.is_none() {
                self.frozen = Some(Box::new(Frozen {
                    screen: self.screen.clone(),
                    primary: self.primary.clone(),
                    modes: Modes {
                        sync_output: false,
                        ..self.modes
                    },
                    style: self.style,
                    history_len: self.history.len(),
                    scrolled: self.scrolled,
                    link: self.link,
                }));
                if self.dirty.is_some() {
                    // What is being held back has not been painted yet.
                    self.view_generation = self.view_generation.wrapping_add(1);
                }
                self.sync_log.clear();
                self.sync_from = Some(self.feed_pos + 1);
                // A repeated begin must not restart the watchdog.
                self.sync_ms = 0.;
            }
        } else {
            if self.frozen.take().is_some() {
                self.view_generation = self.view_generation.wrapping_add(1);
            }
            self.sync_log.clear();
            self.mark_all();
        }
    }

    /// Full reset (RIS): clears screen, history, modes and tab stops.
    pub(crate) fn reset(&mut self) {
        let (cols, rows) = (self.cols(), self.rows());
        self.primary = None;
        self.screen = Screen::new(cols, rows);
        self.history.clear();
        self.modes = Modes::default();
        self.style = CursorStyle::default();
        self.link = 0;
        self.links.clear();
        self.clusters.clear();
        self.title = None;
        self.palette = vec![None; 256];
        self.kitty.clear();
        self.frozen = None;
        self.join_next = false;
        self.mark_all();
    }
    pub(crate) fn bell(&mut self) {
        self.bells += 1;
        self.push_event(TermEvent::Bell);
    }
}

fn remap(map: &[u32], id: u32) -> u32 {
    id.checked_sub(1)
        .and_then(|i| map.get(i as usize))
        .copied()
        .unwrap_or(0)
}

pub(crate) fn ordered(a: Position, b: Position) -> (Position, Position) {
    if (a.1, a.0) <= (b.1, b.0) {
        (a, b)
    } else {
        (b, a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combining_marks_and_links_stay_bounded() {
        let mut t = TerminalState::new(10, 3);
        t.feed_bytes(b"a");
        t.feed_bytes("\u{301}".repeat(200_000).as_bytes());
        assert!(t.clusters.bytes <= MAX_CLUSTER_BYTES * MAX_CLUSTER_BYTES);
        assert!(t.cluster(&t.screen.rows[0].cells[0]).len() <= MAX_CLUSTER_BYTES);
        for i in 0..70_000 {
            t.feed_bytes(format!("\r\x1b]8;;https://example.com/{i}\x07x").as_bytes());
        }
        assert!(t.links.items.len() <= MAX_TABLE && t.links.bytes <= LINK_TABLE_BYTES);
        let cell = t.screen.rows[0].cells[0];
        assert_eq!(t.hyperlink(&cell), Some("https://example.com/69999"));
        t.feed_bytes(b"\x1bc");
        assert_eq!((t.clusters.bytes, t.links.bytes), (0, 0));
    }

    #[test]
    fn a_line_that_ends_with_a_wide_character_at_the_edge_gets_no_empty_line_below() {
        let mut t = TerminalState::new(10, 4);
        t.feed_bytes("ab好\r\nnext".as_bytes());
        t.resize(4, 4);
        let shown = [t.line_text(0), t.line_text(1)];
        assert_eq!(shown, ["ab好", "next"]);
    }

    #[test]
    fn a_terminal_behind_a_windows_console_loses_no_line_when_it_grows() {
        let all: Vec<_> = (1..=9).map(|n| format!("line {n}")).collect();
        let mut t = TerminalState::new(12, 4);
        t.set_windows_console(true);
        t.feed_bytes(all.join("\r\n").as_bytes());
        // A view that joins later knows it from the snapshot.
        let mut view = TerminalState::restore(&t.serialize(), 100);
        for t in [&mut t, &mut view] {
            for (cols, rows, first) in [(12, 7, 6), (12, 2, 8), (20, 6, 8)] {
                t.resize(cols, rows);
                // What the console still knows, from the top of its screen.
                let screen = all[first - 1..].join("\x1b[K\r\n");
                t.feed_bytes(format!("\x1b[H{screen}\x1b[J").as_bytes());
                let text: Vec<_> = t.history.iter().chain(&t.screen.rows).collect();
                let text = text
                    .iter()
                    .map(|r| r.cells.iter().map(|c| c.ch).collect::<String>());
                let text: Vec<_> = text.map(|l| l.trim_end().to_owned()).collect();
                let written: Vec<_> = text.iter().filter(|l| !l.is_empty()).cloned().collect();
                assert_eq!(written, all, "{cols}x{rows}");
            }
        }
    }

    /// Lines that keep their place while the width changes end up as if every one was wrapped anew.
    #[test]
    fn a_new_width_keeps_short_lines_and_wraps_the_same() {
        let mut seed = 7_u64;
        let mut next = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % below
        };
        for round in 0..60 {
            let (cols, rows) = (2 + next(40) as usize, 2 + next(8) as usize);
            let mut text = String::new();
            for _ in 0..80 {
                for _ in 0..next(60) {
                    let word = ["a", " ", "好", "e\u{301}", "\x1b[41m \x1b[0m", "\x1b[3C"];
                    text.push_str(word[next(6) as usize]);
                }
                text.push_str("\r\n");
            }
            text.push_str(["$ ", "\x1b[2A", "好\x1b[D"][round % 3]);
            let mut both = [cols; 2].map(|cols| TerminalState::new(cols, rows));
            both.iter_mut().for_each(|t| t.feed_bytes(text.as_bytes()));
            let [t, slow] = &mut both;
            for _ in 0..4 {
                let (cols, rows) = (1 + next(50) as usize, 1 + next(9) as usize);
                if (cols, rows) == (t.cols(), t.rows()) {
                    continue;
                }
                let mut screen = std::mem::replace(&mut slow.screen, Screen::new(1, 1));
                slow.reflow(&mut screen, cols, rows, false);
                slow.screen = screen;
                t.resize(cols, rows);
                assert_eq!(t.history, slow.history, "{cols} columns");
                assert_eq!(t.screen.rows, slow.screen.rows, "{cols} columns");
                assert_eq!(t.cursor(), slow.cursor(), "{cols} columns");
            }
        }
    }

    #[test]
    fn repeat_is_bounded_by_the_input() {
        let mut t = TerminalState::new(80, 24);
        let bytes = format!("x{}", "\x1b[65535b".repeat(1000));
        t.feed_bytes(bytes.as_bytes());
        let most = (bytes.len() * 32 + 4 * 80 * 24) / 80 + 1;
        assert!(t.scrolled <= most as u64, "{} lines", t.scrolled);
    }
}
