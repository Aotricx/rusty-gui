//! A compact bar of reactions with names and counts.
use super::reaction::{self, Reaction};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    Key, LayoutNode, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    animation::{Animated, Easing, Pace},
    font,
    graphics::GeometryCache,
    widget::keyboard_action,
    widgets::agent::{
        chat_kit::{Targets, part_action, text_in, text_w},
        kit::flow,
    },
};

/// How long the small gesture of a mark takes.
const GESTURE_MS: f32 = 480.;

/// One reaction on the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReactionCount {
    /// The mark.
    pub reaction: Reaction,
    /// How many people chose it, the reader included.
    pub count: u32,
    /// Whether the reader is one of them.
    pub mine: bool,
}

/// What a press on the bar did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReactionChange {
    /// The mark.
    pub reaction: Reaction,
    /// `true` when the reader added it, `false` when they took it back.
    pub added: bool,
    /// Middle of the mark in window coordinates, for a [`ReactionBurst`](super::ReactionBurst).
    pub at: Point,
}

#[derive(Debug)]
struct Entry {
    item: ReactionCount,
    grow: Animated<f32>,
    /// Time in the gesture; settled at `GESTURE_MS`.
    gesture: f32,
    cache: GeometryCache,
}

/// Reactions to a message: a bar of small drawn marks, each with its name and its count.
///
/// The bar is one tab stop. Arrow keys move along it, Enter or Space puts a mark on the message
/// or takes it back, and a letter jumps to the next mark whose name starts with it. The name of
/// the mark under the pointer or the keyboard stands beside the bar, so no mark has to be
/// guessed. Marks the reader chose carry a border and a bold count as well as a fill.
///
/// Counts change at once; the app hears of it through [`Self::take_change`] and can set the true
/// numbers with [`Self::set_counts`].
///
/// ```
/// use rusty_gui::{Reaction, ReactionPicker};
/// let mut bar = ReactionPicker::new(Reaction::COMMON)
///     .with_count(Reaction::Love, 3, true)
///     .with_count(Reaction::Looking, 1, false);
/// if let Some(change) = bar.take_change() {
///     println!("{} {}", change.reaction.label(), change.added);
/// }
/// ```
#[derive(Debug)]
pub struct ReactionPicker {
    id: WidgetId,
    entries: Vec<Entry>,
    targets: Targets,
    bounds: Rect,
    name: Rect,
    names: bool,
    changes: std::collections::VecDeque<ReactionChange>,
    motion: bool,
}
impl ReactionPicker {
    /// A bar of `reactions` in this order, without counts. Repeated ones appear once.
    #[must_use]
    pub fn new(reactions: impl IntoIterator<Item = Reaction>) -> Self {
        let mut entries: Vec<Entry> = Vec::new();
        for reaction in reactions {
            if entries.iter().all(|e| e.item.reaction != reaction) {
                entries.push(Entry {
                    item: ReactionCount {
                        reaction,
                        count: 0,
                        mine: false,
                    },
                    grow: Animated::new(0., Pace::Fast, Easing::EaseOutCubic),
                    gesture: GESTURE_MS,
                    cache: GeometryCache::new(),
                });
            }
        }
        Self {
            id: WidgetId::next(),
            entries,
            targets: Targets::default(),
            bounds: Rect::ZERO,
            name: Rect::ZERO,
            names: true,
            changes: std::collections::VecDeque::new(),
            motion: true,
        }
    }
    /// Sets the count of one reaction. A mark the reader chose counts at least once.
    #[must_use]
    pub fn with_count(mut self, reaction: Reaction, count: u32, mine: bool) -> Self {
        self.set_counts([ReactionCount {
            reaction,
            count,
            mine,
        }]);
        self
    }
    /// Whether the name of the pointed mark stands beside the bar. On by default.
    #[must_use]
    pub fn with_names(mut self, names: bool) -> Self {
        self.names = names;
        self
    }
    /// Replaces the counts of the given reactions. Reactions not on the bar are ignored.
    pub fn set_counts(&mut self, counts: impl IntoIterator<Item = ReactionCount>) {
        for new in counts {
            if let Some(e) = self
                .entries
                .iter_mut()
                .find(|e| e.item.reaction == new.reaction)
            {
                e.item = ReactionCount {
                    count: new.count.max(u32::from(new.mine)),
                    ..new
                };
            }
        }
    }
    /// The bar as shown.
    #[must_use]
    pub fn counts(&self) -> Vec<ReactionCount> {
        self.entries.iter().map(|e| e.item).collect()
    }
    /// The oldest change not yet taken.
    pub fn take_change(&mut self) -> Option<ReactionChange> {
        self.changes.pop_front()
    }
    fn toggle(&mut self, i: usize) {
        let Some(e) = self.entries.get_mut(i) else {
            return;
        };
        e.item.mine = !e.item.mine;
        e.item.count = if e.item.mine {
            e.item.count.saturating_add(1)
        } else {
            e.item.count.saturating_sub(1)
        };
        e.gesture = if e.item.mine { 0. } else { GESTURE_MS };
        let at = self.targets.rects.get(i).map_or(Point::ZERO, |r| {
            Point::new(r.x + r.height * 0.5, r.center().y)
        });
        self.changes.push_back(ReactionChange {
            reaction: e.item.reaction,
            added: e.item.mine,
            at,
        });
        // A host that never asks keeps only the newest.
        while self.changes.len() > 32 {
            self.changes.pop_front();
        }
    }
    fn count_text(count: u32) -> String {
        match count {
            0 => String::new(),
            1..=999 => count.to_string(),
            1_000..=999_999 => format!("{}k", count / 1_000),
            _ => format!("{}M", count / 1_000_000),
        }
    }
    fn weight(mine: bool) -> FontWeight {
        if mine {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        }
    }
    fn gap(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s1
        }
    }
    fn pad(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s1
    }
    fn plan(&self, origin: Point, width: f32, ctx: &UiContext<'_>) -> (Vec<Rect>, Size) {
        let t = ctx.theme;
        let h = ctx.control_height();
        let pad = Self::pad(ctx);
        flow(
            Point::new(origin.x + pad, origin.y + pad),
            (width - 2. * pad).max(0.),
            h,
            Self::gap(ctx),
            self.entries.iter().map(|e| {
                let count = Self::count_text(e.item.count);
                if count.is_empty() {
                    h
                } else {
                    // Room for the bold digits, so choosing a mark moves nothing.
                    h + text_w(&count, t.type_scale.label, FontWeight::SemiBold).ceil()
                        + t.spacing.s1_5
                }
            }),
        )
    }
    fn longest_name(&self, ctx: &UiContext<'_>) -> f32 {
        if !self.names {
            return 0.;
        }
        self.entries
            .iter()
            .map(|e| {
                text_w(
                    e.item.reaction.label(),
                    ctx.theme.type_scale.label,
                    FontWeight::Medium,
                )
            })
            .fold(0., f32::max)
            .ceil()
    }
    /// The mark whose name shows.
    fn pointed(&self, ctx: &UiContext<'_>) -> Option<usize> {
        self.targets.hover.or_else(|| {
            ctx.is_focus_visible(self.id)
                .then(|| self.targets.current())
                .flatten()
        })
    }
    fn is_moving(&self) -> bool {
        self.motion
            && self
                .entries
                .iter()
                .any(|e| e.grow.active() || e.gesture < GESTURE_MS)
    }
    fn aim(&mut self, ctx: &UiContext<'_>) {
        let motion = &ctx.theme.motion;
        self.motion = !motion.reduced;
        let pointed = self.pointed(ctx);
        for (i, e) in self.entries.iter_mut().enumerate() {
            e.grow
                .set_target(if pointed == Some(i) { 1. } else { 0. }, motion);
            if motion.reduced {
                e.gesture = GESTURE_MS;
            }
        }
    }
    fn spoken(item: &ReactionCount) -> String {
        match (item.count, item.mine) {
            (0, _) => "No one yet".to_owned(),
            (1, true) => "You".to_owned(),
            (1, false) => "1 person".to_owned(),
            (n, true) => format!("You and {} more", n - 1),
            (n, false) => format!("{n} people"),
        }
    }
}
impl Widget for ReactionPicker {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.is_moving()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        if self.entries.is_empty() {
            return c.constrain(Size::ZERO);
        }
        let t = ctx.theme;
        let pad = Self::pad(ctx);
        let bar = self.plan(Point::ZERO, c.max_width, ctx).1;
        let bar = Size::new(bar.width + 2. * pad, bar.height + 2. * pad);
        let name = self.longest_name(ctx);
        if name <= 0. {
            return c.constrain(bar);
        }
        let beside = bar.width + t.spacing.s2 + name;
        c.constrain(if beside <= c.max_width {
            Size::new(beside, bar.height)
        } else {
            Size::new(
                bar.width.max(name),
                bar.height + t.spacing.s1 + font::line_height(t.type_scale.label),
            )
        })
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let p = &t.palette;
        let pad = Self::pad(ctx);
        let (rects, size) = self.plan(Point::new(r.x, r.y), r.width, ctx);
        let n = rects.len();
        self.targets.set(rects, vec![true; n]);
        self.bounds = if n == 0 {
            Rect::new(r.x, r.y, 0., 0.)
        } else {
            Rect::new(r.x, r.y, size.width + 2. * pad, size.height + 2. * pad)
        };
        let name = self.longest_name(ctx);
        let line = font::line_height(t.type_scale.label);
        self.name = if name <= 0. {
            Rect::ZERO
        } else if self.bounds.width + t.spacing.s2 + name <= r.width {
            Rect::new(
                self.bounds.right() + t.spacing.s2,
                self.bounds.center().y - line * 0.5,
                name,
                line,
            )
        } else {
            Rect::new(
                r.x + pad,
                self.bounds.bottom() + t.spacing.s1,
                (r.width - pad).max(0.),
                line,
            )
        };
        self.aim(ctx);
        let children = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let label = e.item.reaction.label();
                LayoutNode::new(
                    self.targets.ids[i],
                    label,
                    WidgetRole::Control,
                    self.targets.rects[i],
                )
                .with_semantics(
                    Semantics::new(AccessRole::Button)
                        .named(label)
                        .with_text_value(Self::spoken(&e.item))
                        .pressed(e.item.mine),
                )
                .with_contrast(e.item.reaction.inks(t).mark, p.surface, true)
            })
            .collect();
        LayoutNode::new(self.id, "Reactions", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Toolbar).named("Reactions"))
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.entries.is_empty() {
            return;
        }
        let t = ctx.theme;
        let p = &t.palette;
        let row = ctx.control_height() + 2. * Self::pad(ctx);
        let outer = CornerRadii::all(t.radii.pill.min(row * 0.5));
        c.fill_rounded_rect(self.bounds, outer, p.surface);
        c.stroke_rounded_rect(self.bounds, outer, t.border_width(), p.border);
        let radii = outer.inner(Self::pad(ctx));
        for (i, e) in self.entries.iter().enumerate() {
            let Some(&r) = self.targets.rects.get(i) else {
                continue;
            };
            let hover = self.targets.hover == Some(i);
            let down = self.targets.pressed == Some(i);
            let fill = if down {
                Some(p.press)
            } else if e.item.mine {
                Some(p.selected)
            } else if hover {
                Some(p.hover)
            } else {
                None
            };
            if let Some(fill) = fill {
                c.fill_rounded_rect(r, radii, fill);
            }
            if e.item.mine {
                c.stroke_rounded_rect(r, radii, t.input_border_width(), p.accent_ink);
            }
            // The target keeps its size; only the drawing grows into it.
            let side = r.height * (0.66 + 0.12 * e.grow.value()) * if down { 0.92 } else { 1. };
            let mark = Rect::new(
                r.x + (r.height - side) * 0.5,
                r.center().y - side * 0.5,
                side,
                side,
            );
            reaction::paint(
                c,
                &e.cache,
                mark,
                e.item.reaction,
                e.gesture / GESTURE_MS,
                1.,
                ctx,
            );
            let count = Self::count_text(e.item.count);
            if !count.is_empty() {
                let text = Rect::new(
                    r.x + r.height - t.spacing.s0_5,
                    r.y,
                    (r.width - r.height).max(0.),
                    r.height,
                );
                text_in(
                    c,
                    text,
                    &count,
                    t.type_scale.label,
                    Self::weight(e.item.mine),
                    p.text,
                    false,
                );
            }
            self.targets.ring(c, i, radii, self.id, ctx);
        }
        if let Some(e) = self.pointed(ctx).and_then(|i| self.entries.get(i)) {
            text_in(
                c,
                self.name,
                e.item.reaction.label(),
                t.type_scale.label,
                FontWeight::Medium,
                p.muted,
                false,
            );
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut r = EventResponse::IGNORED;
        match *e {
            Event::Tick { dt_ms } => {
                let dt = if dt_ms.is_finite() { dt_ms.max(0.) } else { 0. };
                r.needs_repaint = self.is_moving();
                for e in &mut self.entries {
                    e.grow.advance(dt, &ctx.theme.motion);
                    e.gesture = (e.gesture + dt).min(GESTURE_MS);
                }
            }
            // One tab stop for the whole bar.
            Event::KeyDown { key: Key::Tab, .. } => return r,
            Event::KeyDown {
                key: Key::Character(ch),
                modifiers,
                ..
            } if ch != ' '
                && ctx.is_focused(self.id)
                && !modifiers.ctrl
                && !modifiers.meta
                && !modifiers.alt =>
            {
                let n = self.entries.len();
                let from = self.targets.current().unwrap_or(0);
                let next = (1..=n).map(|k| (from + k) % n.max(1)).find(|&i| {
                    self.entries[i]
                        .item
                        .reaction
                        .label()
                        .chars()
                        .next()
                        .is_some_and(|c| c.eq_ignore_ascii_case(&ch))
                });
                if next.is_some() {
                    self.targets.active = next;
                    r = EventResponse::HANDLED_REPAINT;
                }
            }
            _ => {
                let (response, picked) = self.targets.handle(e, self.id, ctx, true);
                r = response;
                if let Some(i) = picked {
                    self.toggle(i);
                }
            }
        }
        self.aim(ctx);
        r.request_tick |= self.is_moving();
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = self.targets.index_of(target) {
            self.targets.active = Some(i);
            let at = self.targets.rects[i].center();
            return part_action(self, at, action, ctx);
        }
        keyboard_action(self, target, action, ctx)
    }
}
