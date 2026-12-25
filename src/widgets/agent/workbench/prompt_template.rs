//! [`PromptTemplate`]: a prompt whose variables are filled in where they stand.
use super::super::common::{
    Chrome, Doc, Field, Metrics, Model, Shell, Stop, metrics, model_widget,
};
use super::{
    MAX_TEXT, bounded, button_row, button_width, dashed_frame, flat, named, one_line, status_line,
    target_gap, width_of,
};
use crate::{
    AccessActionKind, AccessRole, Event, EventResponse, FontWeight, IconName, Key, Point, Rect,
    Semantics, UiContext, font,
    text::{Direction, TextLayout, WrapMode, bidi},
    widgets::{ButtonVariant, TextBox},
};

/// Most places a prompt can ask for something. Later ones stay plain text.
const MAX_SLOTS: usize = 64;
/// Longest variable name between the braces.
const MAX_VARIABLE: usize = 64;

const USE: u64 = 1;
const CLEAR: u64 = 2;
const MESSAGE: u64 = 3;
const TITLE: u64 = 4;
const SLOT: u64 = 100;
const OPTION: u64 = 1000;
const MIRROR: u64 = 5000;
const TEXT: u64 = 9000;

/// What a [`PromptVariable`] accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VariableKind {
    /// Any text of at most this many characters.
    Text {
        /// Longest value allowed.
        max_chars: usize,
    },
    /// A whole number in a range.
    Number {
        /// Smallest value allowed.
        min: i64,
        /// Largest value allowed.
        max: i64,
    },
    /// One of a few options.
    Choice(Vec<String>),
}

/// A gap in a [`PromptTemplate`], written `{{name}}` in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptVariable {
    name: String,
    label: String,
    hint: String,
    kind: VariableKind,
    required: bool,
    value: String,
    initial: String,
}

impl PromptVariable {
    /// A required text variable. The label is the name until [`Self::with_label`] changes it.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            label: one_line(&name),
            name,
            hint: String::new(),
            kind: VariableKind::Text { max_chars: 2000 },
            required: true,
            value: String::new(),
            initial: String::new(),
        }
    }
    /// What the person sees in the empty gap and what a screen reader calls it.
    #[must_use]
    pub fn with_label(mut self, label: impl AsRef<str>) -> Self {
        self.label = named(label.as_ref(), &self.name);
        self
    }
    /// A sentence of help shown while the variable is being filled in.
    #[must_use]
    pub fn with_hint(mut self, hint: impl AsRef<str>) -> Self {
        self.hint = one_line(hint.as_ref());
        self
    }
    /// Offers a few options instead of free text. Empty ones are left out.
    #[must_use]
    pub fn with_choices<S: AsRef<str>>(mut self, options: impl IntoIterator<Item = S>) -> Self {
        let options = options.into_iter().map(|o| one_line(o.as_ref()));
        // An option without a word cannot be told from the empty gap.
        let options = options.filter(|o| !o.trim().is_empty()).take(24);
        self.kind = VariableKind::Choice(options.collect());
        self
    }
    /// Accepts a whole number from `min` to `max`.
    #[must_use]
    pub fn with_number(mut self, min: i64, max: i64) -> Self {
        self.kind = VariableKind::Number { min, max };
        self
    }
    /// Accepts text of at most `max_chars` characters.
    #[must_use]
    pub fn with_max_chars(mut self, max_chars: usize) -> Self {
        self.kind = VariableKind::Text { max_chars };
        self
    }
    /// Allows the variable to stay empty.
    #[must_use]
    pub fn optional(mut self) -> Self {
        self.required = false;
        self
    }
    /// Starts with a value. "Clear" returns to it.
    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self.initial.clone_from(&self.value);
        self
    }
    /// `value` as the gap shows it, so that what the person reads is what the prompt will say.
    fn fitting(&self, value: &str) -> String {
        if self.editable() {
            flat(value)
        } else {
            one_line(value)
        }
    }

    fn problem(&self) -> Option<String> {
        let label = &self.label;
        let value = self.value.trim();
        if value.is_empty() {
            return self.required.then(|| format!("{label} is needed"));
        }
        match &self.kind {
            VariableKind::Text { max_chars } => {
                let over = self.value.chars().count().saturating_sub(*max_chars);
                let unit = if over == 1 { "character" } else { "characters" };
                (over > 0).then(|| format!("{label} is {over} {unit} too long"))
            }
            VariableKind::Number { min, max } => match value.parse::<i64>() {
                Ok(n) if (*min..=*max).contains(&n) => None,
                Ok(_) => Some(format!("{label} must be between {min} and {max}")),
                Err(_) => Some(format!("{label} must be a whole number")),
            },
            VariableKind::Choice(options) => (!options.contains(&self.value))
                .then(|| format!("{label} must be one of the options")),
        }
    }
    fn editable(&self) -> bool {
        !matches!(self.kind, VariableKind::Choice(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    /// Index of the variable, and whether this is the place to edit it.
    Slot(usize, bool),
}

/// A prompt with gaps that are filled in right where they stand in the sentence.
///
/// Write a gap as `{{name}}` and describe it with a [`PromptVariable`]; a gap without a
/// description takes any text. Tab and Enter move from gap to gap, options appear below the
/// prompt, and the prompt is only handed over once every value is acceptable. A name used twice
/// is edited once and repeated. Braces in a value never become another gap. A gap holds one line:
/// line breaks in a value become spaces, and characters that would disguise it are spelled out.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut prompt = PromptTemplate::new("Translate {{text}} into {{language}}.")
///     .with_variable(PromptVariable::new("language").with_choices(["Dutch", "Thai"]));
/// prompt.set_value("text", "good morning");
/// prompt.set_value("language", "Thai");
/// assert_eq!(prompt.rendered().as_deref(), Some("Translate good morning into Thai."));
/// if let Some(text) = prompt.take_submitted() {
///     // Send `text` to the model.
/// #   let _ = text;
/// }
/// ```
#[derive(Debug)]
pub struct PromptTemplate {
    shell: Shell,
    title: String,
    pieces: Vec<Piece>,
    variables: Vec<PromptVariable>,
    fields: Vec<Field>,
    current: usize,
    attempted: bool,
    changed: bool,
    submitted: Option<String>,
}

impl PromptTemplate {
    /// Reads the gaps out of `template`. Anything that is not a well-formed gap stays text.
    #[must_use]
    pub fn new(template: impl AsRef<str>) -> Self {
        let (pieces, names) = parse(&bounded(template.as_ref(), MAX_TEXT));
        let mut this = Self {
            shell: Shell::new(),
            title: String::new(),
            pieces,
            variables: names.into_iter().map(PromptVariable::new).collect(),
            fields: Vec::new(),
            current: 0,
            attempted: false,
            changed: false,
            submitted: None,
        };
        this.make_fields();
        this
    }
    /// Names the prompt above it.
    #[must_use]
    pub fn with_title(mut self, title: impl AsRef<str>) -> Self {
        self.title = one_line(title.as_ref());
        self
    }
    /// Describes one gap. A variable the text does not use is ignored.
    #[must_use]
    pub fn with_variable(mut self, variable: PromptVariable) -> Self {
        if let Some(slot) = self.variables.iter_mut().find(|v| v.name == variable.name) {
            *slot = variable;
            self.make_fields();
        }
        self
    }
    /// Fills one variable in.
    pub fn set_value(&mut self, name: &str, value: impl Into<String>) {
        if let Some(i) = self.variables.iter().position(|v| v.name == name) {
            self.write(i, value.into());
        }
    }
    /// The value of a variable, `None` when the prompt has no such gap.
    #[must_use]
    pub fn value(&self, name: &str) -> Option<&str> {
        self.variable(name).map(|v| v.value.as_str())
    }
    /// What is wrong with a variable, in words for the person.
    #[must_use]
    pub fn problem(&self, name: &str) -> Option<String> {
        self.variable(name).and_then(PromptVariable::problem)
    }
    /// The finished prompt, or `None` while a value is missing or not accepted.
    #[must_use]
    pub fn rendered(&self) -> Option<String> {
        if self.variables.iter().any(|v| v.problem().is_some()) {
            return None;
        }
        let mut out = String::new();
        for piece in &self.pieces {
            match piece {
                Piece::Text(text) => out.push_str(text),
                Piece::Slot(i, _) => out.push_str(&self.variables[*i].value),
            }
        }
        Some(out)
    }
    /// Whether a value changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// The finished prompt the person asked to use.
    pub fn take_submitted(&mut self) -> Option<String> {
        self.submitted.take()
    }

    fn variable(&self, name: &str) -> Option<&PromptVariable> {
        self.variables.iter().find(|v| v.name == name)
    }
    fn make_fields(&mut self) {
        for v in &mut self.variables {
            v.value = v.fitting(&v.value);
            v.initial = v.fitting(&v.initial);
        }
        self.fields = self
            .variables
            .iter()
            .enumerate()
            .filter(|(_, v)| v.editable())
            .map(|(i, v)| Field {
                key: SLOT + i as u64,
                input: TextBox::new()
                    .with_frameless(true)
                    .with_label(&v.label)
                    .with_value(&v.value),
            })
            .collect();
    }
    fn write(&mut self, i: usize, value: String) {
        let value = self.variables[i].fitting(&value);
        let key = SLOT + i as u64;
        if let Some(f) = self.fields.iter_mut().find(|f| f.key == key) {
            f.input.set_value(&value);
            self.variables[i].value = f.input.value().to_owned();
        } else {
            self.variables[i].value = value;
        }
    }
    fn step_choice(&mut self, i: usize, down: bool) {
        let Some(VariableKind::Choice(options)) = self.variables.get(i).map(|v| &v.kind) else {
            return;
        };
        let at = options.iter().position(|o| *o == self.variables[i].value);
        let last = options.len().saturating_sub(1);
        let to = match (at, down) {
            (None, _) => 0,
            (Some(k), true) => (k + 1).min(last),
            (Some(k), false) => k.saturating_sub(1),
        };
        if let Some(value) = options.get(to).cloned() {
            self.variables[i].value = value;
            self.changed = true;
        }
    }
    fn filled(&self) -> usize {
        self.variables
            .iter()
            .filter(|v| !v.value.trim().is_empty() && v.problem().is_none())
            .count()
    }
    /// The variable the lower part is about: the one with the focus, or the last that had it.
    fn current(&self) -> usize {
        let slot = self.shell.nav.focus.and_then(|k| k.checked_sub(SLOT));
        slot.map(|i| i as usize)
            .filter(|i| *i < self.variables.len())
            .unwrap_or(self.current)
    }
    /// The problem to show now. A gap that was never filled is only a problem once asked for.
    fn visible_problem(&self, i: usize) -> Option<String> {
        let v = &self.variables[i];
        let problem = v.problem()?;
        (self.attempted || !v.value.trim().is_empty()).then_some(problem)
    }
    fn submit(&mut self) {
        if let Some(i) = self.variables.iter().position(|v| v.problem().is_some()) {
            self.attempted = true;
            self.current = i;
            self.shell.nav.focus_on(SLOT + i as u64);
        } else {
            self.submitted = self.rendered();
        }
    }

    /// The prompt itself. Returns its height.
    /// The prompt with its gaps. Returns the height used.
    fn flow(&self, d: &mut Doc, o: Point, w: f32, m: &Metrics, ctx: &UiContext<'_>) -> f32 {
        // Wrapping does not depend on the heights, so a first round finds the rows with gaps.
        let tall = self
            .flow_rows(&mut Doc::new(), o, w, Vec::new(), m, ctx)
            .tall;
        let pen = self.flow_rows(d, o, w, tall, m, ctx);
        pen.y + pen.height() - o.y
    }
    fn runs_left(&self) -> bool {
        let text = self.pieces.iter().filter_map(|piece| match piece {
            Piece::Text(text) => bidi::strong(text),
            Piece::Slot(..) => None,
        });
        text.map(Direction::is_rtl).next().unwrap_or_default()
    }
    fn flow_rows(
        &self,
        d: &mut Doc,
        o: Point,
        w: f32,
        tall: Vec<bool>,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) -> Pen {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let gap = target_gap(ctx);
        let slot_h = if ctx.compact {
            m.row
        } else {
            t.control_heights.sm
        };
        let mut pen = Pen {
            x: o.x,
            y: o.y,
            from: o.x,
            run: String::new(),
            row: 0,
            tall,
            heights: (font::line_height(m.copy) + s.s0_5, slot_h + gap),
            turned: self.runs_left().then_some((o.x, o.x + w)),
        };
        for piece in &self.pieces {
            match piece {
                Piece::Text(text) => {
                    for (n, part) in text.split('\n').enumerate() {
                        if n > 0 {
                            pen.flush(d, m, p.text);
                            pen.newline(o.x);
                        }
                        for word in part.split_inclusive(' ') {
                            let solid = word.trim_end();
                            let wide = measure(solid, m.copy);
                            if pen.x > o.x && pen.x + wide > o.x + w {
                                pen.flush(d, m, p.text);
                                pen.newline(o.x);
                            }
                            if wide > w {
                                // One endless word breaks wherever it has to.
                                let l = TextLayout::layout(
                                    solid,
                                    m.copy,
                                    FontWeight::Medium,
                                    WrapMode::Word,
                                    Some(w),
                                );
                                for (k, _) in l.lines.iter().enumerate() {
                                    if k > 0 {
                                        pen.flush(d, m, p.text);
                                        pen.newline(o.x);
                                    }
                                    pen.push(l.line_text(k), m.copy);
                                }
                                pen.push(" ", m.copy);
                            } else {
                                pen.push(word, m.copy);
                            }
                        }
                    }
                }
                Piece::Slot(i, editable) => {
                    pen.flush(d, m, p.text);
                    let v = &self.variables[*i];
                    let choice = !v.editable();
                    let bad = self.visible_problem(*i).is_some();
                    let icon = if (choice || bad) && *editable {
                        m.icon + s.s1
                    } else {
                        0.
                    };
                    let empty = v.value.is_empty();
                    let shown = if empty { &v.label } else { &v.value };
                    let pad = s.s2;
                    let least = if ctx.compact { m.row } else { s.s6 };
                    let caret = t.focus_width;
                    let wide = (measure(shown, m.copy) + caret)
                        .max(if empty { measure(&v.label, m.copy) } else { 0. })
                        .max(least)
                        + pad * 2.
                        + icon;
                    let wide = wide.min(w);
                    if pen.x > o.x && pen.x + s.s1 + wide > o.x + w {
                        pen.newline(o.x);
                    }
                    // Room for the keyboard ring between the frame and the words beside it.
                    if pen.x > o.x {
                        pen.x += s.s1;
                    }
                    pen.mark_tall();
                    let r = pen.place(Rect::new(pen.x, pen.y + gap * 0.5, wide, slot_h));
                    self.slot(d, *i, *editable, r, pad, icon, bad, m, ctx);
                    pen.x += wide + s.s1;
                    pen.from = pen.x;
                }
            }
        }
        pen.flush(d, m, p.text);
        pen
    }

    #[allow(clippy::too_many_arguments)]
    fn slot(
        &self,
        d: &mut Doc,
        i: usize,
        editable: bool,
        r: Rect,
        pad: f32,
        icon: f32,
        bad: bool,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) {
        let t = ctx.theme;
        let p = &t.palette;
        let v = &self.variables[i];
        let key = SLOT + i as u64;
        let empty = v.value.is_empty();
        let shown = if empty { &v.label } else { &v.value };
        let inner = Rect::new(
            r.x + pad,
            r.y,
            (r.width - pad * 2. - icon).max(0.),
            r.height,
        );
        if !editable {
            // The same value again; it is edited at its first place.
            d.rect(r, t.radii.sm, Some(p.surface_sunken), None);
            d.text(inner, shown, m.copy, if empty { p.muted } else { p.text });
            let name = if empty {
                format!("{}, empty", v.label)
            } else {
                v.value.clone()
            };
            d.stop(
                Stop::new(MIRROR + d.cmds.len() as u64, r, name).passive(AccessRole::StaticText),
            );
            return;
        }
        let active = self.shell.nav.focus_key(ctx, self.shell.id) == Some(key);
        let hot = self.shell.nav.hover == Some(key);
        d.rect(
            r,
            t.radii.sm,
            Some(if empty { p.surface } else { p.accent_soft }),
            None,
        );
        let edge = if active {
            p.focus
        } else if bad {
            p.danger
        } else {
            p.field_border(hot)
        };
        let line = if active || bad {
            t.input_border_width()
        } else {
            t.border_width()
        };
        if empty && !active && !bad {
            d.draw(move |c, ctx| dashed_frame(c, r, line, edge, ctx.theme));
        } else {
            d.rect(r, t.radii.sm, None, Some((line, edge)));
        }
        if icon > 0. {
            let at = Rect::new(
                r.right() - pad - m.icon,
                r.center().y - m.icon * 0.5,
                m.icon,
                m.icon,
            );
            if bad {
                d.icon(at, IconName::AlertCircle, p.danger);
            } else {
                d.icon(at, IconName::ChevronDown, p.muted);
            }
        }
        if v.editable() {
            if empty {
                d.draw({
                    let (label, ink, size) = (shown.clone(), p.muted, m.copy);
                    move |c, _| {
                        let weight = FontWeight::Regular;
                        crate::widgets::line_label(c, inner, &label, size, weight, ink, false);
                    }
                });
            }
            // The field ends before the icon, so a long value never runs under it.
            let field = Rect::new(r.x, r.y, r.width - icon, r.height);
            d.stop(Stop::new(key, field, &v.label).field(pad));
        } else {
            d.text(inner, shown, m.copy, if empty { p.muted } else { p.text });
            let mut says = Semantics::new(AccessRole::ComboBox)
                .with_text_value(v.value.clone())
                .required(v.required)
                .invalid(bad)
                .with_actions(&[
                    AccessActionKind::Focus,
                    AccessActionKind::Increment,
                    AccessActionKind::Decrement,
                ]);
            if !v.hint.is_empty() {
                says = says.described(v.hint.clone());
            }
            d.stop(Stop::new(key, r, &v.label).semantics(says));
        }
    }

    /// Help, problems and options for the current variable. Returns the height used.
    fn tray(&self, d: &mut Doc, x: f32, y: f32, w: f32, m: &Metrics, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let Some(v) = self.variables.get(self.current()) else {
            return 0.;
        };
        let problem = self.visible_problem(self.current());
        let line_h = font::line_height(m.label).max(m.icon);
        let mut tx = x;
        if problem.is_some() {
            let icon = Rect::new(x, y + (line_h - m.icon) * 0.5, m.icon, m.icon);
            d.icon(icon, IconName::AlertCircle, p.danger);
            tx += m.icon + s.s1_5;
        }
        let text = match (&problem, &v.kind) {
            (Some(problem), _) => problem.clone(),
            (None, _) if !v.hint.is_empty() => format!("{}: {}", v.label, v.hint),
            (None, VariableKind::Number { min, max }) => {
                format!("{}: a number from {min} to {max}", v.label)
            }
            (None, VariableKind::Choice(_)) => format!("{}: pick one", v.label),
            (None, _) => format!("{}: any text", v.label),
        };
        let room = (x + w - tx).max(1.);
        let ink = if problem.is_some() { p.text } else { p.muted };
        status_line(d, MESSAGE, Rect::new(tx, y, room, line_h), &text, ink, m);
        let mut used = line_h;
        if let VariableKind::Choice(options) = &v.kind {
            let widths = options.iter().map(|o| button_width(o, m, ctx));
            let gap = target_gap(ctx).max(s.s1_5);
            let (rects, size) =
                super::super::kit::flow(Point::new(x, y + used + s.s2), w, m.row, gap, widths);
            for (k, (option, r)) in options.iter().zip(rects).enumerate() {
                let on = *option == v.value;
                d.stop(
                    Stop::new(OPTION + k as u64, r, option)
                        .chrome(Chrome::Choice(on))
                        .semantics(Semantics::new(AccessRole::Radio).checked(on))
                        .arrow(),
                );
            }
            used += s.s2 + size.height;
        }
        used
    }
}

/// Where the next word goes, and the words of the line that are not drawn yet.
struct Pen {
    x: f32,
    y: f32,
    from: f32,
    run: String,
    row: usize,
    /// Which rows hold a gap, as known so far.
    tall: Vec<bool>,
    /// Height of a row of words and of one with a gap.
    heights: (f32, f32),
    /// The edges of the prompt, when it is written from the right one.
    turned: Option<(f32, f32)>,
}
impl Pen {
    fn place(&self, r: Rect) -> Rect {
        match self.turned {
            Some((left, right)) => Rect::new(left + right - r.right(), r.y, r.width, r.height),
            None => r,
        }
    }
    fn height(&self) -> f32 {
        if self.tall.get(self.row) == Some(&true) {
            self.heights.1
        } else {
            self.heights.0
        }
    }
    fn mark_tall(&mut self) {
        if self.tall.len() <= self.row {
            self.tall.resize(self.row + 1, false);
        }
        self.tall[self.row] = true;
    }
    fn push(&mut self, text: &str, size: f32) {
        self.run.push_str(text);
        self.x = self.from + measure(&self.run, size);
    }
    fn flush(&mut self, d: &mut Doc, m: &Metrics, ink: crate::Color) {
        if !self.run.trim().is_empty() {
            let r = Rect::new(self.from, self.y, self.x - self.from + 1., self.height());
            let r = self.place(r);
            if self.turned.is_some() || bidi::has_rtl(&self.run) {
                let side = if self.turned.is_some() {
                    Direction::RightToLeft
                } else {
                    Direction::LeftToRight
                };
                let (run, size) = (self.run.clone(), m.copy);
                d.draw(move |c, _| {
                    let weight = FontWeight::Medium;
                    crate::widgets::paragraph_line(c, r, &run, size, weight, ink, side);
                });
            } else {
                d.text(r, &self.run, m.copy, ink);
            }
            d.stop(
                Stop::new(TEXT + d.cmds.len() as u64, r, self.run.trim())
                    .passive(AccessRole::StaticText),
            );
        }
        self.run.clear();
        self.from = self.x;
    }
    fn newline(&mut self, x: f32) {
        self.x = x;
        self.from = x;
        self.y += self.height();
        self.row += 1;
    }
}

fn measure(text: &str, size: f32) -> f32 {
    font::measure_text(text, size, FontWeight::Medium).width
}

/// Splits a template into text and gaps, and lists the names in order of appearance.
fn parse(text: &str) -> (Vec<Piece>, Vec<String>) {
    let mut pieces = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    let mut slots = 0;
    while let Some(at) = rest.find("{{") {
        // The innermost pair counts, and looking for its end stays within a name's length.
        let inside = &rest[at + 2..];
        let name = inside
            .char_indices()
            .take(MAX_VARIABLE + 8)
            .find(|(_, c)| matches!(c, '{' | '}' | '\n'))
            .filter(|(i, _)| inside[*i..].starts_with("}}"))
            .map(|(i, _)| (inside[..i].trim(), at + 2 + i + 2));
        let good = |n: &str| {
            !n.is_empty()
                && n.len() <= MAX_VARIABLE
                && n.chars().all(|c| c.is_alphanumeric() || " _-.".contains(c))
        };
        match name {
            Some((name, end)) if good(name) && slots < MAX_SLOTS => {
                plain.push_str(&rest[..at]);
                if !plain.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut plain)));
                }
                let known = names.iter().position(|n| n == name);
                let i = known.unwrap_or(names.len());
                if known.is_none() {
                    names.push(name.to_owned());
                }
                pieces.push(Piece::Slot(i, known.is_none()));
                slots += 1;
                rest = &rest[end..];
            }
            _ => {
                plain.push_str(&rest[..=at]);
                rest = &rest[at + 1..];
            }
        }
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        pieces.push(Piece::Text(plain));
    }
    (pieces, names)
}

impl Model for PromptTemplate {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "PromptTemplate"
    }
    fn semantics(&self) -> Semantics {
        let name = if self.title.is_empty() {
            "Prompt"
        } else {
            &self.title
        };
        Semantics::new(AccessRole::Group)
            .named(name)
            .described(format!(
                "{} of {} filled in",
                self.filled(),
                self.variables.len()
            ))
    }
    fn fields(&self) -> &[Field] {
        &self.fields
    }
    fn fields_mut(&mut self) -> &mut [Field] {
        &mut self.fields
    }
    fn edited(&mut self, key: u64, _ctx: &UiContext<'_>) {
        let value = self.fields.iter().find(|f| f.key == key);
        if let Some(value) = value.map(|f| f.input.value().to_owned()) {
            if let Some(v) = self.variables.get_mut((key - SLOT) as usize) {
                v.value = value;
                self.changed = true;
            }
        }
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let (x, iw) = (o.x + m.pad, (w - m.pad * 2.).max(1.));
        let mut y = o.y + m.pad;
        let total = self.variables.len();
        let progress = format!("{} of {total} filled in", self.filled());
        let head_h = font::line_height(m.copy).max(s.s6);
        if !self.title.is_empty() || total > 0 {
            let pw = if total > 0 {
                width_of(&progress, m.label, FontWeight::Medium)
            } else {
                0.
            };
            let title = Rect::new(x, y, (iw - pw - s.s2).max(1.), head_h);
            if !self.title.is_empty() {
                d.strong(title, &self.title, m.copy, p.text);
                d.stop(Stop::new(TITLE, title, &self.title).passive(AccessRole::Heading(3)));
            }
            let px = if self.title.is_empty() {
                x
            } else {
                x + iw - pw
            };
            d.text(Rect::new(px, y, pw, head_h), &progress, m.label, p.muted);
            y += head_h + s.s2;
        }
        if self.pieces.is_empty() {
            let line = Rect::new(x, y, iw, font::line_height(m.copy));
            d.text(line, "This prompt is empty.", m.copy, p.muted);
            y += line.height;
        }
        y += self.flow(&mut d, Point::new(x, y), iw, &m, ctx);
        if total > 0 {
            y += s.s3;
            d.line(Point::new(x, y), Point::new(x + iw, y), p.border_subtle);
            y += s.s3;
            y += self.tray(&mut d, x, y, iw, &m, ctx);
        }
        if !self.pieces.is_empty() {
            y += s.s3;
            let labels: &[&str] = if total > 0 {
                &["Use prompt", "Clear"]
            } else {
                &["Use prompt"]
            };
            let (rects, used) = button_row(x, y, iw, labels, &m, ctx);
            for (r, label) in rects.into_iter().zip(labels) {
                let (key, look) = if *label == "Clear" {
                    (CLEAR, ButtonVariant::Ghost)
                } else {
                    (USE, ButtonVariant::Primary)
                };
                d.stop(Stop::new(key, r, *label).chrome(Chrome::Button(look)));
            }
            y += used;
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn laid_out(&mut self, _doc: &Doc) {
        // Remembered for when the focus moves on to an option or a button.
        self.current = self.current();
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let Event::KeyDown { key, modifiers, .. } = e else {
            return None;
        };
        let at = self.shell.nav.focus_key(ctx, self.shell.id)?;
        if *key == Key::Enter && (modifiers.meta || modifiers.ctrl) {
            self.submit();
            return Some(EventResponse::HANDLED_REPAINT);
        }
        let i = at.checked_sub(SLOT).map(|i| i as usize)?;
        let v = self.variables.get(i)?;
        match key {
            Key::Enter => {
                let next = i + 1;
                self.shell.nav.focus_on(if next < self.variables.len() {
                    SLOT + next as u64
                } else {
                    USE
                });
                Some(EventResponse::HANDLED_REPAINT)
            }
            Key::ArrowDown | Key::ArrowUp if !v.editable() => {
                self.step_choice(i, *key == Key::ArrowDown);
                Some(EventResponse::HANDLED_REPAINT)
            }
            _ => None,
        }
    }
    fn adjust(&mut self, key: u64, up: bool, _ctx: &UiContext<'_>) -> EventResponse {
        if let Some(i) = key.checked_sub(SLOT) {
            self.step_choice(i as usize, up);
        }
        EventResponse::HANDLED_REPAINT
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        match key {
            USE => self.submit(),
            CLEAR => {
                for i in 0..self.variables.len() {
                    let initial = self.variables[i].initial.clone();
                    self.write(i, initial);
                }
                self.attempted = false;
                self.changed = true;
            }
            OPTION..MIRROR => {
                let k = (key - OPTION) as usize;
                let current = self.current();
                if let Some(v) = self.variables.get_mut(current) {
                    if let VariableKind::Choice(options) = &v.kind {
                        if let Some(value) = options.get(k).cloned() {
                            v.value = value;
                            self.changed = true;
                        }
                    }
                }
            }
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(PromptTemplate);
