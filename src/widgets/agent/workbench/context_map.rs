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
}
impl ContextPart {
    /// A group that may be trimmed.
    #[must_use]
    pub fn new(name: impl AsRef<str>, tokens: u64) -> Self {
        Self {
            name: named(name.as_ref(), "Untitled"),
            tokens,
            pinned: false,
        }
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
            parts,
            reserve: 0,
            used,
            loss: vec![],
            short: 0,
            open: None,
        }
        .with_reserve(0)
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
        let mut summary = format!(
            "{} of {} tokens{}{} reserved",
            self.used,
            self.limit,
            if ctx.compact { "\n" } else { " · " },
            self.reserve
        );
        if self.short > 0 {
            summary.push_str(&format!(" · {} cannot fit", self.short));
        }
        let mut r = Report::new(o, w, ctx, "Context window", &summary);
        let track = r.space(s.s5);
        r.doc
            .rect(track, t.radii.xs, Some(t.palette.surface_sunken), None);
        let scale = track.width / self.used.max(self.limit.into()).max(1) as f32;
        let mut x = track.x;
        for (i, p) in self.parts.iter().enumerate() {
            let color = data_color(t, i);
            let lost = self.evicted(i);
            let keep = p.tokens - lost;
            let width = p.tokens as f32 * scale;
            let kept = keep as f32 * scale;
            if kept > s.s0_5 {
                r.doc.rect(
                    Rect::new(x + width - kept, track.y, kept - s.s0_5, track.height),
                    t.radii.xs,
                    Some(color),
                    None,
                );
            }
            if lost > 0 {
                let cut = Rect::new(x, track.y, (width - kept - s.s0_5).max(0.), track.height);
                if cut.width > s.s0_5 {
                    r.doc
                        .rect(cut, t.radii.xs, None, Some((t.border_width(), color)));
                }
            }
            x += width;
            let status = if p.pinned {
                "Pinned".into()
            } else if lost == 1 {
                "1 falls out".into()
            } else if lost > 0 {
                format!("{lost} fall out")
            } else {
                "Retained".into()
            };
            let row = r.row(
                i,
                self.open == Some(i),
                &p.name,
                &format!("{} tokens · {status}", p.tokens),
                &format!(
                    "{keep} tokens remain after reserving {} for the next turn.",
                    self.reserve
                ),
            );
            r.doc.rect(
                Rect::new(row.x, row.y + s.s2, s.s1, row.height - s.s4),
                s.s0_5,
                Some(color),
                None,
            );
        }
        r.finish()
    }
}
model_widget!(ContextMap);
