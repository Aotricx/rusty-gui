//! Voice transcript with two speaker tracks and explicit interruption markers.
use super::super::common::{self, Chrome, Doc, Model, Shell, Stop, para_height};
use super::{MAX_TEXT, bounded, count, report::Report};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, Event, EventResponse, IconName, LayerStack,
    LayoutNode, Point, Rect, Semantics, Size, Tooltip, UiContext, Widget, WidgetId,
    theme_presets::data_color,
};

use std::{cell::RefCell, rc::Rc};

/// One utterance, timed from the start of the conversation.
#[derive(Clone, Debug)]
pub struct VoiceTurn {
    person: bool,
    start: u64,
    length: u64,
    text: String,
    interrupts: bool,
}
impl VoiceTurn {
    /// An agent utterance starting at an offset and lasting a duration, both in milliseconds.
    #[must_use]
    pub fn agent(start: u64, length: u64, text: impl AsRef<str>) -> Self {
        Self {
            person: false,
            start,
            length,
            text: bounded(text.as_ref(), MAX_TEXT),
            interrupts: false,
        }
    }
    /// The person's utterance, with offset and duration in milliseconds.
    #[must_use]
    pub fn person(start: u64, length: u64, text: impl AsRef<str>) -> Self {
        Self {
            person: true,
            ..Self::agent(start, length, text)
        }
    }
    fn time(&self) -> String {
        format!("{}:{:02}", self.start / 60000, self.start / 1000 % 60)
    }
    fn exact(&self) -> String {
        format!("{}.{:03}", self.time(), self.start % 1000)
    }
    /// This turn cut the other speaker off. Overlap alone does not imply an interruption.
    #[must_use]
    pub fn interrupting(mut self) -> Self {
        self.interrupts = true;
        self
    }
}

/// Inspect who spoke over whom and request replay by selecting a turn.
/// No microphone or audio player is opened.
pub struct VoiceTurns {
    shell: Shell,
    turns: Vec<VoiceTurn>,
    selected: Option<usize>,
    seek: Option<u64>,
    tip: Option<(u64, Tooltip)>,
    layers: Option<Rc<RefCell<LayerStack>>>,
}
impl VoiceTurns {
    /// Turns appear in the order supplied.
    #[must_use]
    pub fn new(turns: Vec<VoiceTurn>) -> Self {
        Self {
            shell: Shell::new(),
            turns,
            selected: None,
            seek: None,
            tip: None,
            layers: None,
        }
    }
    /// Register the exact-time tooltip with the window's overlay stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layers = Some(layers);
        self
    }
    /// Add an utterance at the end.
    pub fn push(&mut self, turn: VoiceTurn) {
        self.turns.push(turn);
    }
    /// Take the most recent replay request, in milliseconds from the start.
    pub fn take_seek(&mut self) -> Option<u64> {
        self.seek.take()
    }
}
impl Model for VoiceTurns {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "VoiceTurns"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named("Voice conversation")
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        let i = key.saturating_sub(1) as usize;
        if let Some(turn) = self.turns.get(i) {
            self.seek = Some(turn.start);
            self.selected = Some(i);
        }
        EventResponse::HANDLED_REPAINT
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let n = self.turns.iter().filter(|a| a.interrupts).count();
        let summary = format!(
            "{} · {}",
            count(self.turns.len(), "turn", "turns"),
            count(n, "interruption", "interruptions")
        );
        let mut r = Report::new(o, w, ctx, "Voice conversation", &summary);
        let end = self
            .turns
            .iter()
            .map(|a| a.start.saturating_add(a.length))
            .max()
            .unwrap_or_default();
        let names = ["Agent", "You"];
        let lh = crate::font::line_height(r.m.label);
        let name_width = super::width_of(names[0], r.m.label, crate::FontWeight::Medium) + s.s3;
        let width = (r.w - name_width).max(1.);
        let base = r.y;
        let pitch = lh + s.s1;
        for (i, name) in names.iter().enumerate() {
            let y = base + i as f32 * pitch;
            r.doc
                .text(Rect::new(r.x, y, name_width, lh), name, r.m.label, p.muted);
            r.doc.rect(
                Rect::new(r.x + name_width, y + s.s0_5, width, (lh - s.s1).max(1.)),
                t.radii.xs,
                Some(p.surface_sunken),
                None,
            );
        }
        r.y += pitch * 2. + s.s2;
        let scale = width / end.max(1) as f32;
        for (i, turn) in self.turns.iter().enumerate() {
            let lane = usize::from(turn.person);
            let ink = data_color(t, lane);
            let bw = (turn.length as f32 * scale).max(s.s0_5).min(width);
            let at = r.x + name_width + (turn.start as f32 * scale).min(width - bw);
            let bar = Rect::new(
                at,
                base + lane as f32 * pitch + s.s0_5,
                bw,
                (lh - s.s1).max(1.),
            );
            r.doc.rect(bar, t.radii.xs, Some(ink), None);
            if turn.interrupts {
                r.doc.line(
                    Point::new(at, base),
                    Point::new(at, base + pitch * 2. - s.s1),
                    p.text,
                );
            }
            let label = if turn.interrupts {
                " · Interrupted"
            } else {
                ""
            };
            let speaker = names[lane];
            let mut meta = format!("{speaker}{label} · {}", turn.time());
            let text = if turn.text.is_empty() {
                "No transcript"
            } else {
                &turn.text
            };
            if self
                .turns
                .get(i + 1)
                .is_some_and(|next| next.interrupts && next.person != turn.person)
            {
                meta.push_str(" · Cut off");
            }
            let pad = r.m.icon + s.s3;
            let cw = (r.w - pad - s.s2).max(1.);
            let mh = para_height(&meta, r.m.label, cw);
            let h = mh + s.s1 + para_height(text, r.m.copy, cw) + s.s2 * 2.;
            let row = r.space(h.max(r.m.row));
            let selected = self.selected == Some(i);
            if selected {
                r.doc.rect(row, t.radii.sm, Some(p.selected), None);
            }
            r.doc.stop(
                Stop::new(i as u64 + 1, row, format!("{meta}. {text}"))
                    .chrome(Chrome::Row)
                    .arrow()
                    .described(format!("Replay from {}", turn.exact()))
                    .semantics(Semantics::new(AccessRole::Button).selected(selected)),
            );
            let icon = Rect::new(
                row.x + s.s1,
                row.y + s.s2 + (lh - r.m.icon) * 0.5,
                r.m.icon,
                r.m.icon,
            );
            r.doc.icon(
                icon,
                IconName::Play,
                if selected { p.accent_ink } else { p.muted },
            );
            r.doc
                .para(row.x + pad, row.y + s.s2, cw, &meta, r.m.label, p.muted);
            r.doc.para(
                row.x + pad,
                row.y + s.s2 + mh + s.s1,
                cw,
                text,
                r.m.copy,
                p.text,
            );
        }
        r.finish()
    }
}
impl std::fmt::Debug for VoiceTurns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceTurns")
            .field("turns", &self.turns.len())
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl VoiceTurns {
    // One tooltip for the active row, independent of the length of the transcript.
    fn anchor(&mut self, key: u64, ctx: &UiContext<'_>) -> Option<LayoutNode> {
        let row = self.shell.nav.stop(key)?.rect;
        let turn = self.turns.get(key.checked_sub(1)? as usize)?;
        if self.tip.as_ref().map(|t| t.0) != Some(key) {
            let mut tip = Tooltip::new(turn.exact()).with_target(self.id());
            if let Some(layers) = &self.layers {
                tip = tip.with_layers(layers.clone());
            }
            self.tip = Some((key, tip));
        }
        let (_, tip) = self.tip.as_mut()?;
        tip.set_viewport(self.shell.bounds);
        Some(tip.layout(row, ctx))
    }
}

impl Widget for VoiceTurns {
    fn id(&self) -> WidgetId {
        self.shell.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        common::model_measure(self, c, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut node = common::model_layout(self, bounds, ctx);
        let key = if ctx.is_focus_visible(self.id()) && !ctx.compact {
            self.shell.nav.focus_key(ctx, self.id())
        } else {
            self.tip.as_ref().map(|t| t.0)
        };
        if let Some(hint) = key.and_then(|k| self.anchor(k, ctx)) {
            if self.tip.as_ref().is_some_and(|(_, t)| t.is_visible()) {
                node.children.push(hint);
            }
        } else {
            self.tip = None;
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        common::model_paint(self, c, ctx);
        if let Some((_, tip)) = &self.tip {
            tip.paint(c, ctx);
        }
    }
    fn wants_tick(&self) -> bool {
        self.tip.as_ref().is_some_and(|(_, tip)| tip.wants_tick())
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = common::model_event(self, e, ctx);
        let key = match e {
            Event::LongPress { pos } => self
                .shell
                .nav
                .stops()
                .iter()
                .find(|s| !s.passive && s.rect.contains_half_open(*pos))
                .map(|s| s.key),
            Event::PointerMove(_) if !ctx.compact => self.shell.nav.hover,
            Event::FocusLost | Event::Scroll { .. } | Event::KeyDown { .. } => {
                if self.tip.take().is_some() {
                    return EventResponse {
                        needs_repaint: true,
                        ..response
                    };
                }
                None
            }
            _ => None,
        };
        if let Some(key) = key {
            self.anchor(key, ctx);
        }
        if let Some((_, tip)) = &mut self.tip {
            let hint = tip.handle_event(e, ctx);
            if hint.handled && matches!(e, Event::LongPress { .. }) {
                self.shell.nav.pressed = None;
            }
            return response.merge(hint);
        }
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        common::model_action(self, target, action, ctx)
    }
}
