//! [`TokenView`]: a model's text with how sure it was of every token.
use super::super::common::{Chrome, Doc, Metrics, Model, Shell, Stop, metrics, model_widget};
use super::{MAX_NAME, bar, bounded, button_width, percent, unit, width_of};
use crate::{
    AccessActionKind, AccessRole, AccessValue, Canvas, Color, CornerRadii, Event, EventResponse,
    FontWeight, IconName, Key, MouseButton, Point, Rect, Semantics, Theme, UiContext, font,
    text::{Selection, TextLayout},
    theme_presets::data_color,
    widgets::ButtonVariant,
};
use std::{cell::RefCell, collections::VecDeque, ops::Range, rc::Rc};

/// Tokens laid out at most. The widget says how many it leaves out.
const MAX_TOKENS: usize = 5000;
/// Alternatives listed per token, the chosen one included.
const MAX_ROWS: usize = 5;
/// Below this a token counts as uncertain.
const UNCERTAIN: f32 = 0.6;

const NEXT: u64 = 1;
const READER: u64 = 2;
const SUMMARY: u64 = 3;
const NOTE: u64 = 4;
const ALTERNATIVE: u64 = 100;

/// One token of a model's answer with its probability.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoredToken {
    text: String,
    probability: f32,
    alternatives: Vec<(String, f32)>,
}

impl ScoredToken {
    /// A token the model chose with `probability` between 0 and 1.
    #[must_use]
    pub fn new(text: impl Into<String>, probability: f32) -> Self {
        Self {
            text: text.into(),
            probability: unit(probability),
            alternatives: Vec::new(),
        }
    }
    /// What the model could have written instead. The chosen token may be among them.
    #[must_use]
    pub fn with_alternatives<S: Into<String>>(
        mut self,
        alternatives: impl IntoIterator<Item = (S, f32)>,
    ) -> Self {
        self.alternatives = alternatives
            .into_iter()
            .map(|(text, p)| (text.into(), unit(p)))
            .filter(|(text, _)| *text != self.text)
            .take(64)
            .collect();
        self.alternatives.sort_by(|a, b| b.1.total_cmp(&a.1));
        self.alternatives.truncate(MAX_ROWS - 1);
        self
    }
}

/// Something a [`TokenView`] asks the application to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenEvent {
    /// Continue the answer from this token on with another text.
    Branch {
        /// Index of the token to replace.
        token: usize,
        /// The alternative to write there.
        text: String,
    },
}

/// How sure the model was, in the four steps the text shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Sure,
    Likely,
    Unsure,
    Guess,
}

impl Level {
    const ALL: [Self; 4] = [Self::Sure, Self::Likely, Self::Unsure, Self::Guess];
    fn of(p: f32) -> Self {
        if p >= 0.9 {
            Self::Sure
        } else if p >= UNCERTAIN {
            Self::Likely
        } else if p >= 0.3 {
            Self::Unsure
        } else {
            Self::Guess
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Sure => "sure",
            Self::Likely => "likely",
            Self::Unsure => "unsure",
            Self::Guess => "a guess",
        }
    }
    fn range(self) -> &'static str {
        match self {
            Self::Sure => "90% and up",
            Self::Likely => "from 60%",
            Self::Unsure => "from 30%",
            Self::Guess => "below 30%",
        }
    }
    /// Thicker lines and stronger fills mean less certain; the thickness alone tells them apart.
    fn look(self, t: &Theme) -> (f32, Color, Color) {
        let ink = data_color(t, 1);
        let (line, fill) = match self {
            Self::Sure => (0., 0.),
            Self::Likely => (1., 0.),
            Self::Unsure => (2., 0.13),
            Self::Guess => (4., 0.26),
        };
        (line * t.border_width(), ink, ink.with_alpha(fill))
    }
}

/// The wrapped text with the rectangles of every token, relative to the text's origin.
#[derive(Debug)]
struct Placed {
    text: String,
    layout: TextLayout,
    ranges: Vec<Range<usize>>,
    rects: Vec<Vec<Rect>>,
}

#[derive(Debug, PartialEq)]
struct PlacedKey(f32, f32, u64, u64);

/// A model's text where every token shows how likely it was, with the alternatives of the token
/// under the pointer or the keyboard.
///
/// Certain tokens stay plain. The less certain a token was, the thicker its underline, so the
/// places worth checking stand out without color. The strip on top shows the whole text at once.
/// With [`with_branching`](Self::with_branching) an alternative can be picked to continue the
/// answer from there.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut view = TokenView::new(vec![
///     ScoredToken::new("Use a", 0.98),
///     ScoredToken::new(" lock", 0.41).with_alternatives([(" queue", 0.33)]),
/// ])
/// .with_branching(true);
/// assert_eq!(view.current(), Some(1));
/// if let Some(TokenEvent::Branch { token, text }) = view.take_event() {
///     // Ask the model to continue after `token` with `text`.
/// #   let _ = (token, text);
/// }
/// ```
#[derive(Debug)]
pub struct TokenView {
    shell: Shell,
    tokens: Vec<ScoredToken>,
    left_out: usize,
    selected: Option<usize>,
    hovered: Option<usize>,
    branching: bool,
    revision: u64,
    placed: RefCell<Option<(PlacedKey, Rc<Placed>)>>,
    events: VecDeque<TokenEvent>,
    /// Where the strip and the text were laid out.
    strip: Rect,
    body: Rect,
}

impl TokenView {
    /// Shows `tokens` in reading order.
    #[must_use]
    pub fn new(mut tokens: Vec<ScoredToken>) -> Self {
        let left_out = tokens.len().saturating_sub(MAX_TOKENS);
        tokens.truncate(MAX_TOKENS);
        Self {
            shell: Shell::new(),
            tokens,
            left_out,
            selected: None,
            hovered: None,
            branching: false,
            revision: 0,
            placed: RefCell::new(None),
            events: VecDeque::new(),
            strip: Rect::ZERO,
            body: Rect::ZERO,
        }
    }
    /// Lets the person pick an alternative, see [`TokenEvent::Branch`].
    #[must_use]
    pub fn with_branching(mut self, branching: bool) -> Self {
        self.branching = branching;
        self
    }
    /// Selects a token.
    #[must_use]
    pub fn with_selected(mut self, token: usize) -> Self {
        self.select(token);
        self
    }
    /// Appends a token while the answer is written.
    pub fn push_token(&mut self, token: ScoredToken) {
        if self.tokens.len() < MAX_TOKENS {
            self.tokens.push(token);
            self.revision += 1;
        } else {
            self.left_out += 1;
        }
    }
    /// Selects a token.
    pub fn select(&mut self, token: usize) {
        self.selected = (token < self.tokens.len()).then_some(token);
    }
    /// The token whose alternatives are shown: the selected one, or the first uncertain one.
    #[must_use]
    pub fn current(&self) -> Option<usize> {
        self.selected.or_else(|| {
            let first = self.tokens.iter().position(|t| t.probability < UNCERTAIN);
            first.or((!self.tokens.is_empty()).then_some(0))
        })
    }
    /// Mean probability of the tokens shown, rounded to a tenth of a percent.
    #[must_use]
    pub fn average(&self) -> f32 {
        if self.tokens.is_empty() {
            return 0.;
        }
        let sum: f64 = self.tokens.iter().map(|t| f64::from(t.probability)).sum();
        ((sum / self.tokens.len() as f64 * 1000.).round() / 1000.) as f32
    }
    /// The next thing the person asked for.
    pub fn take_event(&mut self) -> Option<TokenEvent> {
        self.events.pop_front()
    }
    /// Where a token was laid out, one rectangle per line it touches.
    #[must_use]
    pub fn token_bounds(&self, token: usize, ctx: &UiContext<'_>) -> Vec<Rect> {
        let placed = self.place(self.body.width, metrics(ctx).copy);
        placed
            .rects
            .get(token)
            .map(|rects| rects.iter().map(|r| offset(*r, self.body)).collect())
            .unwrap_or_default()
    }

    fn uncertain(&self) -> usize {
        self.tokens
            .iter()
            .filter(|t| t.probability < UNCERTAIN)
            .count()
    }
    fn shown(&self) -> Option<usize> {
        self.hovered.or(self.current())
    }

    fn place(&self, width: f32, size: f32) -> Rc<Placed> {
        let key = PlacedKey(width, size, self.revision, font_revision());
        if let Some((k, placed)) = &*self.placed.borrow() {
            if *k == key {
                return Rc::clone(placed);
            }
        }
        let mut text = String::new();
        let mut ranges = Vec::with_capacity(self.tokens.len());
        for token in &self.tokens {
            let start = text.len();
            let shown = bounded(
                &token.text.replace("\r\n", "\n").replace('\r', "\n"),
                MAX_NAME,
            );
            // A line break is a token too, so it needs something to point at.
            if shown.contains('\n') {
                text.push_str(&shown.replace('\n', "↵\n"));
                let end = if shown.ends_with('\n') {
                    text.len() - 1
                } else {
                    text.len()
                };
                ranges.push(start..end);
            } else {
                text.push_str(&shown);
                ranges.push(start..text.len());
            }
        }
        let layout = TextLayout::wrapped(&text, size, FontWeight::Regular, width.max(1.)).aligned();
        let mut rects = Vec::with_capacity(ranges.len());
        let mut line = 0;
        for range in &ranges {
            while line + 1 < layout.lines.len()
                && layout.lines[line].end_with_newline <= range.start
            {
                line += 1;
            }
            let mut last = line;
            while last + 1 < layout.lines.len() && layout.lines[last].end_with_newline < range.end {
                last += 1;
            }
            let mut parts =
                layout.selection_on_lines(Selection::new(range.start, range.end), line..last + 1);
            // A word that wrapped left its space on the line before, where nobody looks for it.
            let alone = |r: &Rect| r.width <= size * 0.5;
            if parts.len() > 1 && text[range.clone()].starts_with(' ') && alone(&parts[0]) {
                parts.remove(0);
            }
            rects.push(parts);
        }
        let placed = Rc::new(Placed {
            text,
            layout,
            ranges,
            rects,
        });
        *self.placed.borrow_mut() = Some((key, Rc::clone(&placed)));
        placed
    }

    fn hit(&self, pos: Point, ctx: &UiContext<'_>) -> Option<usize> {
        if self.tokens.is_empty() {
            return None;
        }
        if self.strip.contains_half_open(pos) {
            let f = (pos.x - self.strip.x) / self.strip.width.max(1.);
            return Some(((f * self.tokens.len() as f32) as usize).min(self.tokens.len() - 1));
        }
        if !self.body.contains_half_open(pos) {
            return None;
        }
        let placed = self.place(self.body.width, metrics(ctx).copy);
        let at = Point::new(pos.x - self.body.x, pos.y - self.body.y);
        placed
            .rects
            .iter()
            .position(|rects| rects.iter().any(|r| r.contains_half_open(at)))
    }

    /// The token on the line above or below that is closest to the current one.
    fn step_line(&self, from: usize, down: bool, ctx: &UiContext<'_>) -> usize {
        let placed = self.place(self.body.width, metrics(ctx).copy);
        let Some(here) = placed.rects.get(from).and_then(|r| r.first()) else {
            return from;
        };
        let beyond = |r: &Rect| {
            if down {
                r.y > here.y + 1.
            } else {
                r.y < here.y - 1.
            }
        };
        let row = placed
            .rects
            .iter()
            .filter_map(|r| r.first())
            .filter(|r| beyond(r))
            .map(|r| r.y)
            .min_by(|a, b| (a - here.y).abs().total_cmp(&(b - here.y).abs()));
        let Some(row) = row else { return from };
        placed
            .rects
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.first().map(|r| (i, *r)))
            .filter(|(_, r)| (r.y - row).abs() < 1.)
            .min_by(|a, b| {
                let far = |r: Rect| (r.center().x - here.center().x).abs();
                far(a.1).total_cmp(&far(b.1))
            })
            .map_or(from, |(i, _)| i)
    }

    fn next_uncertain(&self) -> Option<usize> {
        let from = self.current().map_or(0, |i| i + 1);
        let n = self.tokens.len();
        (from..n)
            .chain(0..from.min(n))
            .find(|&i| self.tokens[i].probability < UNCERTAIN)
    }

    fn step(&mut self, by: isize) -> EventResponse {
        if let Some(i) = self.current() {
            let last = self.tokens.len().saturating_sub(1);
            self.select(i.saturating_add_signed(by).min(last));
            self.hovered = None;
        }
        EventResponse::HANDLED_REPAINT
    }

    /// The panel with the current token and what else it could have been.
    fn detail(&self, d: &mut Doc, x: f32, y: f32, w: f32, m: &Metrics, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let Some(i) = self.shown() else { return 0. };
        let token = &self.tokens[i];
        let rows = self
            .tokens
            .iter()
            .map(|t| t.alternatives.len() + 1)
            .max()
            .unwrap_or(1);
        let gap = super::target_gap(ctx);
        let row_h = if self.branching { m.row } else { s.s6 };
        let head_h = font::line_height(m.copy).max(s.s6);
        let h = m.pad * 2. + head_h + s.s1 + rows as f32 * (row_h + gap) - gap;
        d.rect(
            Rect::new(x, y, w, h),
            t.radii.md,
            Some(p.surface_sunken),
            None,
        );
        let (ix, iw) = (x + m.pad, (w - m.pad * 2.).max(1.));
        let mut yy = y + m.pad;
        let place = format!("Token {} of {}", i + 1, self.tokens.len());
        let place_w = width_of(&place, m.label, FontWeight::Medium);
        let title = format!(
            "{}, {}",
            quoted(&token.text),
            Level::of(token.probability).label()
        );
        d.strong(
            Rect::new(ix, yy, (iw - place_w - s.s2).max(1.), head_h),
            &title,
            m.copy,
            p.text,
        );
        d.text(
            Rect::new((ix + iw - place_w).max(ix), yy, place_w.min(iw), head_h),
            &place,
            m.label,
            p.muted,
        );
        yy += head_h + s.s1;
        let mut options: Vec<(&str, f32, bool)> = vec![(&token.text, token.probability, true)];
        options.extend(
            token
                .alternatives
                .iter()
                .map(|(t, p)| (t.as_str(), *p, false)),
        );
        options.sort_by(|a, b| b.1.total_cmp(&a.1));
        let icon_w = m.icon + s.s1_5;
        let value_w = width_of("100%", m.label, FontWeight::Medium);
        let name_w = options
            .iter()
            .map(|(text, ..)| width_of(&quoted(text), m.copy, FontWeight::Medium))
            .fold(0., f32::max)
            .min(iw * 0.45);
        for (k, (text, share, chosen)) in options.into_iter().enumerate() {
            let r = Rect::new(ix, yy, iw, row_h);
            let name = quoted(text);
            let stop = Stop::new(ALTERNATIVE + k as u64, r, &name);
            if chosen || !self.branching {
                let about = if chosen { "chosen, " } else { "" };
                d.stop(
                    stop.described(format!("{about}{}", percent(share)))
                        .passive(AccessRole::ListItem),
                );
            } else {
                d.stop(
                    stop.chrome(Chrome::Row)
                        .described(format!("{}. Continue from here with this", percent(share)))
                        .arrow(),
                );
            }
            let pad = if self.branching { s.s2 } else { 0. };
            if chosen {
                let icon = Rect::new(r.x + pad, r.center().y - m.icon * 0.5, m.icon, m.icon);
                d.icon(icon, IconName::Check, p.text);
            }
            let tx = r.x + pad + icon_w;
            d.text(
                Rect::new(tx, r.y, name_w, r.height),
                &name,
                m.copy,
                if chosen { p.text } else { p.muted },
            );
            let track_x = tx + name_w + s.s3;
            let value_x = r.right() - pad - value_w;
            let track_w = value_x - s.s3 - track_x;
            if track_w > s.s4 {
                let track = Rect::new(track_x, r.center().y - s.s1 * 0.5, track_w, s.s1);
                let ink = if chosen { p.text } else { p.muted };
                d.draw(move |c, ctx| bar(c, track, share, ink, ctx.theme));
            }
            let shown = percent(share);
            let shown_w = width_of(&shown, m.label, FontWeight::Medium);
            d.text(
                Rect::new(value_x + value_w - shown_w, r.y, shown_w, r.height),
                &shown,
                m.label,
                p.text,
            );
            yy += row_h + gap;
        }
        h
    }
}

fn font_revision() -> u64 {
    // A font that finishes loading changes the measured width of a letter pair.
    u64::from(
        font::measure_text("Ag", 100., FontWeight::Regular)
            .width
            .to_bits(),
    )
}

fn offset(r: Rect, by: Rect) -> Rect {
    Rect::new(r.x + by.x, r.y + by.y, r.width, r.height)
}

/// The token in quotation marks, or a word for what cannot be seen.
fn quoted(text: &str) -> String {
    let shown = bounded(text, MAX_NAME);
    match shown.as_str() {
        "" => "nothing".into(),
        s if s.contains('\n') && s.trim().is_empty() => "line break".into(),
        s if s.trim().is_empty() => "space".into(),
        // Most tokens start with the space before their word, which only looks like a mistake.
        s => {
            let s = s.strip_prefix(' ').unwrap_or(s);
            format!("“{}”", s.replace('\n', "↵"))
        }
    }
}

/// One bar per token, or the least certain of several where they would be too thin.
fn paint_strip(c: &mut Canvas<'_>, r: Rect, values: &[f32], current: Option<usize>, t: &Theme) {
    let p = &t.palette;
    let n = values.len();
    if n == 0 || r.is_empty() {
        return;
    }
    let slots = n.min((r.width / 3.).floor().max(1.) as usize);
    let pitch = r.width / slots as f32;
    let gap = (pitch * 0.25).clamp(1., t.spacing.s1);
    let ink = data_color(t, 1);
    let marker = t.spacing.s1;
    let tall = r.height - marker;
    for i in 0..slots {
        let (from, to) = (i * n / slots, ((i + 1) * n / slots).max(i * n / slots + 1));
        let v = values[from..to].iter().copied().fold(1., f32::min);
        let h = (tall * v).max(2.);
        let bar = Rect::new(
            r.x + i as f32 * pitch + gap * 0.5,
            r.y + tall - h,
            pitch - gap,
            h,
        );
        let sure = v >= UNCERTAIN;
        c.fill_rounded_rect(
            bar,
            CornerRadii::all((bar.width * 0.5).min(t.radii.xs * 0.5)),
            if sure { p.border_strong } else { ink },
        );
        if current.is_some_and(|k| (from..to).contains(&k)) {
            let line = Rect::new(bar.x, r.bottom() - 2., bar.width.max(2.), 2.);
            c.fill_rect(line, p.text);
        }
    }
}

impl Model for TokenView {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "TokenView"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named("Token probabilities")
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let (x, iw) = (o.x + m.pad, (w - m.pad * 2.).max(1.));
        let mut y = o.y + m.pad;
        let unsure = self.uncertain();
        let summary = if self.tokens.is_empty() {
            "No tokens yet".to_owned()
        } else {
            format!(
                "{} sure on average, {unsure} uncertain",
                percent(self.average())
            )
        };
        let next = "Next uncertain";
        let next_w = button_width(next, &m, ctx);
        let beside =
            unsure > 0 && width_of(&summary, m.copy, FontWeight::Medium) + next_w + s.s2 <= iw;
        let room = if beside { iw - next_w - s.s2 } else { iw };
        let row = if beside {
            m.row
        } else {
            font::line_height(m.copy)
        };
        let line = Rect::new(x, y, room.max(1.), row);
        d.text(line, &summary, m.copy, p.text);
        d.stop(Stop::new(SUMMARY, line, &summary).passive(AccessRole::StaticText));
        if unsure > 0 {
            let nx = if beside {
                x + iw - next_w
            } else {
                y += row + s.s2;
                x
            };
            d.stop(
                Stop::new(NEXT, Rect::new(nx, y, next_w, m.row), next)
                    .chrome(Chrome::Button(ButtonVariant::Secondary))
                    .arrow(),
            );
        }
        y += if unsure > 0 { m.row } else { row } + s.s2;
        if !self.tokens.is_empty() {
            let shown = self.shown();
            let strip = Rect::new(x, y, iw, s.s6 + s.s1);
            let values: Rc<[f32]> = self.tokens.iter().map(|t| t.probability).collect();
            let of = Rc::clone(&values);
            d.draw(move |c, ctx| paint_strip(c, strip, &of, shown, ctx.theme));
            y += strip.height + s.s2;
            let placed = self.place(iw, m.copy);
            // On touch even one line of text is a full-height target.
            let body = Rect::new(x, y, iw, placed.layout.size.height);
            let ink = p.text;
            d.draw(move |c, ctx| paint_tokens(c, body, &placed, &values, shown, ink, ctx.theme));
            let whole = Rect::new(x, strip.y, iw, body.bottom() - strip.y);
            let n = self.tokens.len();
            let i = self.current().unwrap_or(0);
            let token = &self.tokens[i];
            let value = AccessValue::Number {
                now: (i + 1) as f64,
                min: if n == 1 { 0. } else { 1. },
                max: n as f64,
                step: 1.,
                text: Some(format!(
                    "{}, {}, {}",
                    quoted(&token.text),
                    percent(token.probability),
                    Level::of(token.probability).label()
                )),
            };
            d.stop(
                Stop::new(READER, whole, "Tokens").semantics(
                    Semantics::new(AccessRole::Slider)
                        .with_role_description("token text")
                        .with_value(value)
                        .with_actions(&[
                            AccessActionKind::Focus,
                            AccessActionKind::Increment,
                            AccessActionKind::Decrement,
                        ]),
                ),
            );
            y = body.bottom() + s.s3;
            if self.left_out > 0 {
                let note = format!(
                    "Only the first {} of {} tokens are shown",
                    n,
                    n + self.left_out
                );
                let h = d.para(x, y, iw, &note, m.label, p.muted);
                d.stop(
                    Stop::new(NOTE, Rect::new(x, y, iw, h), &note).passive(AccessRole::StaticText),
                );
                y += h + s.s2;
            }
            y += legend(&mut d, x, y, iw, &m, t) + s.s3;
            y += self.detail(&mut d, x, y, iw, &m, ctx);
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn laid_out(&mut self, doc: &Doc) {
        let whole = doc.stops().find(|s| s.key == READER).map(|s| s.rect);
        self.strip = Rect::ZERO;
        self.body = Rect::ZERO;
        if let Some((width, r)) = whole.map(|r| (r.width, r)) {
            let height = self
                .placed
                .borrow()
                .as_ref()
                .filter(|(k, _)| k.0 == width)
                .map_or(0., |(_, p)| p.layout.size.height);
            let top = r.bottom() - height;
            self.strip = Rect::new(r.x, r.y, r.width, (top - r.y).max(0.));
            self.body = Rect::new(r.x, top, r.width, height);
        }
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        match e {
            Event::PointerMove(pos) => {
                let hit = self.hit(*pos, ctx);
                if hit != self.hovered {
                    self.hovered = hit;
                    return Some(EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    });
                }
                None
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.hit(*pos, ctx) {
                    self.select(i);
                }
                None
            }
            Event::FocusLost => {
                self.hovered = None;
                None
            }
            Event::KeyDown { key, modifiers, .. }
                if !(modifiers.alt || modifiers.ctrl || modifiers.meta)
                    && self.shell.nav.focus_key(ctx, self.shell.id) == Some(READER) =>
            {
                let i = self.current()?;
                self.hovered = None;
                match key {
                    Key::ArrowRight => return Some(self.step(1)),
                    Key::ArrowLeft => return Some(self.step(-1)),
                    Key::ArrowDown => self.select(self.step_line(i, true, ctx)),
                    Key::ArrowUp => self.select(self.step_line(i, false, ctx)),
                    Key::Home => self.select(0),
                    Key::End => self.select(self.tokens.len() - 1),
                    _ => return None,
                }
                Some(EventResponse::HANDLED_REPAINT)
            }
            _ => None,
        }
    }
    fn adjust(&mut self, _key: u64, up: bool, _ctx: &UiContext<'_>) -> EventResponse {
        self.step(if up { 1 } else { -1 })
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        match key {
            NEXT => {
                if let Some(i) = self.next_uncertain() {
                    self.select(i);
                    self.hovered = None;
                }
            }
            ALTERNATIVE.. => {
                if let Some(i) = self.shown() {
                    let token = &self.tokens[i];
                    let mut options: Vec<(&str, f32)> = vec![(&token.text, token.probability)];
                    options.extend(token.alternatives.iter().map(|(t, p)| (t.as_str(), *p)));
                    options.sort_by(|a, b| b.1.total_cmp(&a.1));
                    if let Some((text, _)) = options.get((key - ALTERNATIVE) as usize) {
                        self.events.push_back(TokenEvent::Branch {
                            token: i,
                            text: (*text).to_owned(),
                        });
                    }
                }
            }
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(TokenView);

fn paint_tokens(
    c: &mut Canvas<'_>,
    body: Rect,
    placed: &Placed,
    values: &[f32],
    current: Option<usize>,
    ink: Color,
    t: &Theme,
) {
    let view = c.current_clip();
    let visible = |r: Rect| r.bottom() >= view.y && r.y <= view.bottom();
    for (i, rects) in placed.rects.iter().enumerate() {
        let (line, color, fill) = Level::of(values.get(i).copied().unwrap_or(1.)).look(t);
        if line <= 0. {
            continue;
        }
        let rtl = runs_left(placed, i);
        for r in rects
            .iter()
            .map(|r| offset(*r, body))
            .filter(|r| visible(*r))
        {
            // The space before a word belongs to its token but reads as a gap.
            let lead = if starts_with_space(placed, i) && r.x > body.x + 0.5 {
                (t.spacing.s1).min(r.width * 0.5)
            } else {
                0.
            };
            let left = if rtl { 0. } else { lead };
            let r = Rect::new(r.x + left, r.y, r.width - lead - 1., r.height);
            if r.width > 0. {
                c.fill_rect(r, fill);
                c.fill_rect(Rect::new(r.x, r.bottom() - line, r.width, line), color);
            }
        }
    }
    for (i, l) in placed.layout.lines.iter().enumerate() {
        if visible(offset(l.bounds, body)) {
            let at = Point::new(body.x, body.y + l.bounds.y);
            c.draw_text_line(&placed.layout, i, at, ink);
        }
    }
    let picked = current.and_then(|i| Some((i, placed.rects.get(i)?)));
    for (i, r) in picked
        .into_iter()
        .flat_map(|(i, rs)| rs.iter().map(move |r| (i, r)))
    {
        let r = offset(*r, body);
        let lead = if starts_with_space(placed, i) && r.x > body.x + 0.5 {
            t.spacing.s0_5.min(r.width * 0.5)
        } else {
            0.
        };
        let left = if runs_left(placed, i) { 0. } else { lead };
        let frame = Rect::new(r.x + left, r.y, r.width - lead, r.height).inflate(0.5);
        c.stroke_rounded_rect(
            frame,
            CornerRadii::all(t.radii.xs),
            t.input_border_width(),
            t.palette.text,
        );
    }
}

/// Whether the first letter of a token stands on its right.
fn runs_left(placed: &Placed, i: usize) -> bool {
    let range = placed.ranges.get(i).cloned().unwrap_or_default();
    crate::text::bidi::direction(&placed.text[range]).is_rtl()
}

fn starts_with_space(placed: &Placed, i: usize) -> bool {
    placed.ranges.get(i).is_some_and(|r| {
        let text = &placed.text[r.clone()];
        text.starts_with(' ') && !text.trim().is_empty()
    })
}

/// What the underlines mean. Returns the height used.
fn legend(d: &mut Doc, x: f32, y: f32, w: f32, m: &Metrics, t: &Theme) -> f32 {
    let (s, p) = (t.spacing, &t.palette);
    let line = font::line_height(m.label) + s.s1;
    let entries: Vec<(Level, String)> = Level::ALL[1..]
        .iter()
        .map(|l| (*l, format!("{} {}", capital(l.label()), l.range())))
        .collect();
    let widths = entries
        .iter()
        .map(|(_, text)| s.s5 + s.s1_5 + width_of(text, m.label, FontWeight::Medium));
    let (rects, size) = super::super::kit::flow(Point::new(x, y), w, line, s.s3, widths);
    for ((level, text), r) in entries.into_iter().zip(rects) {
        let swatch = Rect::new(r.x, r.y + s.s0_5, s.s5, r.height - s.s1);
        d.draw(move |c, ctx| {
            let (line, ink, fill) = level.look(ctx.theme);
            c.fill_rect(swatch, fill);
            c.fill_rect(
                Rect::new(swatch.x, swatch.bottom() - line, swatch.width, line),
                ink,
            );
        });
        let tx = swatch.right() + s.s1_5;
        d.text(
            Rect::new(tx, r.y, (r.right() - tx).max(0.), r.height),
            &text,
            m.label,
            p.muted,
        );
    }
    size.height
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
