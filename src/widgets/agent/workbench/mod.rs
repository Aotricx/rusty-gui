//! Widgets for working with models rather than only talking to them: comparing answers, reading
//! token probabilities, filling prompts in, looking after memory, and following generated
//! pictures, evaluations, handoffs, screen steps, sources, spend and permissions.
//!
//! Text in these widgets usually comes from a model or a tool. It is bounded, shown through
//! [`crate::untrusted`] and never becomes a link, a label of another control or an action.

pub mod computer_steps;
pub mod context_map;
pub mod cost_meter;
pub mod eval_board;
pub mod handoff_card;
pub mod handoff_graph;
pub mod image_generation;
mod marked;
pub mod memory_list;
pub mod prompt_template;
mod report;
pub mod response_compare;
pub mod retrieval_view;
pub mod token_view;
pub mod tool_catalog;
pub mod tool_waterfall;
pub mod usage_stream;
pub mod voice_turns;

pub use computer_steps::{ComputerStep, ComputerSteps, ComputerStepsEvent, StepAction};
pub use context_map::{ContextMap, ContextPart};
pub use cost_meter::{CostEvent, CostMeter, CostOutlook};
pub use eval_board::{EvalBoard, EvalCase, EvalEvent, EvalScore, ScoreChange};
pub use handoff_card::{HandoffCard, HandoffRequest};
pub use handoff_graph::{Handoff, HandoffAgent, HandoffGraph, HandoffState};
pub use image_generation::{ImageGeneration, ImageGenerationEvent, ImageGenerationState};
pub use memory_list::{MemoryEntry, MemoryEvent, MemoryList};
pub use prompt_template::{PromptTemplate, PromptVariable, VariableKind};
pub use response_compare::{
    AnswerState, AnswerVote, CompareEvent, ComparedAnswer, ResponseCompare,
};
pub use retrieval_view::{Passage, PassageUse, RetrievalEvent, RetrievalView};
pub use token_view::{ScoredToken, TokenEvent, TokenView};
pub use tool_catalog::{CatalogTool, ToolCatalog, ToolCatalogEvent, ToolEffect, ToolPermission};
pub use tool_waterfall::{ToolSpan, ToolWaterfall};
pub use usage_stream::{UsageStream, UsageTurn};
pub use voice_turns::{VoiceTurn, VoiceTurns};

use super::common::{Doc, Metrics, Stop};
use crate::{
    AccessRole, Canvas, Color, CornerRadii, FontWeight, IconName, LivePoliteness, Point, Rect,
    Semantics, Theme, UiContext, font, untrusted::display_text,
};
use std::collections::HashMap;

/// Longest text of one entry that is shown. Anything longer says that it was shortened.
pub(super) const MAX_TEXT: usize = 100_000;
/// Longest name or title.
pub(super) const MAX_NAME: usize = 400;

/// `text` as it may be shown: disguising characters spelled out, and at most `max` bytes with a
/// visible note when some of it is missing.
pub(super) fn bounded(text: &str, max: usize) -> String {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = display_text(&text[..end]).into_owned();
    if end < text.len() {
        out.push_str("… (shortened)");
    }
    out
}

/// [`bounded`] for one line: line breaks become spaces.
pub(super) fn one_line(text: &str) -> String {
    let text = bounded(text, MAX_NAME);
    if text.contains(['\n', '\t']) {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        text
    }
}

/// [`one_line`] for something a person has to recognize or press: without a word in it,
/// `fallback` takes its place.
pub(super) fn named(text: &str, fallback: &str) -> String {
    let text = one_line(text);
    if text.trim().is_empty() {
        fallback.to_owned()
    } else {
        text
    }
}

/// `text` as a field of one line can hold it: line breaks and tabs become spaces, and disguising
/// characters are spelled out.
pub(super) fn flat(text: &str) -> String {
    let text = text.replace("\r\n", " ").replace(['\n', '\r', '\t'], " ");
    display_text(&text).into_owned()
}

/// `items` with every id once. The later of two takes the place of the earlier one, so an id
/// that comes back in an event always means one thing.
pub(super) fn distinct<T>(items: Vec<T>, id: impl Fn(&T) -> &str) -> Vec<T> {
    let mut at: HashMap<String, usize> = HashMap::with_capacity(items.len());
    let mut out: Vec<T> = Vec::with_capacity(items.len());
    for item in items {
        match at.get(id(&item)) {
            Some(&i) => out[i] = item,
            None => {
                at.insert(id(&item).to_owned(), out.len());
                out.push(item);
            }
        }
    }
    out
}

/// A share between nothing and everything; a value that is not a number counts as nothing.
pub(super) fn unit(x: f32) -> f32 {
    if x.is_nan() { 0. } else { x.clamp(0., 1.) }
}

pub(super) fn percent(x: f32) -> String {
    format!("{:.0}%", unit(x) * 100.)
}

/// `240 ms`, `1.8 s` or `2 min 5 s`.
pub(super) fn duration(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.1} s", ms as f64 / 1000.)
    } else {
        format!("{} min {} s", ms / 60_000, ms / 1000 % 60)
    }
}

/// An amount of money behind its sign: `$12.50`, and `$0.0042` where cents say too little.
pub(super) fn money(sign: &str, v: f64) -> String {
    if v >= 1e6 {
        format!("{sign}{:.1}M", v / 1e6)
    } else if v >= 1e4 {
        format!("{sign}{v:.0}")
    } else if v >= 1. || v <= 0. {
        format!("{sign}{:.2}", v.max(0.))
    } else if v < 0.0001 {
        format!("under {sign}0.0001")
    } else {
        // Whole cents as usual, and up to two digits more where there are any.
        let digits = format!("{v:.4}");
        let short = digits.trim_end_matches('0');
        format!("{sign}{short:0<4}")
    }
}

/// `1 case` or `3 cases`.
pub(super) fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(super) fn width_of(text: &str, size: f32, weight: FontWeight) -> f32 {
    // A hair more than measured, so rounding never shortens a label that fits.
    font::measure_text(&display_text(text), size, weight)
        .width
        .ceil()
}

/// A track with a rounded fill. The fill keeps a visible stub for a value above nothing.
pub(super) fn bar(c: &mut Canvas<'_>, r: Rect, fraction: f32, ink: Color, t: &Theme) {
    let radii = CornerRadii::all(r.height * 0.5);
    c.fill_rounded_rect(r, radii, t.palette.border_subtle);
    let f = unit(fraction);
    if f > 0. {
        let w = (r.width * f).max(r.height).min(r.width);
        c.fill_rounded_rect(Rect::new(r.x, r.y, w, r.height), radii, ink);
    }
}

/// Short strokes from `a` to `b`. Drawn as lines, so the window stays on the GPU.
pub(super) fn dashes(c: &mut Canvas<'_>, a: Point, b: Point, width: f32, ink: Color, t: &Theme) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx.hypot(dy);
    let step = t.spacing.s1_5;
    let n = (len / step).round().clamp(1., 400.);
    for i in 0..n as usize {
        let at = |f: f32| {
            let f = ((i as f32 + f) / n).min(1.);
            Point::new(a.x + dx * f, a.y + dy * f)
        };
        c.draw_line(at(0.2), at(0.8), width, ink);
    }
}

/// A dashed frame made of [`dashes`].
pub(super) fn dashed_frame(c: &mut Canvas<'_>, r: Rect, width: f32, ink: Color, t: &Theme) {
    let r = r.inflate(-width * 0.5);
    let k = t.radii.sm.min(r.height * 0.5).min(r.width * 0.5);
    let p = Point::new;
    dashes(c, p(r.x + k, r.y), p(r.right() - k, r.y), width, ink, t);
    dashes(
        c,
        p(r.right(), r.y + k),
        p(r.right(), r.bottom() - k),
        width,
        ink,
        t,
    );
    dashes(
        c,
        p(r.right() - k, r.bottom()),
        p(r.x + k, r.bottom()),
        width,
        ink,
        t,
    );
    dashes(c, p(r.x, r.bottom() - k), p(r.x, r.y + k), width, ink, t);
}

/// A small rounded tag with centered text. Returns its width.
pub(super) fn tag(d: &mut Doc, x: f32, center: f32, text: &str, ink: Color, t: &Theme) -> f32 {
    let size = t.type_scale.label;
    let w = tag_width(text, t);
    let h = font::line_height(size) + t.spacing.s0_5;
    let r = Rect::new(x, center - h * 0.5, w, h);
    d.rect(r, t.radii.xs, Some(t.palette.surface_sunken), None);
    d.text_center(r, text, size, ink);
    w
}

pub(super) fn tag_width(text: &str, t: &Theme) -> f32 {
    width_of(text, t.type_scale.label, FontWeight::Medium) + t.spacing.s1_5 * 2.
}

/// A line of text that assistive technology announces when it changes.
pub(super) fn status_line(d: &mut Doc, key: u64, r: Rect, text: &str, ink: Color, m: &Metrics) {
    d.text(r, text, m.label, ink);
    announce(d, key, r, text);
}

/// Announces `says` when it changes, for a state the picture shows in another way.
pub(super) fn announce(d: &mut Doc, key: u64, r: Rect, says: &str) {
    d.stop(
        Stop::new(key, r, says)
            .passive(AccessRole::Status)
            .semantics(Semantics::new(AccessRole::Status).live(LivePoliteness::Polite)),
    );
}

/// A search field with its icon, and its name as the hint while it is empty. `state` says whether
/// it has the focus and whether the pointer is over it.
#[allow(clippy::too_many_arguments)]
pub(super) fn search_field(
    d: &mut Doc,
    key: u64,
    r: Rect,
    name: &str,
    empty: bool,
    state: (bool, bool),
    m: &Metrics,
    t: &Theme,
) {
    let (s, p) = (t.spacing, &t.palette);
    let (line, edge) = match state {
        (true, _) => (t.input_border_width(), p.focus),
        (false, hot) => (t.border_width(), p.field_border(hot)),
    };
    d.rect(r, t.radii.control(), Some(p.surface), Some((line, edge)));
    let icon = Rect::new(r.x + s.s3, r.center().y - m.icon * 0.5, m.icon, m.icon);
    d.icon(icon, IconName::Search, p.muted);
    let pad = s.s3 + m.icon + s.s2;
    if empty {
        let hint = Rect::new(r.x + pad, r.y, (r.width - pad * 2.).max(0.), r.height);
        d.text(hint, name, m.copy, p.muted);
    }
    d.stop(Stop::new(key, r, name).field(pad));
}

/// Width a labelled button needs.
pub(super) fn button_width(text: &str, m: &Metrics, ctx: &UiContext<'_>) -> f32 {
    (width_of(text, m.copy, FontWeight::Medium) + ctx.theme.spacing.s3 * 2.).max(m.row * 1.5)
}

/// Places buttons left to right and wraps them. Returns the rectangles and the height used.
pub(super) fn button_row(
    x: f32,
    y: f32,
    w: f32,
    labels: &[&str],
    m: &Metrics,
    ctx: &UiContext<'_>,
) -> (Vec<Rect>, f32) {
    let gap = if ctx.compact {
        ctx.theme.spacing.touch_gap
    } else {
        ctx.theme.spacing.s2
    };
    let (rects, size) = super::kit::flow(
        Point::new(x, y),
        w,
        m.row,
        gap,
        labels.iter().map(|l| button_width(l, m, ctx)),
    );
    (rects, size.height)
}

/// Smallest gap between two targets.
pub(super) use crate::widgets::option_gap as target_gap;
