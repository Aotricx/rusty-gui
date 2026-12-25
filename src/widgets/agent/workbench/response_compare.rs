//! [`ResponseCompare`]: answers of several models side by side, with their differences and a vote.
use super::super::common::{
    Chrome, Doc, Metrics, Model, Shell, Stop, metrics, model_widget, tick_phase,
};
use super::marked::{Mark, line_count, marked};
use super::{
    MAX_TEXT, bar, bounded, button_row, button_width, count, distinct, duration, money, one_line,
    status_line, target_gap, width_of,
};
use crate::{
    AccessRole, Event, EventResponse, FontWeight, IconName, Key, Point, Rect, Semantics, UiContext,
    diff::diff_slices,
    font,
    widgets::{ActivityState, ButtonVariant},
};
use std::{collections::VecDeque, ops::Range};

/// Most answers shown at once.
const MAX_ANSWERS: usize = 4;
/// Lines shown before an answer folds.
const FOLDED_LINES: usize = 14;
/// Words compared per answer. Longer answers keep their text and lose only the marks.
const MAX_WORDS: usize = 4000;

const DIFFERENCES: u64 = 1;
const TIE: u64 = 2;
const NEITHER: u64 = 3;
const EXPAND: u64 = 4;
const STATUS: u64 = 5;
const NOTE: u64 = 6;
const TAB: u64 = 100;
const PREFER: u64 = 200;
const STOP: u64 = 300;
const RETRY: u64 = 400;
const BODY: u64 = 500;

/// How far one answer is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerState {
    /// Nothing has arrived yet.
    Waiting,
    /// Text is arriving.
    Writing,
    /// The answer is complete.
    Done,
    /// The person stopped it. What arrived stays readable.
    Stopped,
    /// The model could not answer, with the reason to show.
    Failed(String),
}

impl AnswerState {
    /// Short wording shown beside the model.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Waiting => "Waiting",
            Self::Writing => "Writing",
            Self::Done => "Done",
            Self::Stopped => "Stopped",
            Self::Failed(_) => "Failed",
        }
    }
    fn glyph(&self) -> ActivityState {
        match self {
            Self::Waiting => ActivityState::Queued,
            Self::Writing => ActivityState::Working,
            Self::Done => ActivityState::Done,
            Self::Stopped => ActivityState::Idle,
            Self::Failed(_) => ActivityState::Failed,
        }
    }
    fn running(&self) -> bool {
        matches!(self, Self::Waiting | Self::Writing)
    }
}

/// One model's answer in a [`ResponseCompare`].
#[derive(Clone, Debug, PartialEq)]
pub struct ComparedAnswer {
    id: String,
    model: String,
    text: String,
    state: AnswerState,
    duration_ms: Option<u64>,
    cost: Option<f64>,
    /// Passages no other answer has, as byte ranges of `text`.
    unique: Vec<Range<usize>>,
}

impl ComparedAnswer {
    /// A finished, empty answer. `id` comes back in events, `model` is what the person sees.
    #[must_use]
    pub fn new(id: impl Into<String>, model: impl AsRef<str>) -> Self {
        Self {
            id: id.into(),
            model: one_line(model.as_ref()),
            text: String::new(),
            state: AnswerState::Done,
            duration_ms: None,
            cost: None,
            unique: Vec::new(),
        }
    }
    /// Sets the answer's text.
    #[must_use]
    pub fn with_text(mut self, text: impl AsRef<str>) -> Self {
        self.text = bounded(text.as_ref(), MAX_TEXT);
        self
    }
    /// Sets how far the answer is.
    #[must_use]
    pub fn with_state(mut self, state: AnswerState) -> Self {
        self.state = state;
        self
    }
    /// Time from the question to the last word.
    #[must_use]
    pub fn with_duration_ms(mut self, ms: u64) -> Self {
        self.duration_ms = Some(ms);
        self
    }
    /// Price of the answer in dollars. A value that is not a finite amount is left out.
    #[must_use]
    pub fn with_cost(mut self, dollars: f64) -> Self {
        self.cost = Some(dollars).filter(|c| c.is_finite() && *c >= 0.);
        self
    }
}

/// What the person decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerVote {
    /// The answer with this id is best.
    Answer(String),
    /// The answers are equally good.
    Tie,
    /// No answer is good enough.
    Neither,
}

/// Something a [`ResponseCompare`] asks the application to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompareEvent {
    /// The vote changed; `None` took it back.
    Voted(Option<AnswerVote>),
    /// Stop writing this answer.
    Stop(String),
    /// Ask this model again.
    Retry(String),
}

/// Two to four answers to one question, side by side, or behind tabs where there is no room.
///
/// Passages that no other answer has are underlined and tinted once every answer is complete, so
/// the eye goes to what is different instead of to what they all say. Time and cost are drawn to
/// one scale. The person can stop, retry and vote; with [`with_blind`](Self::with_blind) the
/// model names stay hidden until the vote.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut compare = ResponseCompare::new(vec![
///     ComparedAnswer::new("a", "Swift").with_text("Use a lock.").with_duration_ms(900),
///     ComparedAnswer::new("b", "Atlas").with_text("Use a queue.").with_duration_ms(2400),
/// ]);
/// assert_eq!(compare.differences("b"), ["queue"]);
/// if let Some(CompareEvent::Voted(vote)) = compare.take_event() {
///     // Keep the vote.
/// #   let _ = vote;
/// }
/// ```
#[derive(Debug)]
pub struct ResponseCompare {
    shell: Shell,
    prompt: String,
    answers: Vec<ComparedAnswer>,
    marks: bool,
    unlike: bool,
    blind: bool,
    expanded: bool,
    active: usize,
    vote: Option<AnswerVote>,
    events: VecDeque<CompareEvent>,
    phase: f32,
}

impl ResponseCompare {
    /// Compares up to four answers; more are left out. An id counts once: the later of two
    /// answers takes the place of the earlier one.
    #[must_use]
    pub fn new(answers: Vec<ComparedAnswer>) -> Self {
        let mut answers = distinct(answers, |a| &a.id);
        answers.truncate(MAX_ANSWERS);
        let mut this = Self {
            shell: Shell::new(),
            prompt: String::new(),
            answers,
            marks: true,
            unlike: false,
            blind: false,
            expanded: false,
            active: 0,
            vote: None,
            events: VecDeque::new(),
            phase: 0.,
        };
        this.compare();
        this
    }
    /// Shows the question above the answers.
    #[must_use]
    pub fn with_prompt(mut self, prompt: impl AsRef<str>) -> Self {
        self.prompt = bounded(prompt.as_ref(), MAX_TEXT);
        self
    }
    /// Hides the model names until the person has voted.
    #[must_use]
    pub fn with_blind(mut self, blind: bool) -> Self {
        self.blind = blind;
        self
    }
    /// Restores an earlier vote without an event.
    #[must_use]
    pub fn with_vote(mut self, vote: AnswerVote) -> Self {
        self.vote = Some(vote);
        self
    }
    /// Turns the marks on passages that differ on or off.
    pub fn set_marks(&mut self, on: bool) {
        self.marks = on;
        self.compare();
    }
    /// Appends text to an answer while it is written.
    pub fn push_text(&mut self, id: &str, chunk: &str) {
        if let Some(a) = self.answers.iter_mut().find(|a| a.id == id) {
            let room = MAX_TEXT.saturating_sub(a.text.len());
            if room > 0 {
                a.text.push_str(&bounded(chunk, room));
            }
        }
        self.compare();
    }
    /// Changes how far an answer is. Back to `Waiting` clears its text, time and cost, and takes
    /// back a vote: it was about the answer that is gone.
    pub fn set_state(&mut self, id: &str, state: AnswerState) {
        if let Some(a) = self.answers.iter_mut().find(|a| a.id == id) {
            if state == AnswerState::Waiting {
                let gone = a.state != AnswerState::Waiting || !a.text.is_empty();
                a.text.clear();
                (a.duration_ms, a.cost) = (None, None);
                if gone && self.vote.take().is_some() {
                    self.events.push_back(CompareEvent::Voted(None));
                }
            }
            a.state = state;
        }
        self.compare();
    }
    /// The text of an answer as it is shown, `None` when there is no such answer.
    #[must_use]
    pub fn text(&self, id: &str) -> Option<&str> {
        let answer = self.answers.iter().find(|a| a.id == id);
        answer.map(|a| a.text.as_str())
    }
    /// Sets time and cost once they are known.
    pub fn set_usage(&mut self, id: &str, duration_ms: u64, dollars: f64) {
        if let Some(i) = self.answers.iter().position(|a| a.id == id) {
            let a = self.answers[i].clone();
            self.answers[i] = a.with_duration_ms(duration_ms).with_cost(dollars);
        }
    }
    /// The current vote.
    #[must_use]
    pub fn vote(&self) -> Option<&AnswerVote> {
        self.vote.as_ref()
    }
    /// Passages only the answer `id` has, in reading order. Empty while answers are still
    /// written, when the marks are off and when the answers have almost nothing in common.
    #[must_use]
    pub fn differences(&self, id: &str) -> Vec<&str> {
        self.answers
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.unique.iter().map(|r| &a.text[r.clone()]).collect())
            .unwrap_or_default()
    }
    /// The next thing the person asked for.
    pub fn take_event(&mut self) -> Option<CompareEvent> {
        self.events.pop_front()
    }

    fn running(&self) -> bool {
        self.answers.iter().any(|a| a.state.running())
    }
    fn hidden(&self) -> bool {
        self.blind && self.vote.is_none()
    }
    /// `Swift`, or nothing while names are hidden.
    fn name(&self, i: usize) -> &str {
        if self.hidden() {
            ""
        } else {
            &self.answers[i].model
        }
    }
    fn title(&self, i: usize) -> String {
        match self.name(i) {
            "" => letter(i).to_owned(),
            name => format!("{}, {name}", letter(i)),
        }
    }

    /// Finds what only one answer says. Runs when an answer changes, never while painting.
    fn compare(&mut self) {
        for a in &mut self.answers {
            a.unique.clear();
        }
        self.unlike = false;
        if !self.marks || self.running() {
            return;
        }
        let words: Vec<Vec<(Range<usize>, String)>> =
            self.answers.iter().map(|a| words(&a.text)).collect();
        let usable: Vec<usize> = (0..words.len())
            .filter(|&i| !words[i].is_empty() && words[i].len() <= MAX_WORDS)
            .collect();
        if usable.len() < 2 {
            return;
        }
        let keys: Vec<Vec<&str>> = words
            .iter()
            .map(|w| w.iter().map(|(_, k)| k.as_str()).collect())
            .collect();
        let mut alone: Vec<Vec<bool>> = words.iter().map(|w| vec![true; w.len()]).collect();
        for (n, &i) in usable.iter().enumerate() {
            for &j in &usable[n + 1..] {
                let (mut a, mut b) = (0, 0);
                let changes = diff_slices(&keys[i], &keys[j]);
                let ends = (keys[i].len(), keys[j].len());
                let mut gaps: Vec<Gap> = changes
                    .iter()
                    .map(|c| (c.old.clone(), c.new.clone()))
                    .collect();
                slide(&mut gaps, &keys[i], &keys[j]);
                gaps.push((ends.0..ends.0, ends.1..ends.1));
                for (old, new) in gaps {
                    alone[i][a..old.start].fill(false);
                    alone[j][b..new.start].fill(false);
                    (a, b) = (old.end, new.end);
                }
            }
        }
        let total: usize = usable.iter().map(|&i| words[i].len()).sum();
        let shared: usize = usable
            .iter()
            .map(|&i| alone[i].iter().filter(|a| !**a).count())
            .sum();
        if shared * 5 < total && total > 8 {
            self.unlike = true;
            return;
        }
        for &i in &usable {
            self.answers[i].unique = runs(&words[i], &mut alone[i]);
        }
    }

    fn cast(&mut self, vote: AnswerVote) {
        self.vote = (self.vote.as_ref() != Some(&vote)).then_some(vote);
        self.events
            .push_back(CompareEvent::Voted(self.vote.clone()));
    }

    fn progress(&self) -> String {
        let n = self.answers.len();
        let busy = self.answers.iter().filter(|a| a.state.running()).count();
        if n == 0 {
            "No answers yet".into()
        } else if busy > 0 {
            format!("Writing, {} of {n} finished", n - busy)
        } else {
            count(n, "answer", "answers")
        }
    }

    /// Whether answer `i` is the cheapest or fastest by itself.
    fn leads(&self, i: usize, value: impl Fn(&ComparedAnswer) -> Option<f64>) -> bool {
        let Some(own) = value(&self.answers[i]) else {
            return false;
        };
        let mut others = self
            .answers
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .filter_map(|(_, a)| value(a))
            .peekable();
        others.peek().is_some() && others.all(|v| v > own)
    }

    fn column(
        &self,
        d: &mut Doc,
        i: usize,
        r: Rect,
        body_h: f32,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let a = &self.answers[i];
        let picked = self.vote == Some(AnswerVote::Answer(a.id.clone()));
        d.rect(
            r,
            t.radii.lg,
            Some(p.surface),
            Some(if picked {
                (t.input_border_width(), p.text)
            } else {
                (t.border_width(), p.border)
            }),
        );
        let (x, w) = (r.x + m.pad, (r.width - m.pad * 2.).max(1.));
        let mut y = r.y + m.pad;

        // Who: a letter, the model and the state.
        let head = Rect::new(x, y, w, s.s6);
        let tile = Rect::new(x, y, s.s6, s.s6);
        d.rect(tile, t.radii.sm, Some(p.surface_sunken), None);
        d.text_center(tile, letter(i), m.label, p.text);
        let state = a.state.label();
        let state_w = width_of(state, m.label, FontWeight::Medium);
        let glyph = s.s3 + s.s1_5;
        let name_x = tile.right() + s.s2;
        let name = if self.hidden() {
            "Name hidden"
        } else {
            &a.model
        };
        let name_w = (head.right() - state_w - glyph - s.s2 - name_x).max(0.);
        let ink = if self.hidden() { p.muted } else { p.text };
        d.strong(Rect::new(name_x, y, name_w, head.height), name, m.copy, ink);
        let state_x = head.right() - state_w;
        d.status(
            Point::new(state_x - glyph * 0.5 - s.s0_5, head.center().y),
            a.state.glyph(),
        );
        let state_r = Rect::new(state_x, y, state_w, head.height);
        if a.state == AnswerState::Writing {
            d.shimmer(state_r, state, m.label, self.phase);
        } else {
            d.text(state_r, state, m.label, p.muted);
        }
        y += head.height + s.s2;

        // What it took, on one scale for every answer.
        y += self.usage(d, i, Rect::new(x, y, w, 0.), m, ctx);

        // What it says.
        let lines = if self.expanded {
            usize::MAX
        } else {
            FOLDED_LINES
        };
        let body = Rect::new(x, y, w, body_h);
        if let AnswerState::Failed(why) = &a.state {
            let why = bounded(why, MAX_TEXT);
            let icon = Rect::new(x, y + s.s0_5, m.icon, m.icon);
            d.icon(icon, IconName::AlertCircle, p.danger);
            d.para(
                x + m.icon + s.s2,
                y,
                w - m.icon - s.s2,
                &why,
                m.copy,
                p.text,
            );
        } else if a.text.is_empty() && a.state.running() {
            for (k, share) in [1_f32, 0.86, 0.6].into_iter().enumerate() {
                let line = font::line_height(m.copy);
                let row = Rect::new(x, y + k as f32 * line + line * 0.3, w * share, line * 0.4);
                d.rect(row, t.radii.xs, Some(p.surface_sunken), None);
            }
        } else if a.text.is_empty() {
            d.text(
                Rect::new(x, y, w, font::line_height(m.copy)),
                "This model answered with nothing.",
                m.copy,
                p.muted,
            );
        } else {
            let mark = Mark {
                fill: p.accent_soft,
                line: p.accent_ink,
            };
            let marks = a.unique.iter().map(|r| (r.clone(), mark)).collect();
            marked(d, (x, y, w), &a.text, m.copy, p.text, marks, lines);
        }
        let mut about = match &a.state {
            AnswerState::Failed(why) => format!("Failed: {}", bounded(why, MAX_TEXT)),
            AnswerState::Done => String::new(),
            other => format!("{}. ", other.label()),
        };
        if !a.unique.is_empty() {
            let parts: Vec<&str> = a.unique.iter().map(|r| &a.text[r.clone()]).collect();
            about.push_str(&format!("Only in this answer: {}", parts.join("; ")));
        }
        let mut says = Semantics::new(AccessRole::Group).with_text_value(a.text.clone());
        if !about.is_empty() {
            says = says.described(about);
        }
        d.stop(
            Stop::new(BODY + i as u64, body, format!("Answer {}", self.title(i)))
                .passive(AccessRole::Group)
                .semantics(says),
        );
        y += body_h + s.s3;

        // What to do with it.
        let l = letter(i);
        let foot = Rect::new(x, y, w, m.row);
        if a.state.running() {
            d.stop(
                Stop::new(STOP + i as u64, foot, format!("Stop {l}"))
                    .labelled("Stop")
                    .chrome(Chrome::Button(ButtonVariant::Secondary))
                    .arrow(),
            );
        } else if matches!(a.state, AnswerState::Failed(_)) {
            d.stop(
                Stop::new(RETRY + i as u64, foot, format!("Try {l} again"))
                    .labelled("Try again")
                    .chrome(Chrome::Button(ButtonVariant::Secondary))
                    .arrow(),
            );
        } else if !self.running() {
            let name = format!("Prefer {l}");
            d.stop(
                Stop::new(PREFER + i as u64, foot, &name)
                    .labelled(if picked {
                        format!("{l} preferred")
                    } else {
                        name.clone()
                    })
                    .chrome(Chrome::Choice(picked))
                    .semantics(Semantics::new(AccessRole::Button).pressed(picked))
                    .arrow(),
            );
            if picked {
                check_before(d, foot, &format!("{l} preferred"), m, ctx);
            }
        }
    }

    /// Time and cost as thin bars. Returns the height used.
    fn usage(&self, d: &mut Doc, i: usize, r: Rect, m: &Metrics, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let line = font::line_height(m.label) + s.s1;
        let time = |a: &ComparedAnswer| a.duration_ms.map(|v| v as f64);
        let cost = |a: &ComparedAnswer| a.cost;
        let mut y = r.y;
        let mut row =
            |label: &str, of: &dyn Fn(&ComparedAnswer) -> Option<f64>, show: String, best: &str| {
                let max = self.answers.iter().filter_map(of).fold(0., f64::max);
                let share =
                    of(&self.answers[i]).map(|v| if max > 0. { (v / max) as f32 } else { 0. });
                let label_w = width_of("Time", m.label, FontWeight::Medium) + s.s2;
                d.text(Rect::new(r.x, y, label_w, line), label, m.label, p.muted);
                let lead = self.leads(i, of);
                let shown = if lead {
                    format!("{show}, {best}")
                } else {
                    show
                };
                let value_w = width_of(&shown, m.label, FontWeight::Medium);
                let track_w = r.width - label_w - value_w - s.s2;
                let end = Rect::new(r.right() - value_w, y, value_w, line);
                d.text(end, &shown, m.label, if lead { p.text } else { p.muted });
                if let (Some(share), true) = (share, track_w > s.s5) {
                    let track = Rect::new(r.x + label_w, y + line * 0.5 - s.s0_5, track_w, s.s1);
                    let ink = if lead { p.text } else { p.muted };
                    d.draw(move |c, ctx| bar(c, track, share, ink, ctx.theme));
                }
                y += line;
            };
        if self.answers.iter().any(|a| a.duration_ms.is_some()) {
            let show = self.answers[i].duration_ms.map_or("–".into(), duration);
            row("Time", &time, show, "fastest");
        }
        if self.answers.iter().any(|a| a.cost.is_some()) {
            let show = self.answers[i].cost.map_or("–".into(), |c| money("$", c));
            row("Cost", &cost, show, "cheapest");
        }
        if y > r.y {
            let rule = y + s.s2;
            d.line(
                Point::new(r.x, rule),
                Point::new(r.right(), rule),
                p.border_subtle,
            );
            y = rule + s.s3;
        }
        y - r.y
    }

    /// Height of the text area that every visible column shares.
    fn body_height(
        &self,
        shown: &[usize],
        w: f32,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) -> (f32, bool) {
        let line = font::line_height(m.copy);
        let mut most = 1;
        for &i in shown {
            let a = &self.answers[i];
            let lines = match &a.state {
                AnswerState::Failed(why) => line_count(
                    &bounded(why, MAX_TEXT),
                    m.copy,
                    w - m.icon - ctx.theme.spacing.s2,
                ),
                state if a.text.is_empty() => 1 + 2 * usize::from(state.running()),
                _ => line_count(&a.text, m.copy, w),
            };
            most = most.max(lines);
        }
        let folds = most > FOLDED_LINES;
        if folds && !self.expanded {
            most = FOLDED_LINES;
        }
        (most as f32 * line, folds)
    }
}

/// `A` for the first answer.
fn letter(i: usize) -> &'static str {
    ["A", "B", "C", "D"].get(i).copied().unwrap_or("?")
}

/// A check mark in front of a centered label.
fn check_before(d: &mut Doc, r: Rect, text: &str, m: &Metrics, ctx: &UiContext<'_>) {
    let half = width_of(text, m.copy, FontWeight::Medium) * 0.5;
    let x = r.center().x - half - ctx.theme.spacing.s1_5 - m.icon;
    if x > r.x {
        let icon = Rect::new(x, r.center().y - m.icon * 0.5, m.icon, m.icon);
        d.icon(icon, IconName::Check, ctx.theme.palette.text);
    }
}

/// The words of `text` with the form they are compared in: lower case, without punctuation.
fn words(text: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(from)) => {
                let word = &text[from..i];
                let punctuation = |c: char| !c.is_alphanumeric();
                let (mut a, mut b) = (from, i);
                if word.chars().any(char::is_alphanumeric) {
                    a = i - word.trim_start_matches(punctuation).len();
                    b = from + word.trim_end_matches(punctuation).len();
                }
                out.push((a..b, text[a..b].to_lowercase()));
                start = None;
                if out.len() > MAX_WORDS {
                    break;
                }
            }
            _ => {}
        }
    }
    out
}

/// Words of one text and of the other that have no partner between two shared runs.
type Gap = (Range<usize>, Range<usize>);

/// Moves a lone shared word next to the shared run after it. Of "a lock around the cache. The
/// caller" and "a queue. The caller" the shared word is the second "the", not the first.
fn slide(gaps: &mut [Gap], a: &[&str], b: &[&str]) {
    // `from..to` has words only in this text, and the shared word stands before them.
    fn moved(end: &mut usize, next: &mut Range<usize>, words: &[&str]) {
        if next.start == *end + 1 && next.start < next.end && words[*end] == words[next.end - 1] {
            *end = next.end - 1;
            next.start = next.end;
        }
    }
    for i in 1..gaps.len() {
        let (before, after) = gaps.split_at_mut(i);
        if let (Some((old, new)), Some((next_old, next_new))) =
            (before.last_mut(), after.first_mut())
        {
            if next_new.start == next_new.end {
                moved(&mut old.end, next_old, a);
            } else if next_old.start == next_old.end {
                moved(&mut new.end, next_new, b);
            }
        }
    }
}

/// Joins neighboring lone words into passages. One short shared word between two of them belongs
/// to the passage, otherwise every "the" would cut a sentence in two.
fn runs(words: &[(Range<usize>, String)], alone: &mut [bool]) -> Vec<Range<usize>> {
    for i in 1..alone.len().saturating_sub(1) {
        if !alone[i] && alone[i - 1] && alone[i + 1] && words[i].1.len() <= 3 {
            alone[i] = true;
        }
    }
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut open = false;
    for ((range, _), alone) in words.iter().zip(alone) {
        if *alone {
            match out.last_mut() {
                Some(last) if open => last.end = range.end,
                _ => out.push(range.clone()),
            }
        }
        open = *alone;
    }
    out
}

impl Model for ResponseCompare {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "ResponseCompare"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named("Compare answers")
            .described(self.progress())
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let mut y = o.y;
        let n = self.answers.len();
        if !self.prompt.is_empty() {
            y += d.para(o.x, y, w, &self.prompt, t.type_scale.copy_lg, p.text) + s.s2;
        }
        // The state on the left, the switch on the right.
        let toggle = "Mark differences";
        let side = if ctx.compact { s.s6 } else { m.icon };
        let toggle_w = button_width(toggle, &m, ctx) + side;
        let status = self.progress();
        let settled = n > 1 && !self.running();
        let bar = Rect::new(o.x, y, w, m.row);
        let room = if settled { w - toggle_w - s.s2 } else { w };
        status_line(
            &mut d,
            STATUS,
            Rect::new(o.x, y, room.max(1.), bar.height),
            &status,
            p.muted,
            &m,
        );
        if settled {
            let r = Rect::new(o.x + w - toggle_w, y, toggle_w, m.row);
            d.stop(
                Stop::new(DIFFERENCES, r, toggle)
                    .chrome(Chrome::Button(ButtonVariant::Ghost))
                    .semantics(Semantics::new(AccessRole::Switch).checked(self.marks))
                    .labelled("")
                    .arrow(),
            );
            let check = Rect::new(r.x + s.s2, r.center().y - side * 0.5, side, side);
            if self.marks {
                d.rect(check, t.radii.xs, Some(p.accent), None);
                d.icon(check.inflate(-s.s0_5), IconName::Check, p.accent_text);
            } else {
                d.rect(
                    check,
                    t.radii.xs,
                    None,
                    Some((t.border_width(), p.field_border(false))),
                );
            }
            let x = check.right() + s.s1_5;
            let label = Rect::new(x, r.y, r.right() - x, r.height);
            d.text(label, toggle, m.copy, p.text);
        }
        y += m.row + s.s2;
        if n == 0 {
            d.height = y - o.y;
            return d;
        }
        if self.unlike {
            let text = "The answers share almost no wording, so nothing is marked.";
            let h = d.para(o.x, y, w, text, m.label, p.muted);
            d.stop(Stop::new(NOTE, Rect::new(o.x, y, w, h), text).passive(AccessRole::StaticText));
            y += h + s.s2;
        }

        // Side by side while every column can hold a readable line.
        let gap = s.s3;
        let column_w = (w - gap * (n - 1) as f32) / n as f32;
        let wide = n == 1 || column_w >= s.s8 * 7.;
        let active = self.active.min(n - 1);
        let shown: Vec<usize> = if wide { (0..n).collect() } else { vec![active] };
        let column_w = if wide { column_w } else { w };
        if !wide {
            let gap = target_gap(ctx);
            let tab_w = (w - gap * (n - 1) as f32) / n as f32;
            for i in 0..n {
                let r = Rect::new(o.x + i as f32 * (tab_w + gap), y, tab_w, m.row);
                let on = i == active;
                d.stop(
                    Stop::new(TAB + i as u64, r, self.title(i))
                        .labelled("")
                        .chrome(Chrome::Choice(on))
                        .described(self.answers[i].state.label())
                        .semantics(Semantics::new(AccessRole::Tab).selected(on))
                        .arrow(),
                );
                let center = Point::new(r.x + s.s2 + s.s1_5, r.center().y);
                d.status(center, self.answers[i].state.glyph());
                let x = center.x + s.s1_5 + s.s1_5;
                let room = (r.right() - x - s.s1).max(0.);
                let fits = |i: usize| {
                    let text = format!("{} {}", letter(i), self.name(i));
                    width_of(&text, m.copy, FontWeight::Medium) <= room
                };
                // All names or only letters; the card below says the full name.
                let all = (0..n).all(fits);
                let text = match self.name(i) {
                    _ if !all => letter(i).to_owned(),
                    "" => letter(i).to_owned(),
                    name => format!("{} {name}", letter(i)),
                };
                let ink = if on { p.text } else { p.muted };
                d.text(Rect::new(x, r.y, room, r.height), &text, m.copy, ink);
            }
            y += m.row + s.s2;
        }
        let inner = (column_w - m.pad * 2.).max(1.);
        let (body_h, folds) = self.body_height(&shown, inner, &m, ctx);
        let mut scratch = Doc::new();
        let usage_h = self.usage(&mut scratch, 0, Rect::new(0., 0., inner, 0.), &m, ctx);
        let voting = !self.running();
        let foot = shown
            .iter()
            .any(|&i| self.answers[i].state != AnswerState::Done)
            || voting;
        let h =
            m.pad * 2. + s.s6 + s.s2 + usage_h + body_h + s.s3 + if foot { m.row } else { -s.s3 };
        for (k, &i) in shown.iter().enumerate() {
            let r = Rect::new(o.x + k as f32 * (column_w + gap), y, column_w, h);
            self.column(&mut d, i, r, body_h, &m, ctx);
        }
        y += h + s.s3;

        let mut labels = Vec::new();
        if folds {
            labels.push(if self.expanded {
                "Show less"
            } else {
                "Show whole answers"
            });
        }
        if voting && n > 1 {
            labels.extend(["Tie", if n == 2 { "Neither" } else { "None of them" }]);
        }
        if !labels.is_empty() {
            let (rects, used) = button_row(o.x, y, w, &labels, &m, ctx);
            for (r, text) in rects.into_iter().zip(&labels) {
                let (key, vote) = match *text {
                    "Tie" => (TIE, Some(AnswerVote::Tie)),
                    "Neither" | "None of them" => (NEITHER, Some(AnswerVote::Neither)),
                    _ => (EXPAND, None),
                };
                let stop = Stop::new(key, r, *text).arrow();
                d.stop(match vote {
                    Some(vote) => {
                        let on = self.vote == Some(vote);
                        stop.chrome(Chrome::Choice(on))
                            .semantics(Semantics::new(AccessRole::Button).pressed(on))
                    }
                    None => stop
                        .chrome(Chrome::Button(ButtonVariant::Ghost))
                        .expanded(self.expanded),
                });
            }
            y += used;
        } else {
            y -= s.s3;
        }
        d.height = y - o.y;
        d
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let Event::KeyDown { key, modifiers, .. } = e else {
            return None;
        };
        if modifiers.alt || modifiers.ctrl || modifiers.meta {
            return None;
        }
        let at = self.shell.nav.focus_key(ctx, self.shell.id)?;
        let i = at.checked_sub(TAB).filter(|i| *i < MAX_ANSWERS as u64)? as usize;
        let to = match key {
            Key::ArrowRight => (i + 1).min(self.answers.len().saturating_sub(1)),
            Key::ArrowLeft => i.saturating_sub(1),
            _ => return None,
        };
        self.active = to;
        self.shell.nav.focus_on(TAB + to as u64);
        Some(EventResponse::HANDLED_REPAINT)
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        let id = |base: u64| {
            let i = key.checked_sub(base)? as usize;
            self.answers.get(i).map(|a| a.id.clone())
        };
        match key {
            DIFFERENCES => {
                self.marks = !self.marks;
                self.compare();
            }
            TIE => self.cast(AnswerVote::Tie),
            NEITHER => self.cast(AnswerVote::Neither),
            EXPAND => self.expanded = !self.expanded,
            TAB..PREFER => self.active = (key - TAB) as usize,
            PREFER..STOP => {
                if let Some(id) = id(PREFER) {
                    self.cast(AnswerVote::Answer(id));
                }
            }
            STOP..RETRY => {
                if let Some(id) = id(STOP) {
                    self.events.push_back(CompareEvent::Stop(id));
                }
            }
            _ => {
                if let Some(id) = id(RETRY) {
                    self.events.push_back(CompareEvent::Retry(id));
                }
            }
        }
        EventResponse::HANDLED_REPAINT
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        let writing = Model::animating(self, ctx);
        tick_phase(&mut self.phase, dt_ms, writing, ctx)
    }
    fn animating(&self, ctx: &UiContext<'_>) -> bool {
        !ctx.theme.motion.reduced && self.answers.iter().any(|a| a.state == AnswerState::Writing)
    }
}
model_widget!(ResponseCompare);
