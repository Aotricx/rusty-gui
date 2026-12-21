//! Shared declarative drawing, focus and accessibility plumbing for the agent-run widgets.
//!
//! Each widget describes itself as a [`Doc`]: a flat list of paint commands and focus stops built
//! purely from theme tokens. The same document drives measuring, layout nodes, painting and input
//! so geometry, hit targets and the accessibility tree can never drift apart.
use crate::widgets::{
    ActivityState, ButtonVariant, activity::draw_status, data_viz::advance, icon::symbol, label,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, IconName, Key, LayoutNode, Modifiers, MouseButton, OverlapPolicy,
    Point, Rect, Semantics, Size, Theme, UiContext, WidgetId, WidgetRole, font,
    text::{TextLayout, WrapMode, with_shared_line_cache},
    untrusted::display_text,
};
use std::{collections::HashMap, sync::Arc};

/// Token-derived sizes shared by every agent widget.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Metrics {
    /// Interactive row height (`32` desktop, `44` compact).
    pub row: f32,
    /// Card padding.
    pub pad: f32,
    /// Gap between stacked interactive rows.
    pub gap: f32,
    /// Body text size.
    pub copy: f32,
    /// Label text size.
    pub label: f32,
    /// Icon edge length.
    pub icon: f32,
}

pub(crate) fn metrics(ctx: &UiContext<'_>) -> Metrics {
    let t = ctx.theme;
    Metrics {
        row: ctx.control_height(),
        pad: if ctx.compact {
            t.spacing.s4
        } else {
            t.spacing.s3
        },
        gap: if ctx.compact {
            t.spacing.touch_gap
        } else {
            t.spacing.s1
        },
        copy: if ctx.compact {
            t.type_scale.copy_lg
        } else {
            t.type_scale.copy
        },
        label: t.type_scale.label,
        icon: t.spacing.s4,
    }
}

pub(crate) fn text_width(text: &str, size: f32) -> f32 {
    font::measure_text(text, size, FontWeight::Medium).width
}

/// Wrapped paragraph height for `width`, never below a single line.
pub(crate) fn para_height(text: &str, size: f32, width: f32) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    wrapped(&display_text(text), size, width)
        .size
        .height
        .max(font::line_height(size))
}

/// Word-wrapped layout from the shared cache, so unchanged text is shaped once.
fn wrapped(text: &str, size: f32, width: f32) -> Arc<TextLayout> {
    with_shared_line_cache(|cache| {
        cache.layout(
            text,
            size,
            FontWeight::Regular,
            WrapMode::Word,
            Some(width.max(1.)),
            1.,
        )
    })
}

/// Interactive element chrome.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Chrome {
    /// Full-width disclosure or list row with hover fill.
    Row,
    /// Labelled button.
    Button(ButtonVariant),
    /// Square ghost icon button.
    Icon(IconName),
    /// Invisible hit target.
    Bare,
}

/// One keyboard/pointer focus stop.
#[derive(Clone, Debug)]
pub(crate) struct Stop {
    pub key: u64,
    pub rect: Rect,
    pub name: String,
    pub text: String,
    pub role: AccessRole,
    pub expanded: Option<bool>,
    pub disabled: bool,
    pub chrome: Chrome,
    pub arrow: bool,
    pub shortcut: Option<String>,
    pub description: Option<String>,
    pub passive: bool,
}

impl Stop {
    pub fn new(key: u64, rect: Rect, name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            key,
            rect,
            text: name.clone(),
            name,
            role: AccessRole::Button,
            expanded: None,
            disabled: false,
            chrome: Chrome::Bare,
            arrow: false,
            shortcut: None,
            description: None,
            passive: false,
        }
    }
    pub fn chrome(mut self, chrome: Chrome) -> Self {
        self.chrome = chrome;
        self
    }
    pub fn expanded(mut self, open: bool) -> Self {
        self.expanded = Some(open);
        self
    }
    pub fn role(mut self, role: AccessRole) -> Self {
        self.role = role;
        self
    }
    pub fn arrow(mut self) -> Self {
        self.arrow = true;
        self
    }
    pub fn shortcut(mut self, s: impl Into<String>) -> Self {
        self.shortcut = Some(s.into());
        self
    }
    /// Exposed to assistive technology but neither focusable nor clickable.
    pub fn passive(mut self, role: AccessRole) -> Self {
        self.passive = true;
        self.role = role;
        self
    }
    pub fn passive_hit(&self) -> bool {
        self.passive || self.disabled
    }
    pub fn described(mut self, s: impl Into<String>) -> Self {
        self.description = Some(s.into());
        self
    }
}

/// One paint or focus command.
#[derive(Clone, Debug)]
pub(crate) enum Cmd {
    Rect {
        r: Rect,
        radius: f32,
        fill: Option<Color>,
        stroke: Option<(f32, Color)>,
    },
    Text {
        r: Rect,
        text: String,
        size: f32,
        ink: Color,
        center: bool,
    },
    Para {
        r: Rect,
        text: String,
        size: f32,
        ink: Color,
    },
    Shimmer {
        r: Rect,
        text: String,
        size: f32,
        phase: f32,
    },
    Icon {
        r: Rect,
        icon: IconName,
        ink: Color,
    },
    Status {
        center: Point,
        state: ActivityState,
    },
    Line {
        a: Point,
        b: Point,
        ink: Color,
    },
    /// Clips everything until the matching [`Cmd::Unclip`].
    Clip(Rect),
    Unclip,
    Stop(Stop),
}

/// A built description of one widget at one width.
#[derive(Debug, Default)]
pub(crate) struct Doc {
    pub cmds: Vec<Cmd>,
    pub height: f32,
    /// A scrolling region and the furthest it can scroll, when a bounded build overflows.
    pub overflow: Option<(Rect, f32)>,
}

impl Doc {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn rect(
        &mut self,
        r: Rect,
        radius: f32,
        fill: Option<Color>,
        stroke: Option<(f32, Color)>,
    ) {
        self.cmds.push(Cmd::Rect {
            r,
            radius,
            fill,
            stroke,
        });
    }
    pub fn text(&mut self, r: Rect, text: &str, size: f32, ink: Color) {
        if !text.is_empty() {
            self.cmds.push(Cmd::Text {
                r,
                text: text.to_owned(),
                size,
                ink,
                center: false,
            });
        }
    }
    pub fn text_center(&mut self, r: Rect, text: &str, size: f32, ink: Color) {
        self.cmds.push(Cmd::Text {
            r,
            text: text.to_owned(),
            size,
            ink,
            center: true,
        });
    }
    /// Wrapped paragraph at `(x, y)`; returns the height it occupies.
    pub fn para(&mut self, x: f32, y: f32, w: f32, text: &str, size: f32, ink: Color) -> f32 {
        let h = para_height(text, size, w);
        if h > 0. {
            self.cmds.push(Cmd::Para {
                r: Rect::new(x, y, w, h),
                text: text.to_owned(),
                size,
                ink,
            });
        }
        h
    }
    pub fn shimmer(&mut self, r: Rect, text: &str, size: f32, phase: f32) {
        self.cmds.push(Cmd::Shimmer {
            r,
            text: text.to_owned(),
            size,
            phase,
        });
    }
    pub fn icon(&mut self, r: Rect, icon: IconName, ink: Color) {
        self.cmds.push(Cmd::Icon { r, icon, ink });
    }
    pub fn status(&mut self, center: Point, state: ActivityState) {
        self.cmds.push(Cmd::Status { center, state });
    }
    pub fn line(&mut self, a: Point, b: Point, ink: Color) {
        self.cmds.push(Cmd::Line { a, b, ink });
    }
    pub fn stop(&mut self, stop: Stop) {
        self.cmds.push(Cmd::Stop(stop));
    }
    pub fn stops(&self) -> impl Iterator<Item = &Stop> {
        self.cmds.iter().filter_map(|c| match c {
            Cmd::Stop(s) => Some(s),
            _ => None,
        })
    }

    /// Card surface painted beneath everything already added.
    pub fn card_behind(&mut self, r: Rect, t: &Theme) {
        self.cmds.insert(
            0,
            Cmd::Rect {
                r,
                radius: t.radii.lg,
                fill: Some(t.palette.surface),
                stroke: Some((t.border_width(), t.palette.border)),
            },
        );
    }

    /// Disclosure header: full-width row stop, chevron and the title area to its right.
    pub fn disclosure(
        &mut self,
        row: Rect,
        key: u64,
        name: &str,
        open: bool,
        ctx: &UiContext<'_>,
    ) -> Rect {
        let m = metrics(ctx);
        let t = ctx.theme;
        self.stop(
            Stop::new(key, row, name)
                .chrome(Chrome::Row)
                .expanded(open)
                .arrow(),
        );
        let c = Rect::new(
            row.x + t.spacing.s2,
            row.center().y - m.icon * 0.5,
            m.icon,
            m.icon,
        );
        self.icon(
            c,
            if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            },
            t.palette.muted,
        );
        let x = c.right() + t.spacing.s2;
        Rect::new(
            x,
            row.y,
            (row.right() - x - t.spacing.s2).max(0.),
            row.height,
        )
    }

    /// Paints every command into `canvas`, clipped to `clip` plus focus-ring bleed.
    pub fn paint(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        nav: &Nav,
        own: WidgetId,
        clip: Rect,
    ) {
        let t = ctx.theme;
        let p = &t.palette;
        let bleed = t.focus_width + t.focus_offset;
        c.push_clip(clip.inflate(bleed));
        let focus = nav.focus_key(ctx, own);
        for cmd in &self.cmds {
            match cmd {
                Cmd::Rect {
                    r,
                    radius,
                    fill,
                    stroke,
                } => {
                    let radii = CornerRadii::all(*radius);
                    if let Some(f) = fill {
                        c.fill_rounded_rect(*r, radii, *f);
                    }
                    if let Some((w, color)) = stroke {
                        c.stroke_rounded_rect(*r, radii, *w, *color);
                    }
                }
                Cmd::Text {
                    r,
                    text,
                    size,
                    ink,
                    center,
                } => label(c, *r, text, *size, *ink, *center),
                Cmd::Para { r, text, size, ink } => {
                    paragraph(c, *r, text, *size, *ink);
                }
                Cmd::Shimmer {
                    r,
                    text,
                    size,
                    phase,
                } => paint_shimmer(c, *r, text, *size, *phase, t),
                Cmd::Icon { r, icon, ink } => symbol(c, *r, *icon, *ink, ctx),
                Cmd::Status { center, state } => draw_status(c, *center, *state, false, t),
                Cmd::Line { a, b, ink } => c.draw_line(*a, *b, t.focus_width * 0.5, *ink),
                Cmd::Clip(r) => c.push_clip(*r),
                Cmd::Unclip => c.pop_clip(),
                Cmd::Stop(s) => {
                    let hot = nav.hover == Some(s.key) && !s.disabled;
                    let down = hot && nav.pressed == Some(s.key);
                    let radii = CornerRadii::all(t.radii.control());
                    match s.chrome {
                        Chrome::Row => {
                            if down {
                                c.fill_rounded_rect(s.rect, radii, p.press);
                            } else if hot {
                                c.fill_rounded_rect(s.rect, radii, p.hover);
                            }
                        }
                        Chrome::Button(v) => {
                            let (ink, fill, border) = button_colors(v, hot, down, s.disabled, t);
                            if fill.a != 0 {
                                c.fill_rounded_rect(s.rect, radii, fill);
                            }
                            if let Some(b) = border {
                                let w = if down {
                                    t.focus_width
                                } else {
                                    t.border_width()
                                };
                                c.stroke_rounded_rect(s.rect, radii, w, b);
                            }
                            label(
                                c,
                                s.rect.inset(crate::Insets::symmetric(t.spacing.s2, 0.)),
                                &s.text,
                                metrics(ctx).copy,
                                ink,
                                true,
                            );
                        }
                        Chrome::Icon(icon) => {
                            if down {
                                c.fill_rounded_rect(s.rect, radii, p.press);
                            } else if hot {
                                c.fill_rounded_rect(s.rect, radii, p.hover);
                            }
                            let d = t.spacing.s4;
                            let r = Rect::new(
                                s.rect.center().x - d * 0.5,
                                s.rect.center().y - d * 0.5,
                                d,
                                d,
                            );
                            let ink = if s.disabled {
                                p.border_strong
                            } else if hot {
                                p.text
                            } else {
                                p.muted
                            };
                            symbol(c, r, icon, ink, ctx);
                        }
                        Chrome::Bare => {}
                    }
                    if focus == Some(s.key) && ctx.is_focus_visible(own) {
                        c.draw_focus_ring(s.rect, radii, t.focus_width, t.focus_offset, p.focus);
                    }
                }
            }
        }
        c.pop_clip();
    }
}

/// Draws wrapped, clipped text and returns its height.
pub(crate) fn paragraph(c: &mut Canvas<'_>, r: Rect, text: &str, size: f32, ink: Color) -> f32 {
    let text = display_text(text);
    let layout = wrapped(&text, size, r.width);
    c.push_clip(r);
    let view = c.current_clip();
    for (i, line) in layout.lines.iter().enumerate() {
        let top = r.y + line.bounds.y;
        // Long output is mostly off screen.
        if top + line.bounds.height < view.y || top > view.bottom() {
            continue;
        }
        let s = layout.line_text(i);
        if !s.is_empty() {
            c.draw_text(s, Point::new(r.x, top), size, FontWeight::Regular, ink);
        }
    }
    c.pop_clip();
    layout.size.height
}

/// Muted text with a calm traveling highlight; static and fully legible under reduced motion.
pub(crate) fn paint_shimmer(
    c: &mut Canvas<'_>,
    r: Rect,
    text: &str,
    size: f32,
    phase: f32,
    t: &Theme,
) {
    let p = &t.palette;
    if t.motion.reduced {
        label(c, r, text, size, p.text, false);
        return;
    }
    label(c, r, text, size, p.muted, false);
    let w = text_width(text, size).min(r.width);
    if w <= 0. {
        return;
    }
    let span = w * 0.5;
    let center = r.x - span + phase * (w + 2. * span);
    let step = t.spacing.s0_5 * 2.;
    for i in 0..(w / step).ceil() as usize {
        let x = r.x + i as f32 * step;
        let d = (x + step * 0.5 - center).abs() / span;
        if d < 1. {
            let k = 0.5 * (1. + (d * std::f32::consts::PI).cos());
            c.push_clip(Rect::new(x, r.y, step, r.height));
            label(c, r, text, size, p.muted.mix(p.text, k), false);
            c.pop_clip();
        }
    }
}

/// Text, fill and border for a button look.
pub(crate) fn button_colors(
    v: ButtonVariant,
    hot: bool,
    down: bool,
    disabled: bool,
    t: &Theme,
) -> (Color, Color, Option<Color>) {
    let p = &t.palette;
    if disabled {
        return (p.muted, p.surface_sunken, Some(p.border_subtle));
    }
    let bg = v.fill(t, f32::from(hot), down, false);
    let border = p.control_border(hot);
    match v {
        ButtonVariant::Primary => (p.accent_text, bg, hot.then_some(p.accent_text)),
        ButtonVariant::Ghost if !hot => (p.text, bg, None),
        ButtonVariant::Danger => (
            if p.danger.contrast_ratio(bg) >= 4.5 {
                p.danger
            } else {
                p.text
            },
            bg,
            Some(p.danger),
        ),
        _ => (p.text, bg, Some(border)),
    }
}

/// Focus, hover and press bookkeeping for a document's stops.
#[derive(Debug, Default)]
pub(crate) struct Nav {
    stops: Vec<Stop>,
    ids: HashMap<u64, WidgetId>,
    pub focus: Option<u64>,
    pub hover: Option<u64>,
    pub pressed: Option<u64>,
}

impl Nav {
    pub fn id(&mut self, key: u64) -> WidgetId {
        *self.ids.entry(key).or_insert_with(WidgetId::next)
    }
    pub fn key_for(&self, id: WidgetId) -> Option<u64> {
        self.ids.iter().find(|(_, v)| **v == id).map(|(k, _)| *k)
    }
    pub fn stop(&self, key: u64) -> Option<&Stop> {
        self.stops.iter().find(|s| s.key == key)
    }
    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }
    /// Adopts the document's stops that fit inside `within`.
    pub fn sync(&mut self, doc: &Doc, within: Rect) {
        self.stops = doc
            .stops()
            .filter(|s| {
                s.rect.x >= within.x - 0.5
                    && s.rect.y >= within.y - 0.5
                    && s.rect.right() <= within.right() + 0.5
                    && s.rect.bottom() <= within.bottom() + 0.5
            })
            .cloned()
            .collect();
        for s in self.stops.clone() {
            self.id(s.key);
        }
        if self.focus.is_some_and(|k| self.stop(k).is_none()) {
            self.focus = None;
        }
        if self.hover.is_some_and(|k| self.stop(k).is_none()) {
            self.hover = None;
        }
    }
    fn hit(&self, pos: Point) -> Option<u64> {
        self.stops
            .iter()
            .rev()
            .find(|s| !s.disabled && !s.passive && s.rect.contains_half_open(pos))
            .map(|s| s.key)
    }
    fn enabled(&self, arrows: bool) -> Vec<u64> {
        self.stops
            .iter()
            .filter(|s| !s.disabled && !s.passive && (!arrows || s.arrow))
            .map(|s| s.key)
            .collect()
    }
    /// The stop that shows keyboard focus while the widget owns focus.
    pub fn focus_key(&self, ctx: &UiContext<'_>, own: WidgetId) -> Option<u64> {
        if !ctx.is_focused(own) {
            return None;
        }
        self.focus
            .filter(|k| self.stop(*k).is_some_and(|s| !s.disabled))
            .or_else(|| self.enabled(false).first().copied())
    }
    /// Moves focus to `key`.
    pub fn focus_on(&mut self, key: u64) {
        self.focus = Some(key);
    }
    /// Handles pointer and keyboard input; returns the response and an activated stop.
    pub fn handle(
        &mut self,
        e: &Event,
        ctx: &UiContext<'_>,
        own: WidgetId,
    ) -> (EventResponse, Option<u64>) {
        let focused = ctx.is_focused(own);
        let repaint = EventResponse::HANDLED_REPAINT;
        match e {
            Event::PointerMove(p) => {
                let hit = self.hit(*p);
                let changed = hit != self.hover;
                self.hover = hit;
                (
                    EventResponse {
                        needs_repaint: changed,
                        ..EventResponse::IGNORED
                    },
                    None,
                )
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let hit = self.hit(*pos);
                self.hover = hit;
                self.pressed = hit;
                match hit {
                    Some(k) => {
                        self.focus = Some(k);
                        (
                            EventResponse {
                                request_focus: true,
                                ..repaint
                            },
                            None,
                        )
                    }
                    None => (
                        EventResponse {
                            release_focus: focused,
                            needs_repaint: focused,
                            ..EventResponse::IGNORED
                        },
                        None,
                    ),
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => match self.pressed.take() {
                Some(k) => (repaint, (self.hit(*pos) == Some(k)).then_some(k)),
                None => (EventResponse::IGNORED, None),
            },
            Event::FocusLost => {
                self.pressed = None;
                self.hover = None;
                (
                    EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    },
                    None,
                )
            }
            Event::KeyDown { key, modifiers, .. } if focused => {
                self.key(*key, *modifiers, ctx, own)
            }
            _ => (EventResponse::IGNORED, None),
        }
    }

    fn key(
        &mut self,
        key: Key,
        modifiers: Modifiers,
        ctx: &UiContext<'_>,
        own: WidgetId,
    ) -> (EventResponse, Option<u64>) {
        if modifiers.ctrl || modifiers.meta || modifiers.alt {
            return (EventResponse::IGNORED, None);
        }
        let current = self.focus_key(ctx, own);
        let step = |order: &[u64], delta: isize, wrap_out: bool| -> Option<Option<u64>> {
            let cur = current.and_then(|k| order.iter().position(|&x| x == k));
            let cur = cur.unwrap_or(0) as isize;
            let next = cur + delta;
            if next < 0 || next >= order.len() as isize {
                return wrap_out.then_some(None);
            }
            Some(order.get(next as usize).copied())
        };
        match key {
            Key::Tab => {
                let order = self.enabled(false);
                match step(&order, if modifiers.shift { -1 } else { 1 }, true) {
                    Some(Some(k)) => {
                        self.focus = Some(k);
                        (repaint_focus(), None)
                    }
                    _ => {
                        // Leaving the widget: let the container advance focus.
                        self.focus = None;
                        (
                            EventResponse {
                                needs_repaint: true,
                                ..EventResponse::IGNORED
                            },
                            None,
                        )
                    }
                }
            }
            Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End => {
                let order = self.enabled(true);
                if order.is_empty() {
                    return (EventResponse::IGNORED, None);
                }
                let at = current
                    .and_then(|k| order.iter().position(|&x| x == k))
                    .unwrap_or(0);
                let to = match key {
                    Key::ArrowDown => (at + 1).min(order.len() - 1),
                    Key::ArrowUp => at.saturating_sub(1),
                    Key::Home => 0,
                    _ => order.len() - 1,
                };
                self.focus = Some(order[to]);
                (repaint_focus(), None)
            }
            Key::Enter | Key::Character(' ') => match current {
                Some(k) if self.stop(k).is_some_and(|s| !s.disabled) => {
                    self.focus = Some(k);
                    (EventResponse::HANDLED_REPAINT, Some(k))
                }
                _ => (EventResponse::IGNORED, None),
            },
            _ => (EventResponse::IGNORED, None),
        }
    }
}

fn repaint_focus() -> EventResponse {
    EventResponse::HANDLED_REPAINT
}

/// State every model widget shares.
#[derive(Debug)]
pub(crate) struct Shell {
    pub id: WidgetId,
    pub bounds: Rect,
    pub nav: Nav,
    /// Whether the last layout found an animation running.
    pub animating: bool,
}

impl Shell {
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            nav: Nav::default(),
            animating: false,
        }
    }
}

/// Behavior an agent widget supplies to the shared engine.
pub(crate) trait Model {
    fn shell(&self) -> &Shell;
    fn shell_mut(&mut self) -> &mut Shell;
    fn build(&self, origin: Point, width: f32, ctx: &UiContext<'_>) -> Doc;
    /// [`Self::build`] for a widget given only `height`: widgets whose actions must stay on
    /// screen scroll their content to fit.
    fn build_bounded(&self, origin: Point, width: f32, _height: f32, ctx: &UiContext<'_>) -> Doc {
        self.build(origin, width, ctx)
    }
    /// Records geometry from the document that was just laid out.
    fn laid_out(&mut self, _doc: &Doc) {}
    fn semantics(&self) -> Semantics;
    fn node_name(&self) -> &'static str;
    fn activate(&mut self, key: u64, ctx: &UiContext<'_>) -> EventResponse;
    fn pre_event(&mut self, _e: &Event, _ctx: &UiContext<'_>) -> Option<EventResponse> {
        None
    }
    fn tick(&mut self, _dt_ms: f32, _ctx: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
    fn preferred_width(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 12.
    }
    /// Intrinsic width for widgets that shrink to their content.
    fn fit_width(&self, _ctx: &UiContext<'_>) -> Option<f32> {
        None
    }
    /// Whether a running animation needs demand-driven ticks.
    fn animating(&self, _ctx: &UiContext<'_>) -> bool {
        false
    }
}

pub(crate) fn model_measure<M: Model>(m: &M, c: Constraints, ctx: &UiContext<'_>) -> Size {
    let width = match m.fit_width(ctx) {
        Some(w) => w.min(c.max_width),
        None if c.max_width.is_finite() => c.max_width,
        None => m.preferred_width(ctx),
    };
    let doc = m.build(Point::new(0., 0.), width, ctx);
    c.constrain(Size::new(width, doc.height))
}

pub(crate) fn model_layout<M: Model>(m: &mut M, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
    let doc = m.build_bounded(Point::new(r.x, r.y), r.width, r.height, ctx);
    m.laid_out(&doc);
    let animating = m.animating(ctx);
    m.shell_mut().animating = animating;
    let semantics = m.semantics();
    let name = m.node_name();
    let own = m.shell().id;
    let sh = m.shell_mut();
    sh.bounds = r;
    sh.nav.sync(&doc, r);
    let t = ctx.theme;
    let p = &t.palette;
    let mut children = Vec::new();
    for s in sh.nav.stops().to_vec() {
        let id = sh.nav.id(s.key);
        let (ink, fill, ui) = match s.chrome {
            Chrome::Button(v) => {
                let (ink, fill, _) = button_colors(v, false, false, s.disabled, t);
                (ink, if fill.a == 0 { p.surface } else { fill }, false)
            }
            Chrome::Icon(_) => (p.muted, p.surface, true),
            _ => (p.text, p.surface, false),
        };
        let mut sem = Semantics::new(s.role).named(&s.name);
        if !s.passive {
            sem = sem.disabled(s.disabled);
        }
        if let Some(open) = s.expanded {
            sem = sem.expanded(open).with_actions(&[
                AccessActionKind::Press,
                AccessActionKind::Focus,
                AccessActionKind::Expand,
                AccessActionKind::Collapse,
            ]);
        }
        if let Some(k) = &s.shortcut {
            sem = sem.with_shortcut(k);
        }
        if let Some(d) = &s.description {
            sem = sem.described(d);
        }
        children.push(
            LayoutNode::new(
                id,
                &s.name,
                if s.passive {
                    WidgetRole::Text
                } else {
                    WidgetRole::Control
                },
                s.rect,
            )
            .with_interactive(!s.disabled && !s.passive)
            .with_semantics(sem)
            .with_contrast(ink, fill, ui),
        );
    }
    LayoutNode::new(own, name, WidgetRole::Container, r)
        .with_semantics(semantics)
        .with_overlap_policy(OverlapPolicy::AllowIntentional)
        .with_children(children)
}

pub(crate) fn model_paint<M: Model>(m: &M, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
    let b = m.shell().bounds;
    let doc = m.build_bounded(Point::new(b.x, b.y), b.width, b.height, ctx);
    doc.paint(c, ctx, &m.shell().nav, m.shell().id, b);
}

pub(crate) fn model_event<M: Model>(m: &mut M, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
    let mut resp = if let Event::Tick { dt_ms } = e {
        m.tick(*dt_ms, ctx)
    } else if let Some(r) = m.pre_event(e, ctx) {
        r
    } else {
        let own = m.shell().id;
        let (resp, act) = m.shell_mut().nav.handle(e, ctx, own);
        match act {
            Some(k) => resp.merge(m.activate(k, ctx)),
            None => resp,
        }
    };
    resp.request_tick |= m.animating(ctx);
    resp
}

pub(crate) fn model_action<M: Model>(
    m: &mut M,
    target: WidgetId,
    action: &AccessAction,
    ctx: &UiContext<'_>,
) -> EventResponse {
    let Some(key) = m.shell().nav.key_for(target) else {
        return EventResponse::IGNORED;
    };
    let Some(stop) = m.shell().nav.stop(key).cloned() else {
        return EventResponse::IGNORED;
    };
    if stop.disabled || stop.passive {
        return EventResponse::IGNORED;
    }
    let focus = EventResponse {
        request_focus: true,
        ..EventResponse::HANDLED_REPAINT
    };
    match action {
        AccessAction::Focus => {
            m.shell_mut().nav.focus_on(key);
            focus
        }
        AccessAction::Press => {
            m.shell_mut().nav.focus_on(key);
            focus.merge(m.activate(key, ctx))
        }
        AccessAction::Expand | AccessAction::Collapse => {
            let want = matches!(action, AccessAction::Expand);
            if stop.expanded == Some(!want) {
                m.shell_mut().nav.focus_on(key);
                focus.merge(m.activate(key, ctx))
            } else {
                EventResponse::IGNORED
            }
        }
        _ => EventResponse::IGNORED,
    }
}

/// Implements [`crate::Widget`] for a [`Model`] type.
macro_rules! model_widget {
    ($t:ty) => {
        impl crate::Widget for $t {
            fn id(&self) -> crate::WidgetId {
                $crate::widgets::agent::common::Model::shell(self).id
            }
            fn measure(&self, c: crate::Constraints, ctx: &crate::UiContext<'_>) -> crate::Size {
                $crate::widgets::agent::common::model_measure(self, c, ctx)
            }
            fn layout(&mut self, r: crate::Rect, ctx: &crate::UiContext<'_>) -> crate::LayoutNode {
                $crate::widgets::agent::common::model_layout(self, r, ctx)
            }
            fn paint(&self, c: &mut crate::Canvas<'_>, ctx: &crate::UiContext<'_>) {
                $crate::widgets::agent::common::model_paint(self, c, ctx)
            }
            fn wants_tick(&self) -> bool {
                $crate::widgets::agent::common::Model::shell(self).animating
            }
            fn handle_event(
                &mut self,
                e: &crate::Event,
                ctx: &crate::UiContext<'_>,
            ) -> crate::EventResponse {
                $crate::widgets::agent::common::model_event(self, e, ctx)
            }
            fn handle_accessibility_action(
                &mut self,
                target: crate::WidgetId,
                action: &crate::AccessAction,
                ctx: &crate::UiContext<'_>,
            ) -> crate::EventResponse {
                $crate::widgets::agent::common::model_action(self, target, action, ctx)
            }
        }
    };
}
pub(crate) use model_widget;

/// Continuous 0..1 phase used by shimmer animations.
pub(crate) fn tick_phase(
    phase: &mut f32,
    dt_ms: f32,
    active: bool,
    ctx: &UiContext<'_>,
) -> EventResponse {
    if !active || ctx.theme.motion.reduced {
        return EventResponse::IGNORED;
    }
    let mut r = advance(phase, &Event::Tick { dt_ms }, ctx.theme);
    r.request_tick = true;
    r
}

/// Formats a whole-second duration compactly, e.g. `12s` or `1m 5s`.
pub(crate) fn format_secs(secs: u32) -> String {
    if secs >= 60 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
}
