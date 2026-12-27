//! A preview of oldest-first context trimming.
use super::super::common::{Doc, Model, Shell, model_widget};
use super::{named, report::Report};
use crate::{
    AccessRole, EventResponse, Point, Rect, Semantics, UiContext, theme_presets::data_color,
};

/// A group of tokens in the current window.
#[derive(Debug, Clone)]
pub struct ContextPart {
    name: String,
    tokens: u64,
    pinned: bool,
    preview: String,
}
impl ContextPart {
    /// A group that may be trimmed.
    #[must_use]
    pub fn new(name: impl AsRef<str>, tokens: u64) -> Self {
        Self {
            name: named(name.as_ref(), "Untitled"),
            tokens,
            pinned: false,
            preview: String::new(),
        }
    }
    /// First lines of this section. Only sections with a preview can expand.
    #[must_use]
    pub fn with_preview(mut self, text: impl AsRef<str>) -> Self {
        self.preview = super::bounded(text.as_ref().trim(), super::MAX_TEXT);
        self
    }
    /// Keep these tokens even when earlier groups are removed.
    #[must_use]
    pub fn pinned(mut self) -> Self {
        self.pinned = true;
        self
    }
}

/// A detailed companion to [crate::ContextUsage]. Preview token-level trimming,
/// oldest first, skipping pinned groups. No content is actually modified.
#[derive(Debug)]
pub struct ContextMap {
    shell: Shell,
    limit: u64,
    group: char,
    parts: Vec<ContextPart>,
    reserve: u64,
    used: u128,
    loss: Vec<u64>,
    short: u64,
    open: Option<usize>,
}
impl ContextMap {
    /// Supply groups in eviction order, oldest first.
    #[must_use]
    pub fn new(limit: u64, parts: Vec<ContextPart>) -> Self {
        let used = parts.iter().map(|p| u128::from(p.tokens)).sum();
        Self {
            shell: Shell::new(),
            limit,
            group: group_separator(),
            parts,
            reserve: 0,
            used,
            loss: vec![],
            short: 0,
            open: None,
        }
        .with_reserve(0)
    }
    /// Override the digit grouping separator for the application's locale.
    #[must_use]
    pub fn with_separator(mut self, separator: char) -> Self {
        self.group = separator;
        self
    }
    fn number(&self, n: u128) -> String {
        let mut text = n.to_string();
        let mut i = text.len();
        while i > 3 {
            i -= 3;
            text.insert(i, self.group);
        }
        text
    }
    fn summary(&self) -> String {
        let mut losses = self.loss.iter().enumerate().filter(|(_, n)| **n > 0);
        let mut line = if let Some((i, &first)) = losses.next() {
            let more: u128 = losses.map(|(_, n)| u128::from(*n)).sum();
            let amount = self.number(first.into());
            let name = &self.parts[i].name;
            let extra = if more > 0 {
                format!(" and {} tokens from later groups", self.number(more))
            } else {
                String::new()
            };
            let unit = if first == 1 { "token" } else { "tokens" };
            format!("The oldest {amount} {unit} of {name}{extra} will be left out.")
        } else if self.short == 0 {
            "Everything fits.".into()
        } else {
            "Pinned content cannot be trimmed.".into()
        };
        if self.short > 0 {
            line.push_str(&format!(
                " Still short by {} tokens.",
                self.number(self.short.into())
            ));
        }
        line
    }
    /// Leave room for the next turn.
    #[must_use]
    pub fn with_reserve(mut self, tokens: u64) -> Self {
        self.set_reserve(tokens);
        self
    }
    /// Update the preview as the proposed input changes.
    pub fn set_reserve(&mut self, tokens: u64) {
        self.reserve = tokens;
        let mut need = (self.used + u128::from(tokens)).saturating_sub(self.limit.into());
        self.loss.clear();
        for part in &self.parts {
            let lost = if part.pinned {
                0
            } else {
                need.min(part.tokens.into()) as u64
            };
            need -= u128::from(lost);
            self.loss.push(lost);
        }
        self.short = need.min(u128::from(u64::MAX)) as u64;
    }
    /// Tokens lost from a group, zero for an absent group.
    #[must_use]
    pub fn evicted(&self, index: usize) -> u64 {
        self.loss.get(index).copied().unwrap_or_default()
    }
    /// Excess even after trimming, saturated at the largest token count.
    #[must_use]
    pub fn shortfall(&self) -> u64 {
        self.short
    }
    /// Expanded group.
    #[must_use]
    pub fn open(&self) -> Option<usize> {
        self.open
    }
}
// The platform supplies a language tag. Apps with a regional override can set it directly.
fn group_separator() -> char {
    let tag = crate::platform::locale::language().unwrap_or_default();
    match tag.split(['_', '-', '.']).next().unwrap_or_default() {
        "de" | "it" | "es" | "pt" | "nl" | "da" | "el" | "tr" => '.',
        "fr" => '\u{202f}',
        "pl" | "ru" | "sv" | "fi" | "nb" | "cs" => '\u{a0}',
        _ => ',',
    }
}
impl Model for ContextMap {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "ContextMap"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named("Context window")
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        let i = (key / 2) as usize;
        self.open = (self.open != Some(i)).then_some(i);
        EventResponse::HANDLED_REPAINT
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let mut r = Report::new(o, w, ctx, "Context window", &self.summary());
        let totals = format!(
            "{} of {} tokens now",
            self.number(self.used),
            self.number(self.limit.into())
        );
        let h = r
            .doc
            .para(r.x, r.y, r.w, &totals, r.m.label, t.palette.muted);
        r.doc.stop(
            super::Stop::new(u64::MAX, Rect::new(r.x, r.y, r.w, h), &totals)
                .passive(AccessRole::StaticText),
        );
        r.y += h + s.s1;
        let track = r.space(s.s5);
        r.doc
            .rect(track, t.radii.xs, Some(t.palette.surface_sunken), None);
        let scale = track.width / self.limit.max(1) as f32;
        let mut x = track.x;
        for (i, part) in self.parts.iter().enumerate() {
            let lost = self.evicted(i);
            let keep = part.tokens - lost;
            let color = data_color(t, i);
            let width = (keep as f32 * scale).min((track.right() - x).max(0.));
            if width > s.s0_5 {
                r.doc.rect(
                    Rect::new(x, track.y, width - s.s0_5, track.height),
                    t.radii.xs,
                    Some(color),
                    None,
                );
            }
            x += width;
        }
        if self.reserve > 0 {
            let width = (self.reserve as f32 * scale).min((track.right() - x).max(0.));
            let slot = Rect::new(track.right() - width, track.y, width, track.height);
            if width > 0. {
                r.doc.rect(slot, t.radii.xs, Some(t.palette.border), None);
            }
            let label = format!("{} reserved", self.number(self.reserve.into()));
            let lw = super::width_of(&label, r.m.label, crate::FontWeight::Medium).min(r.w);
            let h = crate::widgets::agent::common::para_height(&label, r.m.label, lw);
            let area = Rect::new(track.right() - lw, r.y, lw, h);
            r.doc
                .para(area.x, area.y, lw, &label, r.m.label, t.palette.muted);
            r.doc
                .stop(super::Stop::new(u64::MAX - 1, area, label).passive(AccessRole::StaticText));
            r.y += h + s.s1;
        }
        for (i, part) in self.parts.iter().enumerate() {
            let lost = self.evicted(i);
            let status = if part.pinned {
                "Pinned".into()
            } else if lost == 1 {
                "1 falls out".into()
            } else if lost > 0 {
                format!("{} fall out", self.number(lost.into()))
            } else {
                "Retained".into()
            };
            let meta = format!("{} tokens · {status}", self.number(part.tokens.into()));
            let row = r.row(i, self.open == Some(i), &part.name, &meta, &part.preview);
            r.doc.rect(
                Rect::new(row.x, row.y + s.s2, s.s1, row.height - s.s4),
                s.s0_5,
                Some(data_color(t, i)),
                None,
            );
        }
        r.finish()
    }
}
model_widget!(ContextMap);
