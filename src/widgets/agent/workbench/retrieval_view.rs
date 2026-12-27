//! [`RetrievalView`]: which passages were found, read and used for an answer.
use super::super::common::{
    Chrome, Doc, Metrics, Model, Shell, Stop, metrics, model_widget, tick_phase,
};
use super::{
    MAX_TEXT, bounded, button_row, button_width, count,
    marked::{Mark, line_count, marked, matches_in},
    named, one_line, percent, status_line, tag, tag_width, target_gap, unit, width_of,
};
use crate::{
    AccessRole, CornerRadii, EventResponse, FontWeight, IconName, Point, Rect, Semantics,
    UiContext, font, widgets::ButtonVariant,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::OnceLock,
};

/// Rows shown before "Show more".
const PAGE: usize = 30;
/// Lines of a closed passage.
const LINES: usize = 2;
/// Most columns in the score picture.
const MAX_COLUMNS: usize = 160;

const STATUS: u64 = 1;
const MORE: u64 = 2;
const PICTURE: u64 = 3;
const QUERY: u64 = 4;
const CLAIM: u64 = 5;
const EMPTY: u64 = 6;
const EVIDENCE: u64 = FILTER + 3;
const FILTER: u64 = 10;
const OPEN: u64 = 20;
const EXCLUDE: u64 = 21;
const ROW: u64 = 1000;

/// How far a [`Passage`] got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassageUse {
    /// The search returned it.
    Found,
    /// The model read it.
    Read,
    /// The answer cites it under this number.
    Used(u32),
}

impl PassageUse {
    fn rank(self) -> u8 {
        match self {
            Self::Found => 0,
            Self::Read => 1,
            Self::Used(_) => 2,
        }
    }
}

/// A piece of a document a search returned.
#[derive(Clone, Debug, PartialEq)]
pub struct Passage {
    id: String,
    source: String,
    place: String,
    text: String,
    reason: String,
    score: f32,
    usage: PassageUse,
    excluded: bool,
}

impl Passage {
    /// A found passage from `source`. `id` comes back in events.
    #[must_use]
    pub fn new(id: impl Into<String>, source: impl AsRef<str>, text: impl AsRef<str>) -> Self {
        Self {
            id: id.into(),
            source: named(source.as_ref(), "Unnamed source"),
            place: String::new(),
            text: bounded(text.as_ref(), MAX_TEXT),
            reason: String::new(),
            score: 0.,
            usage: PassageUse::Found,
            excluded: false,
        }
    }
    /// Where in the source it stands, such as a page or a heading.
    #[must_use]
    pub fn with_place(mut self, place: impl AsRef<str>) -> Self {
        self.place = one_line(place.as_ref());
        self
    }
    /// How well it matches, between 0 and 1.
    #[must_use]
    pub fn with_score(mut self, score: f32) -> Self {
        self.score = unit(score);
        self
    }
    /// How far it got.
    #[must_use]
    pub fn with_use(mut self, usage: PassageUse) -> Self {
        self.usage = usage;
        self
    }
    /// Why it was or was not used.
    #[must_use]
    pub fn with_reason(mut self, reason: impl AsRef<str>) -> Self {
        self.reason = bounded(reason.as_ref(), MAX_TEXT.min(2000));
        self
    }
}

/// Something a [`RetrievalView`] asks the application to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetrievalEvent {
    /// Show this passage in its source.
    Open(String),
    /// Leave this passage out of further answers, or allow it again.
    Exclude(String, bool),
}

/// What a search over documents found, and what became of it.
///
/// The picture on top has one column per passage, sorted and sized by score: solid ones are in
/// the answer, outlined ones were read, short stubs were only found. A good source that was
/// passed over, or a weak one that was used, stands out at once. Below, the passages can be
/// narrowed to what was used or widened to everything found.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut view = RetrievalView::new(
///     "refund time",
///     vec![
///         Passage::new("p1", "Refund policy", "A refund is paid within five days.")
///             .with_score(0.91)
///             .with_use(PassageUse::Used(1)),
///     ],
/// );
/// if let Some(RetrievalEvent::Open(id)) = view.take_event() {
///     // Show the document at this passage.
/// #   let _ = id;
/// }
/// ```
#[derive(Debug)]
pub struct RetrievalView {
    shell: Shell,
    query: String,
    claim: Option<(String, HashSet<u32>)>,
    evidence: bool,
    passages: Vec<Passage>,
    by_id: HashMap<String, usize>,
    ranked: OnceLock<Vec<usize>>,
    filtered: OnceLock<Vec<usize>>,
    reached: [usize; 3],
    filter: Option<PassageUse>,
    open: Option<String>,
    searching: bool,
    shown: usize,
    phase: f32,
    events: VecDeque<RetrievalEvent>,
}

impl RetrievalView {
    /// Shows the passages a search for `query` returned. An id counts once: the later of two
    /// passages takes the place of the earlier one.
    #[must_use]
    pub fn new(query: impl AsRef<str>, passages: Vec<Passage>) -> Self {
        let mut view = Self {
            shell: Shell::new(),
            claim: None,
            evidence: false,
            query: one_line(query.as_ref()),
            passages: Vec::with_capacity(passages.len()),
            by_id: HashMap::with_capacity(passages.len()),
            ranked: OnceLock::new(),
            filtered: OnceLock::new(),
            reached: [0; 3],
            filter: None,
            open: None,
            searching: false,
            shown: PAGE,
            phase: 0.,
            events: VecDeque::new(),
        };
        for passage in passages {
            view.push(passage);
        }
        view
    }
    /// Start with just the sources cited by one sentence. Numbers match
    /// [PassageUse::Used] exactly. The other filters still explore the full search.
    #[must_use]
    pub fn with_claim(
        mut self,
        sentence: impl AsRef<str>,
        numbers: impl IntoIterator<Item = u32>,
    ) -> Self {
        self.claim = Some((
            bounded(sentence.as_ref(), MAX_TEXT),
            numbers.into_iter().collect(),
        ));
        self.evidence = true;
        self.filtered.take();
        self.shown = PAGE;
        self
    }
    /// Shows passages that got at least this far. The number in `Used` does not matter.
    #[must_use]
    pub fn with_filter(mut self, least: PassageUse) -> Self {
        self.filtered.take();
        self.evidence = false;
        self.filter = Some(least);
        self
    }
    /// Opens a passage.
    #[must_use]
    pub fn with_open(mut self, id: &str) -> Self {
        self.open = Some(id.to_owned());
        self
    }
    /// Says that the search is still running.
    #[must_use]
    pub fn with_searching(mut self, searching: bool) -> Self {
        self.searching = searching;
        self
    }
    /// Says whether the search is still running.
    pub fn set_searching(&mut self, searching: bool) {
        self.searching = searching;
    }
    /// Adds a passage while results arrive, or replaces the one with the same id.
    pub fn push(&mut self, passage: Passage) {
        if let Some(&i) = self.by_id.get(&passage.id) {
            if self.passages[i].score.total_cmp(&passage.score).is_ne() {
                self.ranked.take();
                self.filtered.take();
            }
            self.set_use(&passage.id, passage.usage);
            self.passages[i] = passage;
        } else {
            self.filtered.take();
            self.ranked.take();
            for n in &mut self.reached[..=passage.usage.rank() as usize] {
                *n += 1;
            }
            self.by_id.insert(passage.id.clone(), self.passages.len());
            self.passages.push(passage);
        }
    }
    /// Updates how far a passage got.
    pub fn set_use(&mut self, id: &str, usage: PassageUse) {
        if let Some(&i) = self.by_id.get(id) {
            let previous = std::mem::replace(&mut self.passages[i].usage, usage);
            if self.evidence && previous != usage {
                self.filtered.take();
            }
            if previous.rank() != usage.rank() {
                self.filtered.take();
                for (rank, n) in self.reached.iter_mut().enumerate() {
                    *n -= usize::from(previous.rank() as usize >= rank);
                    *n += usize::from(usage.rank() as usize >= rank);
                }
            }
        }
    }
    /// The passage that is open.
    #[must_use]
    pub fn open(&self) -> Option<&str> {
        self.open.as_deref()
    }
    /// Ids of the passages listed, best first.
    #[must_use]
    pub fn visible_ids(&self) -> Vec<&str> {
        self.visible()
            .iter()
            .map(|&i| self.passages[i].id.as_str())
            .collect()
    }
    /// The next thing the person asked for.
    pub fn take_event(&mut self) -> Option<RetrievalEvent> {
        self.events.pop_front()
    }

    fn reached(&self, rank: u8) -> usize {
        self.reached[rank as usize]
    }
    /// The chosen filter, or the narrowest one that shows something.
    fn least(&self) -> u8 {
        self.filter.map_or_else(
            || (0..=2).rev().find(|&r| self.reached(r) > 0).unwrap_or(0),
            PassageUse::rank,
        )
    }
    // Reading or citing a passage changes the filter, never its score.
    fn sorted(&self) -> &[usize] {
        self.ranked.get_or_init(|| {
            let mut out: Vec<usize> = (0..self.passages.len()).collect();
            out.sort_by(|&a, &b| self.passages[b].score.total_cmp(&self.passages[a].score));
            out
        })
    }
    fn cites(&self, usage: PassageUse) -> bool {
        match (&self.claim, usage) {
            (Some((_, numbers)), PassageUse::Used(n)) => numbers.contains(&n),
            _ => false,
        }
    }
    fn visible(&self) -> &[usize] {
        let least = self.least();
        if least == 0 && !self.evidence {
            return self.sorted();
        }
        self.filtered.get_or_init(|| {
            self.sorted()
                .iter()
                .copied()
                .filter(|&i| {
                    let usage = self.passages[i].usage;
                    if self.evidence {
                        self.cites(usage)
                    } else {
                        usage.rank() >= least
                    }
                })
                .collect()
        })
    }
    fn summary(&self) -> String {
        if self.passages.is_empty() {
            return if self.searching {
                "Searching…".into()
            } else {
                "Nothing was found".into()
            };
        }
        let start = if self.searching { "Searching, " } else { "" };
        format!(
            "{start}{} found, {} read, {} used",
            self.passages.len(),
            self.reached(1),
            self.reached(2)
        )
    }

    /// One column per passage, by score.
    fn picture(&self, d: &mut Doc, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let order = self.sorted();
        let of = order.len().min(MAX_COLUMNS);
        let columns: Vec<(f32, u8, bool)> = order
            .iter()
            .take(of)
            .map(|&i| {
                let p = &self.passages[i];
                let open = self.open.as_deref() == Some(&p.id);
                (p.score, p.usage.rank(), open)
            })
            .collect();
        d.draw(move |c, ctx| {
            let t = ctx.theme;
            let p = &t.palette;
            let pitch = (r.width / of.max(1) as f32).min(t.spacing.s6);
            let gap = (pitch * 0.25).clamp(0.5, t.spacing.s1);
            let floor = r.bottom() - t.border_width();
            for (k, (score, rank, open)) in columns.iter().enumerate() {
                let h = ((floor - r.y) * score).max(t.spacing.s0_5);
                let bar = Rect::new(r.x + k as f32 * pitch, floor - h, pitch - gap, h);
                let radii = CornerRadii::all((bar.width * 0.25).min(t.radii.xs));
                match rank {
                    2 => c.fill_rounded_rect(bar, radii, p.accent),
                    1 => {
                        c.fill_rounded_rect(bar, radii, p.surface_sunken);
                        let line = (bar.width * 0.25).min(t.input_border_width());
                        c.stroke_rounded_rect(bar, radii, line, p.muted);
                    }
                    _ => c.fill_rounded_rect(bar, radii, p.border_strong),
                }
                if *open {
                    let y = r.bottom() + t.spacing.s0_5;
                    let mark = Rect::new(bar.x, y, bar.width, t.focus_width);
                    c.fill_rect(mark, p.text);
                }
            }
            c.fill_rect(Rect::new(r.x, floor, r.width, t.border_width()), p.border);
        });
        let best = order.first().map_or(0., |&i| self.passages[i].score);
        let least = order.last().map_or(0., |&i| self.passages[i].score);
        let text = format!(
            "Scores from {} down to {}, {} in the answer",
            percent(best),
            percent(least),
            self.reached(2)
        );
        let hit = Rect::new(r.x, r.y, r.width, r.height + t.spacing.s1);
        d.stop(
            Stop::new(PICTURE, hit, "Match of every passage")
                .passive(AccessRole::Image)
                .semantics(Semantics::new(AccessRole::Image).with_text_value(text)),
        );
    }

    fn describe(&self, i: usize) -> String {
        let p = &self.passages[i];
        let mut out = vec![match p.usage {
            PassageUse::Used(n) => format!("Used as source {n}"),
            PassageUse::Read => "Read, not used".into(),
            PassageUse::Found => "Found, not read".into(),
        }];
        if p.excluded {
            out.push("Left out from now on".into());
        }
        out.push(format!("Match {}", percent(p.score)));
        if !p.place.is_empty() {
            out.push(p.place.clone());
        }
        if !p.reason.is_empty() {
            out.push(p.reason.clone());
        }
        let mut end = p.text.len().min(600);
        while !p.text.is_char_boundary(end) {
            end -= 1;
        }
        out.push(p.text[..end].to_owned());
        out.join(". ")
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
        let item = &self.passages[i];
        let key = ROW + i as u64;
        let open = self.open.as_deref() == Some(&item.id);
        let from = d.cmds.len();
        let line = font::line_height(m.copy);
        // The number the answer uses, in the place where the eye looks for it.
        let side = line;
        let badge = Rect::new(x + s.s2, y + s.s2, side, side);
        match item.usage {
            PassageUse::Used(n) => {
                let text = if n > 99 {
                    "…".to_owned()
                } else {
                    n.to_string()
                };
                d.rect(badge, t.radii.xs, Some(p.accent), None);
                d.text_center(badge, &text, m.label, p.accent_text);
            }
            PassageUse::Read => {
                d.rect(
                    badge,
                    t.radii.xs,
                    None,
                    Some((t.border_width(), p.border_strong)),
                );
                let k = m.label;
                let o = badge.center();
                let icon = Rect::new(o.x - k * 0.5, o.y - k * 0.5, k, k);
                d.icon(icon, IconName::Check, p.muted);
            }
            PassageUse::Found => {
                let o = badge.center();
                d.draw(move |c, ctx| {
                    let t = ctx.theme;
                    c.fill_circle(o, t.spacing.s0_5, t.palette.muted);
                });
            }
        }
        let tx = badge.right() + s.s2;
        let score = percent(item.score);
        let score_w = width_of("100%", m.label, FontWeight::Medium);
        let mut right = x + w - s.s2 - score_w;
        let cell = Rect::new(right, badge.y, score_w, line);
        d.text(cell, &score, m.label, p.muted);
        if item.excluded {
            let text = "Left out";
            let tw = tag_width(text, t);
            right -= tw + s.s2;
            tag(d, right, badge.center().y, text, p.text, t);
        }
        let room = (right - s.s2 - tx).max(1.);
        let title_w = width_of(&item.source, m.copy, FontWeight::SemiBold).min(room);
        let title = Rect::new(tx, badge.y, title_w, line);
        d.strong(title, &item.source, m.copy, p.text);
        let place = Rect::new(
            title.right() + s.s2,
            badge.y,
            (room - title_w - s.s2).max(0.),
            line,
        );
        if place.width > s.s6 {
            d.text(place, &item.place, m.label, p.muted);
        }
        let mut yy = badge.bottom() + s.s0_5;
        let tw = (x + w - s.s2 - tx).max(1.);
        let mark = Mark {
            fill: p.selected,
            line: p.text,
        };
        let mut marks = Vec::new();
        let mut seen = HashSet::new();
        let words = self.query.split(|c: char| !c.is_alphanumeric());
        for word in words.filter(|w| w.chars().count() > 3).take(12) {
            if seen.insert(word.to_lowercase()) {
                let starts = |r: &std::ops::Range<usize>| {
                    let before = item.text[..r.start].chars().next_back();
                    !before.is_some_and(char::is_alphanumeric)
                };
                let found = matches_in(&item.text, word).into_iter().filter(starts);
                marks.extend(found.map(|r| (r, mark)));
            }
        }
        marks.truncate(400);
        let lines = line_count(&item.text, m.copy, tw);
        let most = if open { usize::MAX } else { LINES };
        yy += marked(d, (tx, yy, tw), &item.text, m.copy, p.text, marks, most);
        if !open && lines > LINES {
            let more = Rect::new(tx, yy, tw, font::line_height(m.label));
            let hidden = count(lines - LINES, "more line", "more lines");
            d.text(more, &hidden, m.label, p.muted);
            yy = more.bottom();
        }
        if !item.reason.is_empty() {
            yy += s.s1;
            yy += d.para(tx, yy, tw, &item.reason, m.label, p.muted);
        }
        yy += s.s2;
        let head = Rect::new(x, y, w, (yy - y).max(m.row));
        let mut back = Doc::new();
        back.stop(
            Stop::new(key, head, &item.source)
                .labelled("")
                .chrome(Chrome::Row)
                .described(self.describe(i))
                .expanded(open)
                .arrow(),
        );
        // The hover fill lies under the words.
        for (k, cmd) in back.cmds.into_iter().enumerate() {
            d.cmds.insert(from + k, cmd);
        }
        yy = head.bottom();
        if open {
            let other = if item.excluded {
                "Allow again"
            } else {
                "Leave out"
            };
            let labels = ["Open source", other];
            yy += target_gap(ctx);
            let (rects, used) = button_row(tx, yy, tw, &labels, m, ctx);
            for ((r, label), key) in rects.into_iter().zip(labels).zip([OPEN, EXCLUDE]) {
                let look = Chrome::Button(ButtonVariant::Secondary);
                d.stop(Stop::new(key, r, label).chrome(look));
            }
            yy += used + s.s2;
        }
        yy - y
    }
}

impl Model for RetrievalView {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "RetrievalView"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named("Passages for this answer")
            .described(self.summary())
    }
    fn preferred_width(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 18.
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let (x, iw) = (o.x + m.pad, (w - m.pad * 2.).max(1.));
        let mut y = o.y + m.pad;
        let line = font::line_height(m.copy);
        let icon = Rect::new(x, y + (line - m.icon) * 0.5, m.icon, m.icon);
        d.icon(icon, IconName::Search, p.muted);
        let tx = icon.right() + s.s2;
        let query = if self.query.is_empty() {
            "No question"
        } else {
            &self.query
        };
        let qw = (x + iw - tx).max(1.);
        let own = width_of(query, m.copy, FontWeight::SemiBold);
        let qh = if own <= qw {
            d.strong(Rect::new(tx, y, qw, line), query, m.copy, p.text);
            line
        } else {
            d.para(tx, y, qw, query, m.copy, p.text)
        };
        let r = Rect::new(tx, y, qw, qh);
        d.stop(
            Stop::new(QUERY, r, format!("Searched for {query}")).passive(AccessRole::StaticText),
        );
        y += qh;
        let status = Rect::new(tx, y, r.width, font::line_height(m.label));
        let summary = self.summary();
        if self.searching && !t.motion.reduced {
            d.shimmer(status, &summary, m.label, self.phase);
            status_line(&mut d, STATUS, status, "", p.muted, &m);
            if let Some(super::super::common::Cmd::Stop(stop)) = d.cmds.last_mut() {
                stop.name = summary;
            }
        } else {
            status_line(&mut d, STATUS, status, &summary, p.muted, &m);
        }
        y = status.bottom();
        if self.passages.is_empty() && self.claim.is_none() {
            if !self.searching {
                y += s.s3;
                let hint = "Try other words, or add a source that covers this.";
                y += d.para(x, y, iw, hint, m.copy, p.muted);
            }
            y += m.pad;
            d.height = y - o.y;
            d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
            return d;
        }
        y += s.s4;
        if let Some((sentence, _)) = &self.claim {
            let h = d.para(tx, y, qw, sentence, t.type_scale.copy_lg, p.text);
            d.rect(Rect::new(x + s.s1, y, s.s1, h), s.s0_5, Some(p.muted), None);
            d.stop(
                Stop::new(CLAIM, Rect::new(tx, y, qw, h), sentence).passive(AccessRole::StaticText),
            );
            y += h + s.s3;
        } else {
            self.picture(&mut d, Rect::new(x, y, iw, s.s8 * 1.5), ctx);
            y += s.s8 * 1.5 + s.s3;
        }

        let gap = target_gap(ctx);
        let least = self.least();
        let mut fx = x;
        for (rank, name) in [(3_u8, "Evidence"), (2, "Used"), (1, "Read"), (0, "Found")] {
            let text = if rank == 3 {
                if self.claim.is_none() {
                    continue;
                }
                let n = if self.evidence {
                    self.visible().len()
                } else {
                    self.passages.iter().filter(|p| self.cites(p.usage)).count()
                };
                format!("{name} {n}")
            } else {
                format!("{name} {}", self.reached(rank))
            };
            let bw = button_width(&text, &m, ctx);
            if fx > x && fx + bw > x + iw {
                fx = x;
                y += m.row + gap;
            }
            let on = if self.evidence {
                rank == 3
            } else {
                least == rank
            };
            d.stop(
                Stop::new(FILTER + u64::from(rank), Rect::new(fx, y, bw, m.row), text)
                    .chrome(Chrome::Choice(on))
                    .semantics(Semantics::new(AccessRole::Button).pressed(on)),
            );
            fx += bw + gap;
        }
        y += m.row + s.s2;
        let visible = self.visible();
        if visible.is_empty() {
            let text = if self.evidence {
                "No matching evidence"
            } else {
                "No passage got this far."
            };
            let h = d.para(x, y + s.s1, iw, text, m.copy, p.muted);
            super::announce(&mut d, EMPTY, Rect::new(x, y + s.s1, iw, h), text);
            y += s.s1 + h;
        }
        for &i in visible.iter().take(self.shown) {
            y += self.row(&mut d, i, x, y, iw, &m, ctx) + gap;
        }
        let hidden = visible.len().saturating_sub(self.shown);
        if hidden > 0 {
            let name = format!("Show {} more", hidden.min(PAGE));
            let r = Rect::new(x, y, button_width(&name, &m, ctx), m.row);
            let look = Chrome::Button(ButtonVariant::Ghost);
            d.stop(Stop::new(MORE, r, &name).chrome(look).arrow());
            y += m.row;
        } else if !visible.is_empty() {
            y -= gap;
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        match key {
            MORE => self.shown += PAGE,
            OPEN => {
                if let Some(id) = self.open.clone() {
                    self.events.push_back(RetrievalEvent::Open(id));
                }
            }
            EXCLUDE => {
                if let Some(&i) = self.open.as_ref().and_then(|id| self.by_id.get(id)) {
                    let p = &mut self.passages[i];
                    p.excluded = !p.excluded;
                    let event = RetrievalEvent::Exclude(p.id.clone(), p.excluded);
                    self.events.push_back(event);
                }
            }
            k if k >= ROW => {
                if let Some(p) = self.passages.get((k - ROW) as usize) {
                    self.open = (self.open.as_ref() != Some(&p.id)).then(|| p.id.clone());
                }
            }
            _ => {
                self.filtered.take();
                self.evidence = key == EVIDENCE;
                self.filter = Some(match key - FILTER {
                    2 => PassageUse::Used(0),
                    1 => PassageUse::Read,
                    _ => PassageUse::Found,
                });
                self.shown = PAGE;
            }
        }
        EventResponse::HANDLED_REPAINT
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        tick_phase(&mut self.phase, dt_ms, self.searching, ctx)
    }
    fn animating(&self, ctx: &UiContext<'_>) -> bool {
        self.searching && !ctx.theme.motion.reduced
    }
}
model_widget!(RetrievalView);
