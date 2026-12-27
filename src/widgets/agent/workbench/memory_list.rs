//! [`MemoryList`]: what an agent remembers about a person, for that person to look after.
use super::super::common::{
    Chrome, Doc, Field, Metrics, Model, Shell, Stop, metrics, model_widget,
};
use super::marked::{Mark, line_count, line_ends, marked, matches_in};
use super::{
    MAX_TEXT, announce, bounded, button_row, count, distinct, flat, one_line, search_field,
    status_line, target_gap, width_of,
};
use crate::{
    AccessRole, Event, EventResponse, FontWeight, Key, Point, Rect, Semantics, UiContext, font,
    widgets::{ButtonVariant, TextBox},
};
use std::{cell::OnceCell, collections::VecDeque};

/// Memories shown before "Show more".
const PAGE: usize = 40;
/// Longest text the editor accepts, in bytes. A memory that is longer already may stay as long.
const MAX_MEMORY: usize = 4000;
/// How long a forgotten memory can be brought back.
const UNDO_MS: f32 = 8000.;

const SEARCH: u64 = 1;
const EDITOR: u64 = 2;
const SAVE: u64 = 3;
const CANCEL: u64 = 4;
const EDIT: u64 = 5;
const FORGET: u64 = 6;
const MORE: u64 = 7;
const SUMMARY: u64 = 8;
const DETAIL: u64 = 9;
/// Keys of a memory's parts, plus its serial number. A position would hand the focus and the held
/// clock to a neighbor as soon as a memory above is gone.
const ROW: u64 = 1 << 40;
const PIN: u64 = 2 << 40;
const UNDO: u64 = 3 << 40;
const GONE: u64 = 4 << 40;
const HEAD: u64 = 5 << 40;

/// One thing an agent remembers.
#[derive(Clone, Debug, PartialEq)]
pub struct MemoryEntry {
    id: String,
    text: String,
    source: String,
    age: String,
    excerpt: String,
    pinned: bool,
    /// Milliseconds left to bring it back, once it was forgotten.
    undo_ms: Option<f32>,
    /// Number of the memory in its list.
    serial: u64,
}

impl MemoryEntry {
    /// A memory with the text a person reads. `id` comes back in events.
    #[must_use]
    pub fn new(id: impl Into<String>, text: impl AsRef<str>) -> Self {
        Self {
            id: id.into(),
            text: bounded(text.as_ref(), MAX_TEXT),
            source: String::new(),
            age: String::new(),
            excerpt: String::new(),
            pinned: false,
            undo_ms: None,
            serial: 0,
        }
    }
    /// Where it was learned.
    #[must_use]
    pub fn with_source(mut self, source: impl AsRef<str>) -> Self {
        self.source = one_line(source.as_ref());
        self
    }
    /// How long ago, already in words such as `3 days ago`.
    #[must_use]
    pub fn with_age(mut self, age: impl AsRef<str>) -> Self {
        self.age = one_line(age.as_ref());
        self
    }
    /// The words it was learned from, shown when the memory is opened.
    #[must_use]
    pub fn with_excerpt(mut self, excerpt: impl AsRef<str>) -> Self {
        self.excerpt = bounded(excerpt.as_ref(), MAX_TEXT);
        self
    }
    /// Keeps the memory at the top.
    #[must_use]
    pub fn with_pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }
    /// What assistive technology calls it.
    fn name(&self) -> &str {
        if self.text.trim().is_empty() {
            "Empty memory"
        } else {
            &self.text
        }
    }
    fn about(&self) -> String {
        [&self.source, &self.age]
            .into_iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// A change a person made in a [`MemoryList`], with the memory's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryEvent {
    /// The memory was pinned (`true`) or unpinned.
    Pinned(String, bool),
    /// The memory has a new text.
    Edited(String, String),
    /// The memory is gone. Sent when the time to undo has passed, never before.
    Forgotten(String),
}

#[derive(Debug, Default)]
struct Matches {
    rows: Vec<usize>,
    kept: usize,
    found: usize,
}

/// Everything an agent remembers, with where it comes from, a search, and the means to pin,
/// correct and forget.
///
/// Forgetting can be undone for eight seconds; the clock stands still while the pointer or the
/// keyboard is on the row, so nobody has to hurry. Call [`settle`](Self::settle) before the list
/// is closed to finish what is still waiting.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut memories = MemoryList::new(vec![
///     MemoryEntry::new("tone", "Prefers short answers.").with_source("Chat").with_age("yesterday"),
/// ]);
/// memories.forget("tone");
/// memories.settle();
/// assert_eq!(memories.take_event(), Some(MemoryEvent::Forgotten("tone".into())));
/// ```
#[derive(Debug)]
pub struct MemoryList {
    shell: Shell,
    title: String,
    memories: Vec<MemoryEntry>,
    matches: OnceCell<Matches>,
    // Positions are stable until expire compacts the list.
    pending: Vec<usize>,
    fields: Vec<Field>,
    open: Option<String>,
    editing: Option<String>,
    /// What the editor held before the person typed.
    initial: String,
    /// The last serial number given out.
    last: u64,
    shown: usize,
    events: VecDeque<MemoryEvent>,
}

impl MemoryList {
    /// Lists `memories` in the order given, the pinned ones first. An id counts once: the later
    /// of two memories takes the place of the earlier one.
    #[must_use]
    pub fn new(memories: Vec<MemoryEntry>) -> Self {
        let mut memories = distinct(memories, |m| &m.id);
        for (m, serial) in memories.iter_mut().zip(1..) {
            m.serial = serial;
        }
        Self {
            last: memories.len() as u64,
            initial: String::new(),
            shell: Shell::new(),
            title: "Memory".into(),
            memories,
            matches: OnceCell::new(),
            pending: Vec::new(),
            fields: vec![
                Field {
                    key: SEARCH,
                    input: TextBox::new()
                        .with_frameless(true)
                        .with_label("Search memory"),
                },
                Field {
                    key: EDITOR,
                    input: TextBox::new()
                        .with_frameless(true)
                        .with_label("Memory text"),
                },
            ],
            open: None,
            editing: None,
            shown: PAGE,
            events: VecDeque::new(),
        }
    }
    /// Replaces the heading.
    #[must_use]
    pub fn with_title(mut self, title: impl AsRef<str>) -> Self {
        self.title = one_line(title.as_ref());
        self
    }
    /// Starts with a search.
    #[must_use]
    pub fn with_query(mut self, query: &str) -> Self {
        self.matches.take();
        self.fields[0].input.set_value(query);
        self
    }
    /// Opens a memory to show where it comes from and its actions.
    #[must_use]
    pub fn with_open(mut self, id: &str) -> Self {
        self.open = Some(id.to_owned());
        self
    }
    /// Adds a memory at the end, or replaces the one with the same id.
    pub fn push(&mut self, mut memory: MemoryEntry) {
        self.matches.take();
        if let Some(i) = self.memories.iter().position(|m| m.id == memory.id) {
            let old = &mut self.memories[i];
            if old.undo_ms.is_some() {
                self.pending.retain(|&at| at != i);
            }
            memory.serial = old.serial;
            *old = memory;
        } else {
            self.last += 1;
            memory.serial = self.last;
            self.memories.push(memory);
        }
    }
    /// Starts editing a memory's text.
    pub fn edit(&mut self, id: &str) {
        if let Some(m) = self.memories.iter().find(|m| m.id == id) {
            // The field has one line, and lines must not run together in it.
            self.fields[1].input.set_value(flat(&m.text));
            self.initial = self.fields[1].input.value().to_owned();
            let end = self.fields[1].input.value().chars().count();
            self.fields[1].input.set_caret(end);
            self.editing = Some(id.to_owned());
            self.open = Some(id.to_owned());
            self.shell.nav.focus_on(EDITOR);
        }
    }
    /// Forgets a memory, with the usual time to undo it.
    pub fn forget(&mut self, id: &str) {
        if let Some(i) = self.memories.iter().position(|m| m.id == id) {
            if self.memories[i].undo_ms.replace(UNDO_MS).is_none() {
                self.matches.take();
                self.pending.push(i);
            }
            if self.editing.as_deref() == Some(id) {
                self.editing = None;
            }
        }
    }
    /// Finishes every forgotten memory now, without waiting for the time to undo.
    pub fn settle(&mut self) {
        if !self.pending.is_empty() {
            for &i in &self.pending {
                self.memories[i].undo_ms = Some(0.);
            }
            self.expire();
        }
    }
    /// Ids of the memories the search shows, in the order they appear.
    #[must_use]
    pub fn visible_ids(&self) -> Vec<&str> {
        self.matches()
            .rows
            .iter()
            .map(|&i| self.memories[i].id.as_str())
            .collect()
    }
    /// The next change the person made.
    pub fn take_event(&mut self) -> Option<MemoryEvent> {
        self.events.pop_front()
    }

    fn find(&self, serial: u64) -> Option<usize> {
        self.memories.iter().position(|m| m.serial == serial)
    }
    /// Longest text the open editor accepts.
    fn room(&self) -> usize {
        MAX_MEMORY.max(self.initial.len())
    }
    fn query(&self) -> &str {
        self.fields[0].input.value().trim()
    }
    // Keep only the current search, including the counts spoken above it.
    fn matches(&self) -> &Matches {
        self.matches.get_or_init(|| {
            let q = self.query().to_lowercase();
            let mut found = Matches::default();
            for (i, m) in self.memories.iter().enumerate() {
                let kept = usize::from(m.undo_ms.is_none());
                found.kept += kept;
                if q.is_empty()
                    || m.text.to_lowercase().contains(&q)
                    || m.source.to_lowercase().contains(&q)
                {
                    found.found += kept;
                    found.rows.push(i);
                }
            }
            found.rows.sort_by_key(|&i| !self.memories[i].pinned);
            found
        })
    }
    fn expire(&mut self) {
        let events = &mut self.events;
        self.matches.take();
        self.pending.clear();
        let mut next = 0;
        self.memories.retain(|m| {
            let gone = m.undo_ms.is_some_and(|ms| ms <= 0.);
            if gone {
                events.push_back(MemoryEvent::Forgotten(m.id.clone()));
            } else {
                if m.undo_ms.is_some() {
                    self.pending.push(next);
                }
                next += 1;
            }
            !gone
        });
    }
    fn save(&mut self) -> bool {
        let value = self.fields[1].input.value();
        let untouched = value == self.initial;
        let text = value.trim().to_owned();
        let Some(id) = self.editing.clone() else {
            return false;
        };
        if text.is_empty() || text.len() > self.room() {
            return false;
        }
        self.editing = None;
        if let Some(i) = self.memories.iter().position(|m| m.id == id) {
            let m = &mut self.memories[i];
            let text = bounded(&text, MAX_TEXT);
            if !untouched && m.text != text {
                self.matches.take();
                m.text.clone_from(&text);
                self.events.push_back(MemoryEvent::Edited(id, text));
            }
            let row = ROW + m.serial;
            self.shell.nav.focus_on(row);
        }
        true
    }
    fn stop_editing(&mut self) {
        let row = self
            .editing
            .take()
            .and_then(|id| self.memories.iter().position(|m| m.id == id));
        if let Some(i) = row {
            self.shell.nav.focus_on(ROW + self.memories[i].serial);
        }
    }
    /// How many are remembered, without those that can still be brought back.
    fn kept(&self) -> usize {
        self.matches().kept
    }
    /// Whether the clock of a forgotten memory stands still, because someone is about to undo it.
    /// A press moves focus there too, so focus only counts for someone using the keyboard.
    fn held(&self, serial: u64, ctx: &UiContext<'_>) -> bool {
        let key = Some(UNDO + serial);
        let nav = &self.shell.nav;
        nav.hover == key || (ctx.is_focus_visible(self.shell.id) && nav.focus == key)
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        d: &mut Doc,
        i: usize,
        x: f32,
        y: f32,
        w: f32,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let mem = &self.memories[i];
        let k = mem.serial;
        let text = mem.name();
        if let Some(left) = mem.undo_ms {
            return self.forgotten(d, mem, left, Rect::new(x, y, w, m.row), m, ctx);
        }
        let open = self.open.as_deref() == Some(&mem.id);
        let editing = self.editing.as_deref() == Some(&mem.id);
        let gap = target_gap(ctx);
        let pin_w = m.row;
        let text_x = x + s.s2;
        let text_w = (w - s.s2 - gap - pin_w - s.s1).max(1.);
        if editing {
            return self.editor(d, x, y, w, m, ctx);
        }
        let about = mem.about();
        let label_h = font::line_height(m.label);
        let lines = line_count(text, m.copy, text_w).min(if open { usize::MAX } else { 2 });
        let text_h = lines as f32 * font::line_height(m.copy);
        let about_h = if about.is_empty() {
            0.
        } else {
            label_h + s.s0_5
        };
        let h = (text_h + about_h + s.s2 * 2.).max(m.row);
        let r = Rect::new(x, y, w - gap - pin_w, h);
        let folded = line_count(text, m.copy, text_w) > lines;
        let mut says = about.clone();
        if mem.pinned {
            says = if says.is_empty() {
                "Pinned".into()
            } else {
                format!("Pinned, {says}")
            };
        }
        let mut stop = Stop::new(ROW + k, r, text)
            .chrome(Chrome::Row)
            .expanded(open)
            .arrow();
        if !says.is_empty() {
            stop = stop.described(says);
        }
        d.stop(stop);
        let top = r.center().y - (text_h + about_h) * 0.5;
        let mark = Mark {
            fill: p.accent_soft,
            line: p.accent_ink,
        };
        let found = |text: &str| -> Vec<_> {
            matches_in(text, self.query())
                .into_iter()
                .map(|r| (r, mark))
                .collect()
        };
        marked(
            d,
            (text_x, top, text_w),
            text,
            m.copy,
            p.text,
            found(text),
            lines,
        );
        if folded {
            // The last visible line ends in an ellipsis, so nothing disappears unsaid.
            let size = m.copy;
            let dots = width_of("…", size, FontWeight::Medium);
            let line_h = font::line_height(size);
            // Right behind the words, or over the last of them where the line is full.
            let (left, right) = line_ends(text, size, text_w, lines - 1);
            let y = top + text_h - line_h;
            let at = if crate::text::bidi::direction(text).is_rtl() {
                let wide = left.max(dots);
                Rect::new(text_x + wide - dots, y, dots, line_h)
            } else {
                let end = right.min(text_w - dots);
                Rect::new(text_x + end, y, text_w - end, line_h)
            };
            let hot = self.shell.nav.hover == Some(ROW + k);
            d.rect(at, 0., Some(if hot { p.hover } else { p.surface }), None);
            d.text(at, "…", size, p.text);
        }
        if !about.is_empty() {
            let line = Rect::new(text_x, top + text_h + s.s0_5, text_w, label_h);
            // The age never disappears behind a long source.
            let age_w = if mem.age.is_empty() || mem.source.is_empty() {
                0.
            } else {
                width_of(&format!(" · {}", mem.age), m.label, FontWeight::Medium)
            };
            if age_w > 0. && age_w < text_w * 0.6 {
                let source_w =
                    width_of(&mem.source, m.label, FontWeight::Medium).min(text_w - age_w);
                d.text(
                    Rect::new(text_x, line.y, source_w, label_h),
                    &mem.source,
                    m.label,
                    p.muted,
                );
                let age = Rect::new(text_x + source_w, line.y, age_w, label_h);
                d.text(age, &format!(" · {}", mem.age), m.label, p.muted);
            } else {
                d.text(line, &about, m.label, p.muted);
            }
        }
        let pin = Rect::new(x + w - pin_w, y + (h - m.row) * 0.5, pin_w, m.row);
        let pinned = mem.pinned;
        d.stop(
            Stop::new(PIN + k, pin, format!("Pin: {}", text))
                .chrome(Chrome::Row)
                .semantics(Semantics::new(AccessRole::Button).pressed(pinned)),
        );
        let hot = self.shell.nav.hover == Some(PIN + k);
        let ink = if pinned || hot { p.text } else { p.muted };
        d.draw(move |c, ctx| paint_pin(c, pin.center(), pinned, ink, ctx.theme));
        let mut used = h;
        if open {
            used += s.s1;
            if !mem.excerpt.is_empty() {
                let quote_x = text_x + s.s3;
                let quote_w = (w - s.s2 * 2. - s.s3).max(1.);
                let from = y + used;
                let qh = d.para(quote_x, from, quote_w, &mem.excerpt, m.copy, p.muted);
                let bar = Rect::new(text_x, from, s.s0_5, qh);
                d.rect(bar, s.s0_5 * 0.5, Some(p.border_strong), None);
                let whole = Rect::new(text_x, from, quote_w + s.s3, qh);
                d.stop(
                    Stop::new(DETAIL, whole, format!("Learned from: {}", mem.excerpt))
                        .passive(AccessRole::StaticText),
                );
                used += qh + s.s2;
            }
            let (rects, bh) =
                button_row(text_x, y + used, w - s.s2 * 2., &["Edit", "Forget"], m, ctx);
            for (r, (key, name)) in rects.into_iter().zip([(EDIT, "Edit"), (FORGET, "Forget")]) {
                d.stop(
                    Stop::new(key, r, name)
                        .chrome(Chrome::Button(ButtonVariant::Secondary))
                        .described(text),
                );
            }
            used += bh + s.s2;
        }
        used
    }

    fn editor(&self, d: &mut Doc, x: f32, y: f32, w: f32, m: &Metrics, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let r = Rect::new(x, y + s.s1, w, m.row);
        let value = self.fields[1].input.value();
        let long = value.len() > self.room();
        let ok = !value.trim().is_empty() && !long;
        let edge = if ok { p.focus } else { p.danger };
        let line = t.input_border_width();
        d.rect(r, t.radii.control(), Some(p.surface), Some((line, edge)));
        d.stop(Stop::new(EDITOR, r, "Memory text").field(s.s3));
        let mut used = s.s1 + m.row + s.s2;
        if !ok {
            let why = if long {
                "This text is too long."
            } else {
                "A memory needs a text."
            };
            let line = Rect::new(
                x + s.s3,
                y + used,
                w - s.s3 * 2.,
                font::line_height(m.label),
            );
            status_line(d, DETAIL, line, why, p.text, m);
            used += line.height + s.s2;
        }
        let (rects, bh) = button_row(x, y + used, w, &["Save", "Cancel"], m, ctx);
        if let [save, cancel] = rects[..] {
            let primary = Chrome::Button(ButtonVariant::Primary);
            d.stop(Stop::new(SAVE, save, "Save").chrome(primary).disabled(!ok));
            d.stop(
                Stop::new(CANCEL, cancel, "Cancel").chrome(Chrome::Button(ButtonVariant::Ghost)),
            );
        }
        used + bh + s.s2
    }

    fn forgotten(
        &self,
        d: &mut Doc,
        mem: &MemoryEntry,
        left: f32,
        r: Rect,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        d.rect(r, t.radii.control(), Some(p.surface_sunken), None);
        let undo_w = super::button_width("Undo", m, ctx);
        let secs = (left / 1000.).ceil().max(0.) as u32;
        let k = mem.serial;
        let held = self.held(k, ctx);
        let text = if held {
            "Forgotten. Undo".to_owned()
        } else {
            format!("Forgotten. Undo within {secs} s")
        };
        let label = Rect::new(
            r.x + s.s2,
            r.y,
            (r.width - undo_w - s.s2 * 2.).max(1.),
            r.height,
        );
        d.text(label, &text, m.copy, p.muted);
        // The seconds are not announced; the summary says once that there is something to undo.
        d.stop(Stop::new(GONE + k, label, &text).passive(AccessRole::StaticText));
        d.stop(
            Stop::new(
                UNDO + k,
                Rect::new(r.right() - undo_w, r.y, undo_w, r.height),
                "Undo",
            )
            .chrome(Chrome::Button(ButtonVariant::Secondary))
            .described(format!("Brings back: {}", mem.name())),
        );
        if !t.motion.reduced {
            // How much time is left, along the bottom edge.
            let share = left / UNDO_MS;
            let track_w = (r.width - undo_w - s.s2 * 2.).max(0.);
            let line = Rect::new(r.x + s.s2, r.bottom() - s.s1, track_w * share, s.s0_5);
            d.rect(line, s.s0_5 * 0.5, Some(p.muted), None);
        }
        r.height
    }
}

/// A map pin, filled when it holds something.
fn paint_pin(
    c: &mut crate::Canvas<'_>,
    at: Point,
    filled: bool,
    ink: crate::Color,
    t: &crate::Theme,
) {
    let k = t.spacing.s4 / 16.;
    let p = |x: f32, y: f32| Point::new(at.x + x * k, at.y + y * k);
    let w = t.focus_width * 0.75;
    let head = Rect::new(at.x - 3. * k, at.y - 7. * k, 6. * k, 7. * k);
    let radii = crate::CornerRadii::all(1.5 * k);
    if filled {
        c.fill_rounded_rect(head, radii, ink);
    } else {
        c.stroke_rounded_rect(head, radii, w, ink);
    }
    c.draw_line(p(-5., 1.), p(5., 1.), w, ink);
    c.draw_line(p(0., 1.), p(0., 7.), w, ink);
}

impl Model for MemoryList {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "MemoryList"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::List)
            .named(&self.title)
            .described(count(self.kept(), "memory", "memories"))
    }
    fn fields(&self) -> &[Field] {
        &self.fields
    }
    fn fields_mut(&mut self) -> &mut [Field] {
        &mut self.fields
    }
    fn edited(&mut self, key: u64, _ctx: &UiContext<'_>) {
        if key == SEARCH {
            self.matches.take();
            self.shown = PAGE;
        }
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let (x, iw) = (o.x + m.pad, (w - m.pad * 2.).max(1.));
        let mut y = o.y + m.pad;
        let visible = &self.matches().rows;
        let total = self.memories.len();
        let head_h = font::line_height(m.copy).max(s.s6);
        let summary = if self.query().is_empty() {
            count(self.kept(), "memory", "memories")
        } else {
            let found = self.matches().found;
            format!("{found} of {} match", self.kept())
        };
        let sw = width_of(&summary, m.label, FontWeight::Medium);
        let title_w = width_of(&self.title, m.copy, FontWeight::SemiBold);
        let beside = title_w + s.s2 + sw <= iw;
        let line = if beside {
            d.strong(
                Rect::new(x, y, iw - sw - s.s2, head_h),
                &self.title,
                m.copy,
                p.text,
            );
            Rect::new(x + iw - sw, y, sw, head_h)
        } else {
            // Both in full, the number below the title.
            let title = Rect::new(x, y, iw, head_h);
            d.strong(title, &self.title, m.copy, p.text);
            y += head_h;
            Rect::new(x, y, sw.min(iw), font::line_height(m.label))
        };
        d.text(line, &summary, m.label, p.muted);
        let undo = total - self.kept();
        let says = if undo > 0 {
            let undo = count(undo, "forgotten memory", "forgotten memories");
            format!("{summary}. Undo brings back {undo}")
        } else {
            summary
        };
        announce(&mut d, SUMMARY, line, &says);
        y += line.height + s.s2;
        if total == 0 {
            let text = "Nothing is remembered yet. What the agent learns shows up here, and you \
                        decide what it keeps.";
            let h = d.para(x, y, iw, text, m.copy, p.muted);
            d.stop(Stop::new(DETAIL, Rect::new(x, y, iw, h), text).passive(AccessRole::StaticText));
            y += h;
        } else {
            let active = self.shell.nav.focus_key(ctx, self.shell.id) == Some(SEARCH);
            let state = (active, self.shell.nav.hover == Some(SEARCH));
            let empty = self.query().is_empty();
            let field = Rect::new(x, y, iw, m.row);
            search_field(&mut d, SEARCH, field, "Search memory", empty, state, &m, t);
            y += m.row + s.s2;
        }
        if total > 0 && visible.is_empty() {
            let text = format!("Nothing matches “{}”.", one_line(self.query()));
            let h = d.para(x, y, iw, &text, m.copy, p.muted);
            d.stop(
                Stop::new(DETAIL, Rect::new(x, y, iw, h), &text).passive(AccessRole::StaticText),
            );
            y += h;
        }
        // Pinned rows are always first.
        let split = visible.first().is_some_and(|&i| self.memories[i].pinned)
            && visible.last().is_some_and(|&i| !self.memories[i].pinned);
        let gap = target_gap(ctx);
        let mut last = None;
        for (n, &i) in visible.iter().take(self.shown).enumerate() {
            let pinned = self.memories[i].pinned;
            if split && last != Some(pinned) {
                let title = if pinned { "Pinned" } else { "Everything else" };
                let line = Rect::new(x + s.s2, y + s.s1, iw - s.s2, font::line_height(m.label));
                d.text(line, title, m.label, p.muted);
                d.stop(Stop::new(HEAD + n as u64, line, title).passive(AccessRole::Heading(4)));
                y = line.bottom() + s.s1;
            }
            last = Some(pinned);
            y += self.row(&mut d, i, x, y, iw, &m, ctx) + gap;
        }
        let hidden = visible.len().saturating_sub(self.shown);
        if hidden > 0 {
            let name = format!("Show {} more", hidden.min(PAGE));
            let (rects, h) = button_row(x, y, iw, &[&name], &m, ctx);
            if let Some(r) = rects.first() {
                let look = Chrome::Button(ButtonVariant::Ghost);
                d.stop(Stop::new(MORE, *r, &name).chrome(look).arrow());
            }
            y += h;
        } else if !visible.is_empty() {
            y -= gap;
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let Event::KeyDown { key, .. } = e else {
            return None;
        };
        match (key, self.shell.nav.focus_key(ctx, self.shell.id)?) {
            (Key::Escape, SEARCH) if !self.query().is_empty() => {
                self.matches.take();
                self.fields[0].input.set_value("");
                self.shown = PAGE;
            }
            (Key::Escape, EDITOR | SAVE | CANCEL) => self.stop_editing(),
            (Key::Enter, EDITOR) => {
                self.save();
            }
            _ => return None,
        }
        Some(EventResponse::HANDLED_REPAINT)
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        let at = self.find(key & (ROW - 1));
        match key {
            SAVE => {
                self.save();
            }
            CANCEL => self.stop_editing(),
            MORE => self.shown += PAGE,
            EDIT | FORGET => {
                if let Some(id) = self.open.clone() {
                    if key == EDIT {
                        self.edit(&id);
                    } else {
                        self.forget(&id);
                        self.open = None;
                        if let Some(m) = self.memories.iter().find(|m| m.id == id) {
                            self.shell.nav.focus_on(UNDO + m.serial);
                        }
                    }
                }
            }
            ROW..PIN => {
                if let Some(m) = at.map(|i| &self.memories[i]) {
                    let same = self.open.as_deref() == Some(&m.id);
                    self.open = (!same).then(|| m.id.clone());
                    self.editing = None;
                }
            }
            PIN..UNDO => {
                if let Some(m) = at.map(|i| &mut self.memories[i]) {
                    self.matches.take();
                    m.pinned = !m.pinned;
                    self.events
                        .push_back(MemoryEvent::Pinned(m.id.clone(), m.pinned));
                }
            }
            UNDO..GONE => {
                if let Some(i) = at {
                    let m = &mut self.memories[i];
                    self.pending.retain(|&at| at != i);
                    self.matches.take();
                    m.undo_ms = None;
                    self.shell.nav.focus_on(ROW + m.serial);
                }
            }
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        let mut due = false;
        let mut repaint = false;
        for &i in &self.pending {
            if self.held(self.memories[i].serial, ctx) {
                continue;
            }
            if let Some(ms) = &mut self.memories[i].undo_ms {
                let before = (*ms / 1000.).ceil();
                *ms -= dt_ms.max(0.);
                due |= *ms <= 0.;
                // Without the shrinking line only a new second changes the picture.
                repaint |= !ctx.theme.motion.reduced || before != (*ms / 1000.).ceil();
            }
        }
        if due {
            self.expire();
        }
        // model_event arms the next tick from animating after expiry.
        EventResponse {
            needs_repaint: repaint || due,
            ..EventResponse::IGNORED
        }
    }
    fn animating(&self, ctx: &UiContext<'_>) -> bool {
        self.pending
            .iter()
            .any(|&i| !self.held(self.memories[i].serial, ctx))
    }
}
model_widget!(MemoryList);
